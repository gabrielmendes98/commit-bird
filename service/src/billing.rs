use super::*;
use axum::body::Bytes;
use ring::hmac;
use std::collections::HashMap;
use tokio::sync::Notify;

// Pinned so that an account-wide upgrade in Stripe cannot change the replies.
const API_VERSION: &str = "2026-12-16.endive";
const TOLERANCE_SECONDS: u64 = 300;
// Stripe accepts 30 minutes to a day. Stay clear of the lower limit.
const PAGE_SECONDS: i64 = 3600;
const GET: reqwest::Method = reqwest::Method::GET;
const POST: reqwest::Method = reqwest::Method::POST;
pub const DISABLED: Failure = Failure(StatusCode::CONFLICT, "billing_not_enabled");
pub const SUBSCRIBED: Failure = Failure(StatusCode::CONFLICT, "manage_subscription_first");
const IN_PROGRESS: Failure = Failure(StatusCode::CONFLICT, "purchase_in_progress");
const UNEXPECTED: &str = "unexpected_reply";
type Reply<T> = std::result::Result<T, &'static str>;

pub struct Billing {
    key: String,
    signing: hmac::Key,
    endpoint: String,
    live: bool,
    plans: HashMap<String, String>,
    // What a new customer of each plan buys. Other prices only keep their plan.
    // The order in the settings is the order on the account page.
    offers: Vec<(String, String)>,
    wake: Notify,
}

impl Billing {
    pub fn new(
        key: String,
        secret: String,
        plans: &str,
        endpoint: String,
        live: bool,
    ) -> Result<Self> {
        // A test key or event must never reach production, or the reverse.
        let mode = if live { "live" } else { "test" };
        if !["sk", "rk"]
            .iter()
            .any(|kind| key.starts_with(&format!("{kind}_{mode}_")))
            || !secret.starts_with("whsec_")
        {
            return Err(BAD);
        }
        let mut prices = HashMap::new();
        let mut offers: Vec<(String, String)> = Vec::new();
        for pair in plans.split(',') {
            let (price, plan) = pair.trim().split_once('=').ok_or(BAD)?;
            if !price.starts_with("price_")
                || plan == "free"
                || !(1..=20).contains(&plan.len())
                || !plan.bytes().all(|b| b.is_ascii_lowercase())
                || prices.insert(price.into(), plan.into()).is_some()
            {
                return Err(BAD);
            }
            if !offers.iter().any(|(sold, _)| sold == plan) {
                offers.push((plan.into(), price.into()));
            }
        }
        Ok(Self {
            key,
            signing: hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
            endpoint,
            live,
            plans: prices,
            offers,
            wake: Notify::new(),
        })
    }

    pub fn sold(&self) -> impl Iterator<Item = &String> {
        self.plans.values()
    }

    // Stripe signs "<timestamp>.<raw body>" and sends one v1 value for each
    // active secret. Ignore other schemes. Cap the candidates because every
    // comparison hashes a body that nobody has vouched for yet.
    fn signed(&self, header: &str, body: &[u8], now: i64) -> bool {
        let fields = || header.split(',').filter_map(|f| f.trim().split_once('='));
        let Some((_, stamp)) = fields().find(|(name, _)| *name == "t") else {
            return false;
        };
        if !stamp
            .parse::<i64>()
            .is_ok_and(|t| now.abs_diff(t) <= TOLERANCE_SECONDS)
        {
            return false;
        }
        let message = [stamp.as_bytes(), b".", body].concat();
        fields()
            .filter(|(name, _)| *name == "v1")
            .filter_map(|(_, value)| digest_bytes(value))
            .take(8)
            .any(|digest| hmac::verify(&self.signing, &message, &digest).is_ok())
    }
}

fn digest_bytes(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

pub async fn events(State(s): State<App>, h: HeaderMap, body: Bytes) -> Result<StatusCode> {
    let billing = s.cfg.billing.as_ref().ok_or(DISABLED)?;
    let signature = h
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .ok_or(BAD)?;
    if !billing.signed(signature, &body, Utc::now().timestamp()) {
        return Err(BAD);
    }
    let event: Value = serde_json::from_slice(&body).map_err(|_| BAD)?;
    let id = event["id"]
        .as_str()
        .filter(|id| id.starts_with("evt_") && id.len() <= 255)
        .ok_or(BAD)?;
    let kind = event["type"].as_str().ok_or(BAD)?;
    // Seller payments on a connected account never affect desktop access.
    if !event["account"].is_null() {
        return Ok(StatusCode::NO_CONTENT);
    }
    if event["livemode"].as_bool() != Some(billing.live) {
        eprintln!("Billing event from the wrong Stripe mode rejected.");
        return Err(BAD);
    }
    let relevant = kind.starts_with("customer.subscription.") || kind.starts_with("invoice.");
    let Some(customer) = event["data"]["object"]["customer"]
        .as_str()
        .filter(|_| relevant)
    else {
        return Ok(StatusCode::NO_CONTENT);
    };
    // Another product on the same Stripe account can own this customer. Accept
    // the delivery without keeping anything about it.
    let recorded = sqlx::query(
        "WITH seen AS (
             INSERT INTO bird.events(event_id,kind,account_id)
             SELECT $1,$2,account_id FROM bird.access WHERE customer_ref=$3
             ON CONFLICT DO NOTHING RETURNING account_id
         )
         UPDATE bird.access x SET billing_check_at=now() FROM seen
         WHERE x.account_id=seen.account_id",
    )
    .bind(id)
    .bind(kind)
    .bind(customer)
    .execute(&s.db)
    .await?;
    if recorded.rows_affected() > 0 {
        billing.wake.notify_one();
    }
    Ok(StatusCode::NO_CONTENT)
}

