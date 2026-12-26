use super::*;
use axum::body::Bytes;
use ring::hmac;
use std::collections::HashMap;
use tokio::sync::Notify;

// Pinned so that an account-wide upgrade in Stripe cannot change the replies.
const API_VERSION: &str = "2026-12-16.endive";
const TOLERANCE_SECONDS: u64 = 300;
pub const DISABLED: Failure = Failure(StatusCode::CONFLICT, "billing_not_enabled");

pub struct Billing {
    key: String,
    signing: hmac::Key,
    endpoint: String,
    live: bool,
    plans: HashMap<String, String>,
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
        }
        Ok(Self {
            key,
            signing: hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
            endpoint,
            live,
            plans: prices,
            wake: Notify::new(),
        })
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
        Some(Self {
            id: value["id"].as_str()?.into(),
            status: status.into(),
            created: value["created"].as_i64()?,
            price: match items.as_slice() {
                [item] => item["price"]["id"].as_str().map(str::to_owned),
                _ => None,
            },
        })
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
    // None keeps the current plan and schedules another attempt.
    plan: Option<String>,
    problem: Option<&'static str>,
}

fn decide(mut found: Vec<Subscription>, plans: &HashMap<String, String>) -> Outcome {
    found.retain(|s| !matches!(s.status.as_str(), "canceled" | "incomplete_expired"));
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
        subscription: current.map(|s| s.id),
    }
}

async fn subscriptions(
    s: &Service,
    billing: &Billing,
    customer: &str,
) -> std::result::Result<Vec<Subscription>, &'static str> {
    const UNEXPECTED: &str = "unexpected_reply";
    let mut found: Vec<Subscription> = Vec::new();
    for _ in 0..10 {
        let mut query = vec![("customer", customer), ("limit", "10")];
        if let Some(last) = found.last() {
            query.push(("starting_after", &last.id));
        }
        // Stripe omits canceled subscriptions unless they are requested.
        let url = reqwest::Url::parse_with_params(
            &format!("{}/v1/subscriptions", billing.endpoint),
            &query,
        )
        .map_err(|_| UNEXPECTED)?;
        let res = s
            .http
            .get(url)
            .bearer_auth(&billing.key)
            .header("stripe-version", API_VERSION)
            .send()
            .await
            .map_err(|_| "stripe_unavailable")?;
        match res.status().as_u16() {
            200 => {}
            400 | 404 => return Err("customer_rejected"),
            401 | 403 => return Err("stripe_access_denied"),
            _ => return Err("stripe_unavailable"),
        }
        let page = provider_json(res).await.map_err(|_| UNEXPECTED)?;
        for value in page["data"].as_array().ok_or(UNEXPECTED)? {
            found.push(Subscription::read(value, customer, billing.live).ok_or(UNEXPECTED)?);
        }
        if !page["has_more"].as_bool().ok_or(UNEXPECTED)? {
            return Ok(found);
        }
    }
    Err(UNEXPECTED)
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
        let Some(claim) = claim else { return Ok(()) };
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
async fn record(s: &Service, claim: &Claim, outcome: Outcome) -> Result<()> {
    let settled = outcome.plan.is_some();
    let mut tx = s.db.begin().await?;
    let saved = sqlx::query(
        "UPDATE bird.access SET
             subscription_ref=CASE WHEN $4 THEN $5 ELSE subscription_ref END,
             billing_status=CASE WHEN $4 THEN $6 ELSE billing_status END,
             billing_checked_at=CASE WHEN $4 THEN now() ELSE billing_checked_at END,
             plan=COALESCE($7,plan), billing_problem=$8,
             billing_attempts=CASE WHEN $9 THEN 0 ELSE billing_attempts+1 END,
             billing_check_at=CASE WHEN billing_check_at<>$3 THEN billing_check_at
                 WHEN $9 THEN now()+interval '1 day'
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
            "price_a=plus, price_b=pro",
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
}
