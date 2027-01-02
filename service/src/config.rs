use super::*;
use sqlx::postgres::PgConnectOptions;
use std::{collections::HashMap, env::var};

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();

pub struct Binding {
    pub environment: String,
    pub origin: String,
    pub issuer: String,
}

// Included AI answers. Absent while they are not configured.
pub struct Answers {
    pub provider: String,
    pub key: String,
    pub endpoint: String,
    // The longest answer, in tokens.
    pub tokens: u32,
    limits: HashMap<String, i64>,
}
impl Answers {
    // Free and a plan that is no longer configured have none.
    pub fn included(&self, plan: &str) -> i64 {
        self.limits.get(plan).copied().unwrap_or(0)
    }
}

pub struct Config {
    pub public: String,
    pub admin: String,
    pub provider: String,
    pub key: String,
    pub endpoint: String,
    // Transcription each plan includes. Free is always present.
    limits: HashMap<String, i64>,
    pub requests: i32,
    pub revision: String,
    pub speech_budget: i64,
    pub proxy: bool,
    pub billing: Option<billing::Billing>,
    pub answers: Option<Answers>,
}
fn setting(name: &str) -> Result<String> {
    var(name).ok().filter(|s| !s.trim().is_empty()).ok_or(BAD)
}
// All three settings belong together. With none of them billing stays off.
fn stripe(live: bool, endpoint: String) -> Result<Option<billing::Billing>> {
    let [key, secret, plans] = [
        "BIRD_STRIPE_KEY",
        "BIRD_STRIPE_WEBHOOK_SECRET",
        "BIRD_STRIPE_PLANS",
    ]
    .map(|name| setting(name).ok());
    match (key, secret, plans) {
        (None, None, None) => Ok(None),
        (Some(key), Some(secret), Some(plans)) => {
            billing::Billing::new(key, secret, &plans, endpoint, live).map(Some)
        }
        _ => Err(BAD),
    }
}
const MONTH: i64 = 2_678_400;
fn allowance(raw: &str, most: i64) -> Result<i64> {
    raw.trim()
        .parse()
        .ok()
        .filter(|amount| (1..=most).contains(amount))
        .ok_or(BAD)
}
// "plus=108000,pro=360000". Every plan on sale needs a limit, and a smaller one
// than Free can only be a mistake.
fn limits<'a>(
    free: i64,
    paid: &str,
    most: i64,
    mut sold: impl Iterator<Item = &'a String>,
) -> Result<HashMap<String, i64>> {
    let mut limits = HashMap::from([("free".into(), free)]);
    for pair in paid.split(',').filter(|_| !paid.is_empty()) {
        let (plan, amount) = pair.trim().split_once('=').ok_or(BAD)?;
        let amount = allowance(amount, most)?;
        if amount < free || limits.insert(plan.into(), amount).is_some() {
            return Err(BAD);
        }
    }
    if !sold.all(|plan| limits.contains_key(plan)) {
        return Err(BAD);
    }
    Ok(limits)
}
// The first three settings belong together. With none of them answers stay off.
fn answers<'a>(
    binding: &Binding,
    sold: impl Iterator<Item = &'a String>,
) -> Result<Option<Answers>> {
    let [provider, key, plans, tokens] = [
        "BIRD_ANSWER_PROVIDER",
        "BIRD_ANSWER_KEY",
        "BIRD_PLAN_ANSWERS",
        "BIRD_ANSWER_TOKENS",
    ]
    .map(|name| setting(name).ok());
    let (provider, key, plans) = match (provider, key, plans) {
        (None, None, None) => return Ok(None),
        (Some(provider), Some(key), Some(plans)) => (provider, key, plans),
        _ => return Err(BAD),
    };
    let endpoint = match provider.as_str() {
        "openai" => "https://api.openai.com/v1/chat/completions".into(),
        "fixture" if binding.environment == "local" => {
            format!("{}/chat/completions", binding.issuer)
        }
        _ => return Err(BAD),
    };
    // Ticket drafts for a meeting with 20 tasks need about 2,000.
    let tokens = tokens.map_or(Ok(4000), |raw| raw.trim().parse());
    Ok(Some(Answers {
        provider,
        key,
        endpoint,
        tokens: tokens
            .ok()
            .filter(|n| (500..=8000).contains(n))
            .ok_or(BAD)?,
        limits: limits(0, &plans, 100_000, sold)?,
    }))
}
fn origin(raw: String, local: bool) -> Result<String> {
    let url = reqwest::Url::parse(&raw).map_err(|_| BAD)?;
    if url.origin().ascii_serialization() != raw
        || !(url.scheme() == "https"
            || (local && url.scheme() == "http" && url.host_str() == Some("127.0.0.1")))
    {
        return Err(BAD);
    }
    Ok(raw)
}
impl Binding {
    pub fn load() -> Result<(Self, PgConnectOptions)> {
        let environment = setting("BIRD_ENV")?;
        // Never initialize a production database from the wrong Railway environment.
        if let Ok(name) = var("RAILWAY_ENVIRONMENT_NAME")
            && (name != environment || environment == "local")
        {
            return Err(BAD);
        }
        let local = environment == "local";
        if !matches!(environment.as_str(), "local" | "staging" | "production") {
            return Err(BAD);
        }
        let database = setting("BIRD_DATABASE_URL")?;
        let parsed = reqwest::Url::parse(&database).map_err(|_| BAD)?;
        let options = database.parse::<PgConnectOptions>().map_err(|_| BAD)?;
        if !matches!(parsed.scheme(), "postgres" | "postgresql")
            || parsed.host_str() != Some(options.get_host())
            || options.get_socket().is_some()
            || options.get_port() == 0
            || parsed
                .query_pairs()
                .any(|(k, _)| matches!(&*k, "host" | "hostaddr" | "ssl-mode"))
        {
            return Err(BAD);
        }
        if local {
            if !matches!(parsed.host_str(), Some("localhost" | "127.0.0.1")) {
                return Err(BAD);
            }
        } else if !parsed
            .query_pairs()
            .any(|(k, v)| k == "sslmode" && v == "verify-full")
            || parsed.query_pairs().filter(|(k, _)| k == "sslmode").count() != 1
        {
            return Err(BAD);
        }
        Ok((
            Self {
                environment,
                issuer: origin(setting("BIRD_SUPABASE_URL")?, local)?,
                origin: origin(setting("BIRD_ORIGIN")?, local)?,
            },
            options,
        ))
    }
}