struct Subscription {
    id: String,
    status: String,
    created: i64,
    price: Option<String>,
    renews: Option<DateTime<Utc>>,
    ends: Option<DateTime<Utc>>,
    // The current billing period. Usage counts from its start.
    since: Option<DateTime<Utc>>,
    until: Option<DateTime<Utc>>,
}

impl Subscription {
    // An unfamiliar status is an error, so that a new Stripe value can neither
    // grant nor remove access until someone has reviewed it.
    fn read(value: &Value, customer: &str, live: bool) -> Option<Self> {
        let status = value["status"].as_str()?;
        if value["customer"].as_str()? != customer
            || value["livemode"].as_bool()? != live
            || !matches!(
                status,
                "active"
                    | "trialing"
                    | "past_due"
                    | "unpaid"
                    | "paused"
                    | "incomplete"
                    | "incomplete_expired"
                    | "canceled"
            )
        {
            return None;
        }
        let items = value["items"]["data"].as_array()?;
        // A missing or odd date never rejects the reply. canceled_at is the
        // time of the request, not the end.
        let date = |v: &Value| DateTime::from_timestamp(v.as_i64()?, 0);
        let item = |name| items.first().and_then(|i| date(&i[name]));
        let until = item("current_period_end");
        let period = match status {
            "trialing" => date(&value["trial_end"]),
            _ => until,
        };
        let ends = date(&value["cancel_at"])
            .or(period.filter(|_| value["cancel_at_period_end"].as_bool() == Some(true)));
        Some(Self {
            id: value["id"].as_str()?.into(),
            status: status.into(),
            created: value["created"].as_i64()?,
            price: match items.as_slice() {
                [item] => item["price"]["id"].as_str().map(str::to_owned),
                _ => None,
            },
            // While a payment is overdue Stripe has already moved the period on.
            renews: period.filter(|_| ends.is_none() && matches!(status, "active" | "trialing")),
            ends: ends.filter(|_| matches!(status, "active" | "trialing" | "past_due")),
            since: item("current_period_start"),
            until,
        })
    }
    fn ended(&self) -> bool {
        matches!(self.status.as_str(), "canceled" | "incomplete_expired")
    }
    // Stripe keeps retrying the card while a subscription is past due. Access
    // ends once it gives up and moves the subscription to unpaid or canceled.
    fn paid(&self) -> bool {
        matches!(self.status.as_str(), "active" | "trialing" | "past_due")
    }
}

#[derive(Default)]
struct Outcome {
    fetched: bool,
    subscription: Option<String>,
    status: Option<String>,
    renews: Option<DateTime<Utc>>,
    ends: Option<DateTime<Utc>>,
    since: Option<DateTime<Utc>>,
    until: Option<DateTime<Utc>>,
    // None keeps the current plan and schedules another attempt.
    plan: Option<String>,
    problem: Option<&'static str>,
}

fn decide(mut found: Vec<Subscription>, plans: &HashMap<String, String>) -> Outcome {
    found.retain(|s| !s.ended());
    // Prefer a paid subscription, then the oldest. Any order of arrival gives
    // the same answer.
    found.sort_by(|a, b| (!a.paid(), a.created, &a.id).cmp(&(!b.paid(), b.created, &b.id)));
    let duplicate = found.iter().filter(|s| s.paid()).count() > 1;
    let current = found.into_iter().next();
    let plan = match &current {
        Some(s) if s.paid() => s.price.as_ref().and_then(|p| plans.get(p)).cloned(),
        _ => Some("free".into()),
    };
    Outcome {
        fetched: true,
        problem: match plan {
            None => Some("unknown_price"),
            Some(_) if duplicate => Some("duplicate_subscription"),
            Some(_) => None,
        },
        plan,
        status: current.as_ref().map(|s| s.status.clone()),
        renews: current.as_ref().and_then(|s| s.renews),
        ends: current.as_ref().and_then(|s| s.ends),
        since: current.as_ref().and_then(|s| s.since),
        until: current.as_ref().and_then(|s| s.until),
        subscription: current.map(|s| s.id),
    }
}

