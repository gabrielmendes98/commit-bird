use super::*;
use std::env::var;

pub struct Config {
    pub environment: String,
    pub origin: String,
    pub issuer: String,
    pub public: String,
    pub admin: String,
    pub provider: String,
    pub key: String,
    pub endpoint: String,
    pub seconds: i64,
    pub requests: i32,
    pub proxy: bool,
}
fn setting(name: &str) -> Result<String> {
    var(name).ok().filter(|s| !s.trim().is_empty()).ok_or(BAD)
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
impl Config {
    pub fn load() -> Result<(Self, String, SocketAddr)> {
        let environment = setting("BIRD_ENV")?;
        let local = environment == "local";
        if !matches!(environment.as_str(), "local" | "staging" | "production") {
            return Err(BAD);
        }
        let port = setting("PORT")?.parse::<u16>().map_err(|_| BAD)?;
        let bind = SocketAddr::from((if local { [127, 0, 0, 1] } else { [0, 0, 0, 0] }, port));
        let database = setting("BIRD_DATABASE_URL")?;
        let parsed = reqwest::Url::parse(&database).map_err(|_| BAD)?;
        if !matches!(parsed.scheme(), "postgres" | "postgresql") {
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
        let issuer = origin(setting("BIRD_SUPABASE_URL")?, local)?;
        let origin_url = origin(setting("BIRD_ORIGIN")?, local)?;
        let provider = setting("BIRD_PROVIDER")?;
        let endpoint = match provider.as_str() {
            "groq" => "https://api.groq.com/openai/v1/audio/transcriptions".into(),
            "openai" => "https://api.openai.com/v1/audio/transcriptions".into(),
            "fixture" if local => format!("{issuer}/audio/transcriptions"),
            _ => return Err(BAD),
        };
        let seconds = setting("BIRD_INCLUDED_SECONDS")?
            .parse::<i64>()
            .map_err(|_| BAD)?;
        let requests = var("BIRD_REQUESTS_PER_MINUTE")
            .unwrap_or_else(|_| "90".into())
            .parse::<i32>()
            .map_err(|_| BAD)?;
        if !(1..=2678400).contains(&seconds) || !(1..=600).contains(&requests) {
            return Err(BAD);
        }
        let public = setting("BIRD_SUPABASE_PUBLISHABLE_KEY")?;
        let admin = setting("BIRD_SUPABASE_SECRET_KEY")?;
        if public == admin {
            return Err(BAD);
        }
        Ok((
            Self {
                environment,
                origin: origin_url,
                issuer,
                public,
                admin,
                provider,
                key: setting("BIRD_SPEECH_KEY")?,
                endpoint,
                seconds,
                requests,
                proxy: !local && var("BIRD_TRUST_PROXY").as_deref() == Ok("1"),
            },
            database,
            bind,
        ))
    }
}
pub async fn migrate(db: &PgPool, cfg: &Config) -> Result<()> {
    let bound: bool = sqlx::query_scalar("SELECT to_regclass('bird.environment') IS NOT NULL")
        .fetch_one(db)
        .await?;
    if bound {
        check(db, cfg).await?
    }
    sqlx::migrate!().run(db).await.map_err(|_| DOWN)?;
    sqlx::query(
        "INSERT INTO bird.environment(name,issuer,origin) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",
    )
    .bind(&cfg.environment)
    .bind(&cfg.issuer)
    .bind(&cfg.origin)
    .execute(db)
    .await?;
    check(db, cfg).await
}
pub(crate) async fn check(db: &PgPool, cfg: &Config) -> Result<()> {
    sqlx::query("SELECT 1 FROM bird.environment WHERE name=$1 AND issuer=$2 AND origin=$3")
        .bind(&cfg.environment)
        .bind(&cfg.issuer)
        .bind(&cfg.origin)
        .fetch_one(db)
        .await?;
    Ok(())
}