impl Config {
    pub fn load(binding: &Binding) -> Result<(Self, SocketAddr)> {
        let local = binding.environment == "local";
        let port = setting("PORT")?.parse::<u16>().map_err(|_| BAD)?;
        if port == 0 {
            return Err(BAD);
        }
        let bind = SocketAddr::from((if local { [127, 0, 0, 1] } else { [0, 0, 0, 0] }, port));
        let provider = setting("BIRD_PROVIDER")?;
        let endpoint = match provider.as_str() {
            "groq" => "https://api.groq.com/openai/v1/audio/transcriptions".into(),
            "openai" => "https://api.openai.com/v1/audio/transcriptions".into(),
            "fixture" if local => format!("{}/audio/transcriptions", binding.issuer),
            _ => return Err(BAD),
        };
        let free = allowance(&setting("BIRD_INCLUDED_SECONDS")?, MONTH)?;
        let revision = match (var("RAILWAY_GIT_COMMIT_SHA"), setting("BIRD_REVISION")) {
            (Ok(sha), Ok(explicit)) if sha != explicit => return Err(BAD),
            (Ok(sha), _) | (_, Ok(sha)) => sha,
            _ if local => "local".into(),
            _ => return Err(BAD),
        };
        if !(local && revision == "local")
            && (revision.len() != 40
                || !revision
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')))
        {
            return Err(BAD);
        }
        let speech_budget = match var("BIRD_SPEECH_BUDGET_SECONDS") {
            Ok(raw) => raw
                .parse::<i64>()
                .ok()
                .filter(|v| *v == 0 || (10..=1_000_000_000_000).contains(v))
                .ok_or(BAD)?,
            Err(std::env::VarError::NotPresent) if local => 1_000_000,
            _ => return Err(BAD),
        };
        let requests = var("BIRD_REQUESTS_PER_MINUTE")
            .unwrap_or_else(|_| "90".into())
            .parse::<i32>()
            .map_err(|_| BAD)?;
        if !(1..=600).contains(&requests) {
            return Err(BAD);
        }
        let public = setting("BIRD_SUPABASE_PUBLISHABLE_KEY")?;
        let admin = setting("BIRD_SUPABASE_SECRET_KEY")?;
        if public == admin {
            return Err(BAD);
        }
        let stripe_api = if provider == "fixture" {
            format!("{}/stripe", binding.issuer)
        } else {
            "https://api.stripe.com".into()
        };
        let billing = stripe(binding.environment == "production", stripe_api)?;
        Ok((
            Self {
                limits: limits(
                    free,
                    &setting("BIRD_PLAN_SECONDS").unwrap_or_default(),
                    MONTH,
                    billing.iter().flat_map(|b| b.sold()),
                )?,
                answers: answers(binding, billing.iter().flat_map(|b| b.sold()))?,
                billing,
                public,
                admin,
                provider,
                key: setting("BIRD_SPEECH_KEY")?,
                endpoint,
                requests,
                revision,
                speech_budget,
                proxy: !local && var("BIRD_TRUST_PROXY").as_deref() == Ok("1"),
            },
            bind,
        ))
    }
    // A plan that is no longer configured keeps the Free limit.
    pub fn included(&self, plan: &str) -> i64 {
        self.limits
            .get(plan)
            .unwrap_or(&self.limits["free"])
            .to_owned()
    }
}

pub async fn verify_schema(db: &PgPool, cfg: &Binding) -> Result<()> {
    check(db, cfg).await?;
    // SQLx's migration runner may create its bookkeeping table. A read-only
    // deployment check must also leave an uninitialized database untouched.
    let applied: Vec<(i64, bool, Vec<u8>)> = sqlx::query_as(
        "SELECT version, success, checksum FROM public._sqlx_migrations ORDER BY version",
    )
    .fetch_all(db)
    .await?;
    let expected = MIGRATOR
        .iter()
        .filter(|m| !m.migration_type.is_down_migration())
        .map(|m| (m.version, true, m.checksum.as_ref()));
    if !applied
        .iter()
        .map(|(v, ok, sum)| (*v, *ok, sum.as_slice()))
        .eq(expected)
    {
        return Err(DOWN);
    }
    // History alone cannot detect a partial restore that omitted a table.
    let complete: bool = sqlx::query_scalar(
        "SELECT bool_and(to_regclass(name) IS NOT NULL) AND EXISTS (
            SELECT 1 FROM pg_attribute WHERE attrelid=to_regclass('bird.sessions')
            AND attname='session_id' AND attnotnull AND NOT attisdropped AND atttypid='uuid'::regtype
        ) AND EXISTS (
            SELECT 1 FROM pg_attribute WHERE attrelid=to_regclass('bird.accounts')
            AND attname='sign_in_after' AND NOT attisdropped AND atttypid='timestamptz'::regtype
        ) AND EXISTS (
            SELECT 1 FROM pg_attribute WHERE attrelid=to_regclass('bird.access')
            AND attname='billing_check_at' AND attnotnull AND NOT attisdropped AND atttypid='timestamptz'::regtype
        ) AND EXISTS (
            SELECT 1 FROM pg_attribute WHERE attrelid=to_regclass('bird.access')
            AND attname='billing_lock' AND NOT attisdropped AND atttypid='timestamptz'::regtype
        ) AND EXISTS (
            SELECT 1 FROM pg_attribute WHERE attrelid=to_regclass('bird.access')
            AND attname='checkout_until' AND NOT attisdropped AND atttypid='timestamptz'::regtype
        ) FROM unnest(ARRAY[
            'bird.accounts','bird.access','bird.events','bird.grants','bird.sessions',
            'bird.speech_dispatch','bird.rates','bird.chunks','bird.answers','bird.allowance','bird.operational_summary'
        ]) AS objects(name)",
    )
    .fetch_one(db)
    .await?;
    if !complete {
        return Err(DOWN);
    }
    Ok(())
}