// One request to Stripe. The caller sees a fixed word for every failure, never
// Stripe's own text.
async fn stripe(
    s: &Service,
    billing: &Billing,
    method: reqwest::Method,
    path: &str,
    params: &[(&str, &str)],
    once: Option<String>,
) -> Reply<Value> {
    let mut url =
        reqwest::Url::parse_with_params(&format!("{}/v1/{path}", billing.endpoint), params)
            .map_err(|_| UNEXPECTED)?;
    let form = url.query().unwrap_or_default().to_owned();
    if method == reqwest::Method::POST {
        url.set_query(None);
    }
    let mut req = s
        .http
        .request(method.clone(), url)
        .timeout(Duration::from_secs(10))
        .bearer_auth(&billing.key)
        .header("stripe-version", API_VERSION);
    if method == reqwest::Method::POST {
        req = req
            .header("content-type", "application/x-www-form-urlencoded")
            .body(form);
    }
    if let Some(key) = once {
        req = req.header("idempotency-key", key);
    }
    let res = req.send().await.map_err(|_| "stripe_unavailable")?;
    match res.status().as_u16() {
        200 => provider_json(res).await.map_err(|_| UNEXPECTED),
        400 | 402 | 404 => Err("stripe_rejected"),
        401 | 403 => Err("stripe_access_denied"),
        _ => Err("stripe_unavailable"),
    }
}

async fn subscriptions(s: &Service, billing: &Billing, customer: &str) -> Reply<Vec<Subscription>> {
    let mut found: Vec<Subscription> = Vec::new();
    for _ in 0..10 {
        let mut query = vec![("customer", customer), ("limit", "10")];
        if let Some(last) = found.last() {
            query.push(("starting_after", &last.id));
        }
        // Stripe omits canceled subscriptions unless they are requested.
        let page = stripe(s, billing, GET, "subscriptions", &query, None)
            .await
            .map_err(|problem| match problem {
                "stripe_rejected" => "customer_rejected",
                other => other,
            })?;
        for value in page["data"].as_array().ok_or(UNEXPECTED)? {
            found.push(Subscription::read(value, customer, billing.live).ok_or(UNEXPECTED)?);
        }
        if !page["has_more"].as_bool().ok_or(UNEXPECTED)? {
            return Ok(found);
        }
    }
    Err(UNEXPECTED)
}

#[derive(Clone)]
struct Page {
    id: String,
    url: String,
    price: String,
}

impl Page {
    fn read(value: &Value, customer: &str, live: bool) -> Option<Self> {
        if value["customer"].as_str()? != customer
            || value["livemode"].as_bool()? != live
            || value["status"].as_str()? != "open"
        {
            return None;
        }
        Some(Self {
            id: value["id"].as_str()?.into(),
            url: link(value)?,
            price: value["metadata"]["price"]
                .as_str()
                .unwrap_or_default()
                .into(),
        })
    }
}

fn link(value: &Value) -> Option<String> {
    let url = value["url"].as_str()?;
    url.starts_with("https://").then(|| url.into())
}

async fn open_pages(s: &Service, billing: &Billing, customer: &str) -> Reply<Vec<Page>> {
    let query = [("customer", customer), ("status", "open"), ("limit", "100")];
    let reply = stripe(s, billing, GET, "checkout/sessions", &query, None).await?;
    if reply["has_more"].as_bool() != Some(false) {
        return Err(UNEXPECTED);
    }
    reply["data"]
        .as_array()
        .ok_or(UNEXPECTED)?
        .iter()
        .map(|value| Page::read(value, customer, billing.live).ok_or(UNEXPECTED))
        .collect()
}

// Leave at most one payable page, for the price to keep, and refuse if the
// customer has a subscription that has not ended.
async fn settle(
    s: &Service,
    billing: &Billing,
    account: Uuid,
    customer: &str,
    keep: Option<&str>,
) -> Result<Option<Page>> {
    for _ in 0..3 {
        // Read the pages first. A payment that finishes between the two
        // requests then shows up as a subscription.
        let mut pages = open_pages(s, billing, customer)
            .await
            .map_err(unavailable)?;
        let found = subscriptions(s, billing, customer)
            .await
            .map_err(unavailable)?;
        let current: Vec<_> = found.into_iter().filter(|s| !s.ended()).collect();
        let free = current.is_empty();
        let unfinished = !free && current.iter().all(|s| s.status == "incomplete");
        let kept = pages
            .iter()
            .position(|page| keep == Some(page.price.as_str()))
            .map(|n| pages.swap_remove(n));
        // The first payment was declined or waits for the bank. It can only be
        // completed on its own page, so do not close that one.
        if unfinished && keep.is_some() {
            return kept.map(Some).ok_or(IN_PROGRESS);
        }
        let closing = if free {
            pages
        } else {
            pages.into_iter().chain(kept.iter().cloned()).collect()
        };
        for page in &closing {
            let path = format!("checkout/sessions/{}/expire", page.id);
            match stripe(s, billing, POST, &path, &[], None).await {
                // Already paid or expired. The next look tells which.
                Ok(_) | Err("stripe_rejected") => {}
                Err(problem) => return Err(unavailable(problem)),
            }
        }
        if !free {
            recheck(s, account).await?;
            return Err(SUBSCRIBED);
        }
        // After closing anything look again, so nothing payable is left behind.
        if closing.is_empty() {
            return Ok(kept);
        }
    }
    Err(unavailable("page_still_open"))
}

// The stored subscription may be out of date in either direction.
pub async fn recheck(s: &Service, account: Uuid) -> Result<()> {
    if let Some(billing) = &s.cfg.billing {
        sqlx::query("UPDATE bird.access SET billing_check_at=now() WHERE account_id=$1")
            .bind(account)
            .execute(&s.db)
            .await?;
        billing.wake.notify_one();
    }
    Ok(())
}

fn unavailable(problem: &'static str) -> Failure {
    eprintln!("Billing request needs attention: {problem}.");
    DOWN
}

// Wait briefly for another checkout or deletion of this account. The end of
// the lock also identifies its holder. It must outlast the work it protects.
async fn lock(s: &Service, account: Uuid) -> Result<DateTime<Utc>> {
    for _ in 0..40 {
        let (alive, until): (bool, Option<DateTime<Utc>>) = sqlx::query_as(
            "WITH taken AS (
                 UPDATE bird.access SET billing_lock=now()+interval '1 minute'
                 WHERE account_id=$1 AND (billing_lock IS NULL OR billing_lock<=now())
                 AND EXISTS(SELECT 1 FROM bird.accounts WHERE id=$1 AND NOT deleting)
                 RETURNING billing_lock
             )
             SELECT EXISTS(SELECT 1 FROM bird.accounts WHERE id=$1 AND NOT deleting),
                 (SELECT billing_lock FROM taken)",
        )
        .bind(account)
        .fetch_one(&s.db)
        .await?;
        match until {
            Some(until) => return Ok(until),
            None if !alive => return Err(AUTH),
            None => tokio::time::sleep(Duration::from_millis(200)).await,
        }
    }
    Err(IN_PROGRESS)
}

pub async fn unlock(s: &Service, account: Uuid, until: DateTime<Utc>) {
    let freed = sqlx::query(
        "UPDATE bird.access SET billing_lock=NULL WHERE account_id=$1 AND billing_lock=$2",
    )
    .bind(account)
    .bind(until)
    .execute(&s.db)
    .await;
    if freed.is_err() {
        eprintln!("Billing lock could not be released early.");
    }
}

async fn within<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::time::timeout(Duration::from_secs(40), work)
        .await
        .unwrap_or(Err(DOWN))
}

async fn customer(s: &Service, account: Uuid) -> Result<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT customer_ref FROM bird.access WHERE account_id=$1")
            .bind(account)
            .fetch_one(&s.db)
            .await?,
    )
}

async fn open_checkout(
    s: &Service,
    billing: &Billing,
    account: Uuid,
    price: &str,
    until: DateTime<Utc>,
) -> Result<String> {
    let id = account.to_string();
    let customer = match customer(s, account).await? {
        Some(customer) => customer,
        None => {
            // Repeating the key returns the same customer if a reply was lost.
            // Stripe also repeats a failure, so change the key every ten minutes.
            let window = Utc::now().timestamp() / 600;
            let made = stripe(
                s,
                billing,
                POST,
                "customers",
                &[("metadata[account_id]", &id)],
                Some(format!("commit-bird-customer-{id}-{window}")),
            )
            .await
            .map_err(unavailable)?;
            let made = made["id"]
                .as_str()
                .filter(|c| c.starts_with("cus_"))
                .ok_or_else(|| unavailable(UNEXPECTED))?;
            // Save the customer before anything can be paid, so that no event
            // about it can arrive for an unknown account.
            let saved = sqlx::query(
                "UPDATE bird.access SET customer_ref=$2
                 WHERE account_id=$1 AND customer_ref IS NULL AND billing_lock=$3",
            )
            .bind(account)
            .bind(made)
            .bind(until)
            .execute(&s.db)
            .await?;
            if saved.rows_affected() != 1 {
                return Err(DOWN);
            }
            made.to_owned()
        }
    };
    let page = settle(s, billing, account, &customer, Some(price)).await?;
    let url = match page {
        Some(page) => page.url,
        None => {
            let back = format!("{}/billing", s.binding.origin);
            let ends = (Utc::now().timestamp() + PAGE_SECONDS).to_string();
            let made = stripe(
                s,
                billing,
                POST,
                "checkout/sessions",
                &[
                    ("mode", "subscription"),
                    ("customer", &customer),
                    ("client_reference_id", &id),
                    ("line_items[0][price]", price),
                    ("line_items[0][quantity]", "1"),
                    ("metadata[price]", price),
                    ("expires_at", &ends),
                    ("success_url", &back),
                    ("cancel_url", &back),
                ],
                None,
            )
            .await
            .map_err(unavailable)?;
            Page::read(&made, &customer, billing.live)
                .ok_or_else(|| unavailable(UNEXPECTED))?
                .url
        }
    };
    // Once the page has expired its outcome is final. Check then, even if an
    // earlier check finds nothing.
    sqlx::query(
        "UPDATE bird.access SET checkout_until=now()+$2*interval '1 second',
             billing_check_at=least(billing_check_at,now()+$2*interval '1 second')
         WHERE account_id=$1",
    )
    .bind(account)
    .bind((PAGE_SECONDS + 60) as f64)
    .execute(&s.db)
    .await?;
    Ok(url)
}