pub async fn migrate(db: &PgPool, cfg: &Binding) -> Result<()> {
    // SQLx creates its history table in the first schema on the search path.
    let public: bool = sqlx::query_scalar("SELECT current_schema() = 'public'")
        .fetch_one(db)
        .await?;
    if !public {
        return Err(DOWN);
    }
    let initialized: bool = sqlx::query_scalar(
        "SELECT to_regnamespace('bird') IS NOT NULL OR to_regclass('public._sqlx_migrations') IS NOT NULL",
    )
    .fetch_one(db)
    .await?;
    if initialized {
        check(db, cfg).await?
    }
    MIGRATOR.run(db).await.map_err(|_| DOWN)?;
    sqlx::query(
        "INSERT INTO bird.environment(name,issuer,origin) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",
    )
    .bind(&cfg.environment)
    .bind(&cfg.issuer)
    .bind(&cfg.origin)
    .execute(db)
    .await?;
    verify_schema(db, cfg).await
}
pub(crate) async fn check(db: &PgPool, cfg: &Binding) -> Result<()> {
    sqlx::query("SELECT 1 FROM bird.environment WHERE name=$1 AND issuer=$2 AND origin=$3")
        .bind(&cfg.environment)
        .bind(&cfg.issuer)
        .bind(&cfg.origin)
        .fetch_one(db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_plan_on_sale_needs_a_limit() {
        let sold = ["plus".to_string(), "pro".to_string()];
        let read = |paid: &str, sold: &[String]| limits(60, paid, MONTH, sold.iter()).ok();
        let found = read("plus=600, pro=1200", &sold).unwrap();
        assert_eq!(
            (found["free"], found["plus"], found["pro"]),
            (60, 600, 1200)
        );
        assert_eq!(read("", &[]).unwrap().len(), 1);
        for paid in [
            "",
            "plus=600",
            "plus=600,pro=59",
            "plus=600,pro=0",
            "plus=600,pro=2678401",
            "plus=600,pro=1200,plus=700",
            "plus=600,pro=1200,free=90",
            "plus=600,pro=",
            "plus=600,pro=1200,",
        ] {
            assert!(read(paid, &sold).is_none(), "{paid}");
        }
    }
}