async fn owner(s: &Service, h: &HeaderMap) -> Result<Uuid> {
    let session = s.identify(h).await?;
    if !session.billing_owner {
        return Err(Failure(StatusCode::FORBIDDEN, "owner_only"));
    }
    s.limit_account(session).await?;
    if s.cfg.billing.is_none() {
        return Err(DISABLED);
    }
    // Every request here leads to several more at Stripe.
    s.limit(&format!("billing:{}", session.account_id), 10)
        .await?;
    Ok(session.account_id)
}

#[derive(serde::Deserialize)]
struct Purchase {
    plan: String,
}

pub async fn checkout(State(s): State<App>, h: HeaderMap, body: Bytes) -> Result<Json<Value>> {
    let account = owner(&s, &h).await?;
    let wanted: Purchase = serde_json::from_slice(&body).map_err(|_| BAD)?;
    let billing = s.cfg.billing.as_ref().ok_or(DISABLED)?;
    let price = billing
        .offers
        .iter()
        .find(|(plan, _)| *plan == wanted.plan)
        .map(|(_, price)| price.clone())
        .ok_or(Failure(StatusCode::BAD_REQUEST, "unknown_plan"))?;
    // Finish even if the caller hangs up, so a second click finds the result
    // instead of a lock that nobody holds.
    let s = s.clone();
    let url = tokio::spawn(async move {
        let billing = s.cfg.billing.as_ref().ok_or(DISABLED)?;
        let until = lock(&s, account).await?;
        let url = within(open_checkout(&s, billing, account, &price, until)).await;
        unlock(&s, account, until).await;
        url
    })
    .await
    .map_err(|_| DOWN)??;
    Ok(Json(json!({ "url": url })))
}

// What this account can do now, so that a page offers nothing the server would
// refuse. The routes above still decide.
pub async fn plans(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let session = s.identify(&h).await?;
    s.limit_account(session).await?;
    type Date = Option<DateTime<Utc>>;
    // An unfinished first payment is completed by choosing the same plan again.
    // A date that has passed waits for the next check instead of being shown.
    let (linked, subscribed, status, renews, ends): (bool, bool, Option<String>, Date, Date) =
        sqlx::query_as(
            "SELECT customer_ref IS NOT NULL,
                 subscription_ref IS NOT NULL AND billing_status IS DISTINCT FROM 'incomplete',
                 billing_status,
                 CASE WHEN billing_renews_at>now() THEN billing_renews_at END,
                 CASE WHEN billing_ends_at>now() THEN billing_ends_at END
             FROM bird.access WHERE account_id=$1",
        )
        .bind(session.account_id)
        .fetch_one(&s.db)
        .await?;
    let billing = s.cfg.billing.as_ref().filter(|_| session.billing_owner);
    let plans: Vec<&str> = match billing {
        Some(b) if !subscribed => b.offers.iter().map(|(plan, _)| plan.as_str()).collect(),
        _ => Vec::new(),
    };
    let included: HashMap<&str, i64> = plans.iter().map(|p| (*p, s.cfg.included(p))).collect();
    let mut offer = json!({
        "plans": plans,
        "includedSeconds": included,
        "manage": billing.is_some() && linked,
        "status": billing.and(status),
        "renewsAt": billing.and(renews),
        "endsAt": billing.and(ends),
    });
    if let Some(cfg) = &s.cfg.answers {
        offer["includedAnswers"] = plans.iter().map(|p| (*p, cfg.included(p))).collect();
    }
    Ok(Json(offer))
}

pub async fn portal(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let account = owner(&s, &h).await?;
    let billing = s.cfg.billing.as_ref().ok_or(DISABLED)?;
    let customer = customer(&s, account)
        .await?
        .ok_or(Failure(StatusCode::CONFLICT, "nothing_to_manage"))?;
    let back = format!("{}/billing", s.binding.origin);
    let made = stripe(
        &s,
        billing,
        POST,
        "billing_portal/sessions",
        &[("customer", &customer), ("return_url", &back)],
        None,
    )
    .await
    .map_err(unavailable)?;
    if made["customer"].as_str() != Some(&customer) {
        return Err(unavailable(UNEXPECTED));
    }
    let url = link(&made).ok_or_else(|| unavailable(UNEXPECTED))?;
    Ok(Json(json!({ "url": url })))
}

// An account must not disappear while someone can still pay for it. Close the
// open pages and ask Stripe about subscriptions, because the stored one is
// missing until the first event has been handled. On success the lock stays, so
// that a waiting checkout sees the deletion instead of a free lock.
pub async fn before_deletion(s: &Service, account: Uuid) -> Result<Option<DateTime<Utc>>> {
    let Some(billing) = &s.cfg.billing else {
        // Without Stripe settings nobody can tell whether this customer pays.
        return match customer(s, account).await? {
            Some(_) => Err(DISABLED),
            None => Ok(None),
        };
    };
    let until = lock(s, account).await?;
    let clear = within(async {
        match customer(s, account).await? {
            Some(customer) => settle(s, billing, account, &customer, None)
                .await
                .map(|_| ()),
            None => Ok(()),
        }
    })
    .await;
    if let Err(problem) = clear {
        unlock(s, account, until).await;
        return Err(problem);
    }
    Ok(Some(until))
}

#[derive(sqlx::FromRow)]
struct Claim {
    account_id: Uuid,
    customer_ref: String,
    billing_revision: i64,
    billing_check_at: DateTime<Utc>,
    claimed: DateTime<Utc>,
}

pub async fn run(s: App) {
    let Some(billing) = &s.cfg.billing else {
        return;
    };
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            _ = billing.wake.notified() => {}
        }
        if reconcile(&s, billing).await.is_err() {
            eprintln!("Billing checks unavailable.");
        }
    }
}

// Claim one due customer at a time, with a lease longer than the request
// timeout. No database lock is held while Stripe responds.
async fn reconcile(s: &Service, billing: &Billing) -> Result<()> {
    loop {
        config::check(&s.db, &s.binding).await?;
        let claim: Option<Claim> = sqlx::query_as(
            "UPDATE bird.access SET billing_revision=billing_revision+1,
                 billing_check_at=now()+interval '2 minutes'
             WHERE account_id=(SELECT account_id FROM bird.access
                 WHERE customer_ref IS NOT NULL AND billing_check_at<=now()
                 ORDER BY billing_check_at LIMIT 1 FOR UPDATE SKIP LOCKED)
             RETURNING account_id,customer_ref,billing_revision,billing_check_at,now() AS claimed",
        )
        .fetch_optional(&s.db)
        .await?;
        let Some(claim) = claim else {
            // The claim skips a customer whose row is being changed right now.
            // Look again instead of leaving that customer to the next tick.
            let skipped: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM bird.access
                 WHERE customer_ref IS NOT NULL AND billing_check_at<=now())",
            )
            .fetch_one(&s.db)
            .await?;
            if !skipped {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        let outcome = match subscriptions(s, billing, &claim.customer_ref).await {
            Ok(found) => decide(found, &billing.plans),
            Err(problem) => Outcome {
                problem: Some(problem),
                ..Outcome::default()
            },
        };
        if let Some(problem) = outcome.problem {
            eprintln!("Billing check needs attention: {problem}.");
        }
        config::check(&s.db, &s.binding).await?;
        // The lease schedules another attempt if the result cannot be saved.
        if record(s, &claim, outcome).await.is_err() {
            eprintln!("Billing check could not be saved.");
        }
    }
}

// A later claim has a higher revision and started from newer data, so discard
// this result if one exists. An event received since the claim moved the date
// away from the lease. Keep that date so the customer is checked again.
//
// A renewal can look active before its payment fails. While the payment is
// overdue, usage therefore counts from the period before the unpaid one, so no
// new allowance starts until the customer has paid. Without a start date the
// known one stays. A renewal is also checked on time if its event gets lost.
async fn record(s: &Service, claim: &Claim, outcome: Outcome) -> Result<()> {
    let settled = outcome.plan.is_some();
    let mut tx = s.db.begin().await?;
    let saved = sqlx::query(
        "UPDATE bird.access SET
             subscription_ref=CASE WHEN $4 THEN $5 ELSE subscription_ref END,
             billing_status=CASE WHEN $4 THEN $6 ELSE billing_status END,
             billing_renews_at=CASE WHEN $4 THEN $10 ELSE billing_renews_at END,
             billing_ends_at=CASE WHEN $4 THEN $11 ELSE billing_ends_at END,
             allowance_since=CASE WHEN $7='free' THEN NULL
                 WHEN NOT $9 OR $12 IS NULL THEN allowance_since
                 WHEN $6<>'past_due' THEN least($12,now())
                 WHEN allowance_since<$12 THEN allowance_since
                 ELSE $12-interval '1 month' END,
             allowance_until=CASE WHEN $7='free' THEN NULL
                 WHEN $9 THEN $13 ELSE allowance_until END,
             billing_checked_at=CASE WHEN $4 THEN now() ELSE billing_checked_at END,
             plan=COALESCE($7,plan), billing_problem=$8,
             billing_attempts=CASE WHEN $9 THEN 0 ELSE billing_attempts+1 END,
             billing_check_at=CASE WHEN billing_check_at<>$3 THEN billing_check_at
                 WHEN $9 THEN least(now()+interval '1 day',
                     CASE WHEN checkout_until>now() THEN checkout_until END,
                     CASE WHEN $13>now() THEN $13+interval '1 minute' END)
                 ELSE now()+least(interval '6 hours',
                     interval '1 minute'*power(2,least(billing_attempts,9))) END
         WHERE account_id=$1 AND billing_revision=$2",
    )
    .bind(claim.account_id)
    .bind(claim.billing_revision)
    .bind(claim.billing_check_at)
    .bind(outcome.fetched)
    .bind(outcome.subscription)
    .bind(outcome.status)
    .bind(outcome.plan)
    .bind(outcome.problem)
    .bind(settled)
    .bind(outcome.renews)
    .bind(outcome.ends)
    .bind(outcome.since)
    .bind(outcome.until)
    .execute(&mut *tx)
    .await?;
    if saved.rows_affected() == 1 && settled {
        sqlx::query(
            "UPDATE bird.events SET processed=now()
             WHERE account_id=$1 AND processed IS NULL AND received<=$2",
        )
        .bind(claim.account_id)
        .bind(claim.claimed)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn billing() -> Billing {
        Billing::new(
            "rk_test_example".into(),
            "whsec_example".into(),
            "price_a=plus, price_b=pro, price_old=plus",
            String::new(),
            false,
        )
        .ok()
        .unwrap()
    }
    fn subscription(id: &str, status: &str, created: i64, price: &str) -> Subscription {
        Subscription {
            id: id.into(),
            status: status.into(),
            created,
            price: Some(price.into()),
            renews: None,
            ends: None,
            since: None,
            until: None,
        }
    }

    // Computed with the v1 scheme in Stripe's Python library.
    const SIGNATURE: &str = "2f6f24854ba5c8d505c37e6fc0a06fc74456f1a4042208e7acdd4bd0bdbd599e";

    #[test]
    fn signature_binds_body_time_and_scheme() {
        let b = billing();
        let body = br#"{"id":"evt_1"}"#;
        let ok = format!("t=1700000000,v1={SIGNATURE}");
        assert!(b.signed(&ok, body, 1_700_000_000));
        assert!(b.signed(&ok, body, 1_700_000_300));
        assert!(!b.signed(&ok, body, 1_700_000_301));
        assert!(!b.signed(&ok, body, 1_699_999_699));
        assert!(!b.signed(&ok, br#"{"id":"evt_2"}"#, 1_700_000_000));
        let other = "0".repeat(64);
        let rolled = format!("v0={other},v1={other},future=x,v1={SIGNATURE},t=1700000000");
        assert!(b.signed(&rolled, body, 1_700_000_000));
        for bad in [
            String::new(),
            "t=1700000000".into(),
            format!("v1={SIGNATURE}"),
            format!("t=1700000000,v0={SIGNATURE}"),
            format!("t=1700000001,v1={SIGNATURE}"),
            format!("t=-9223372036854775808,v1={SIGNATURE}"),
            format!("t=1700000000,v1={}", &SIGNATURE[1..]),
            format!("t=1700000000,v1=é{}", &SIGNATURE[2..]),
        ] {
            assert!(!b.signed(&bad, body, 1_700_000_000), "{bad}");
        }
    }

    #[test]
    fn a_plan_sells_its_first_price_and_keeps_the_others() {
        let b = billing();
        let sold = [("plus", "price_a"), ("pro", "price_b")];
        assert_eq!(
            b.offers,
            sold.map(|(plan, price)| (plan.into(), price.into()))
        );
        assert_eq!(b.plans["price_old"], "plus");
    }

    #[test]
    fn only_open_pages_of_this_customer_are_offered() {
        let reply = json!({"id":"cs_1","status":"open","customer":"cus_1","livemode":false,
            "url":"https://checkout.example/1","metadata":{"price":"price_a"}});
        let read = |field: &str, value: Value| {
            let mut changed = reply.clone();
            changed[field] = value;
            Page::read(&changed, "cus_1", false)
        };
        assert_eq!(read("id", "cs_1".into()).unwrap().price, "price_a");
        assert_eq!(read("metadata", json!({})).unwrap().price, "");
        for (field, value) in [
            ("status", json!("complete")),
            ("customer", json!("cus_2")),
            ("livemode", json!(true)),
            ("url", Value::Null),
            ("url", json!("http://checkout.example/1")),
        ] {
            assert!(read(field, value).is_none(), "{field}");
        }
    }

    #[test]
    fn settings_must_match_the_environment() {
        let build = |key: &str, secret: &str, plans: &str, live| {
            Billing::new(key.into(), secret.into(), plans, String::new(), live).is_ok()
        };
        assert!(build("sk_live_x", "whsec_x", "price_a=plus", true));
        assert!(!build("sk_test_x", "whsec_x", "price_a=plus", true));
        assert!(!build("rk_live_x", "whsec_x", "price_a=plus", false));
        assert!(!build("pk_test_x", "whsec_x", "price_a=plus", false));
        assert!(!build("rk_test_x", "other", "price_a=plus", false));
        for plans in [
            "",
            "price_a",
            "plus=price_a",
            "price_a=free",
            "price_a=",
            "price_a=a,price_a=b",
        ] {
            assert!(!build("rk_test_x", "whsec_x", plans, false), "{plans}");
        }
    }

    #[test]
    fn access_follows_the_current_subscriptions() {
        let plans = billing().plans;
        let check = |found, plan: Option<&str>, id: Option<&str>, problem: Option<&str>| {
            let outcome = decide(found, &plans);
            assert_eq!(outcome.plan.as_deref(), plan);
            assert_eq!(outcome.subscription.as_deref(), id);
            assert_eq!(outcome.problem, problem);
        };
        check(vec![], Some("free"), None, None);
        for status in ["active", "trialing", "past_due"] {
            check(
                vec![subscription("a", status, 1, "price_a")],
                Some("plus"),
                Some("a"),
                None,
            );
        }
        for status in ["unpaid", "paused", "incomplete"] {
            check(
                vec![subscription("a", status, 1, "price_a")],
                Some("free"),
                Some("a"),
                None,
            );
        }
        for status in ["canceled", "incomplete_expired"] {
            check(
                vec![subscription("a", status, 1, "price_a")],
                Some("free"),
                None,
                None,
            );
        }
        check(
            vec![subscription("a", "active", 1, "price_other")],
            None,
            Some("a"),
            Some("unknown_price"),
        );
        // A finished purchase wins over an abandoned one, in either order.
        for flip in [false, true] {
            let mut found = vec![
                subscription("old", "incomplete", 1, "price_a"),
                subscription("new", "active", 2, "price_b"),
            ];
            if flip {
                found.reverse();
            }
            check(found, Some("pro"), Some("new"), None);
        }
        check(
            vec![
                subscription("b", "active", 2, "price_b"),
                subscription("a", "active", 1, "price_a"),
            ],
            Some("plus"),
            Some("a"),
            Some("duplicate_subscription"),
        );
    }

    #[test]
    fn unfamiliar_replies_are_rejected() {
        let reply = json!({"id":"sub_1","status":"active","customer":"cus_1","livemode":false,
            "created":1,"items":{"data":[{"price":{"id":"price_a"}}]}});
        let read = |field: &str, value: Value| {
            let mut changed = reply.clone();
            changed[field] = value;
            Subscription::read(&changed, "cus_1", false)
        };
        assert_eq!(
            read("id", "sub_1".into()).unwrap().price.as_deref(),
            Some("price_a")
        );
        assert!(read("status", "new_status".into()).is_none());
        assert!(read("customer", "cus_2".into()).is_none());
        assert!(read("livemode", true.into()).is_none());
        assert!(read("items", Value::Null).is_none());
        let two = json!({"data":[{"price":{"id":"price_a"}},{"price":{"id":"price_b"}}]});
        assert!(read("items", two).unwrap().price.is_none());
    }

    #[test]
    fn usage_follows_the_billing_period_and_not_the_trial_or_cancellation() {
        for status in ["active", "trialing", "past_due"] {
            let reply = json!({"id":"sub_1","status":status,"customer":"cus_1",
                "livemode":false,"created":1,"trial_end":200,"cancel_at":150,
                "cancel_at_period_end":true,"items":{"data":[{"price":{"id":"price_a"},
                "current_period_start":70,"current_period_end":100}]}});
            let found = Subscription::read(&reply, "cus_1", false).unwrap();
            let outcome = decide(vec![found], &billing().plans);
            let seconds = |d: Option<DateTime<Utc>>| d.map(|d| d.timestamp());
            assert_eq!(
                (seconds(outcome.since), seconds(outcome.until)),
                (Some(70), Some(100)),
                "{status}"
            );
        }
    }

    #[test]
    fn dates_say_when_a_paid_plan_renews_or_ends() {
        let check = |status: &str, changes: Value, renews: Option<i64>, ends: Option<i64>| {
            let mut reply = json!({"id":"sub_1","status":status,"customer":"cus_1",
                "livemode":false,"created":1,"canceled_at":50,"trial_end":200,
                "cancel_at":null,"cancel_at_period_end":false,
                "items":{"data":[{"price":{"id":"price_a"},"current_period_end":100}]}});
            for (field, value) in changes.as_object().unwrap() {
                reply[field] = value.clone();
            }
            let found = Subscription::read(&reply, "cus_1", false).unwrap();
            let outcome = decide(vec![found], &billing().plans);
            let seconds = |d: Option<DateTime<Utc>>| d.map(|d| d.timestamp());
            assert_eq!(
                (seconds(outcome.renews), seconds(outcome.ends)),
                (renews, ends),
                "{status} {changes}"
            );
        };
        let period_end = json!({"cancel_at_period_end":true});
        check("active", json!({}), Some(100), None);
        check("active", period_end.clone(), None, Some(100));
        check("active", json!({"cancel_at":150}), None, Some(150));
        check(
            "active",
            json!({"cancel_at":150,"cancel_at_period_end":true}),
            None,
            Some(150),
        );
        check("trialing", json!({}), Some(200), None);
        check("trialing", period_end.clone(), None, Some(200));
        check("past_due", json!({}), None, None);
        check("past_due", period_end.clone(), None, Some(100));
        for status in ["unpaid", "paused", "incomplete", "canceled"] {
            check(status, json!({}), None, None);
            check(status, period_end.clone(), None, None);
        }
        // Missing or odd dates never reject the reply.
        check("active", json!({"items":{"data":[]}}), None, None);
        for odd in [Value::Null, "soon".into(), 1.5.into(), i64::MAX.into()] {
            let items = json!({"data":[{"price":{"id":"price_a"},"current_period_end":odd}]});
            check("active", json!({"items":items}), None, None);
            check("active", json!({"cancel_at":odd}), Some(100), None);
        }
    }
}
