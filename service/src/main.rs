mod answers;
mod auth;
mod billing;
mod config;
mod speech;

use axum::{
    Json, Router,
    extract::{ConnectInfo, DefaultBodyLimit, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use chrono::{DateTime, Utc};
use config::{Binding, Config};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use uuid::Uuid;

type App = Arc<Service>;
struct Service {
    binding: Binding,
    cfg: Config,
    db: PgPool,
    http: reqwest::Client,
}
type Result<T> = std::result::Result<T, Failure>;
#[derive(Clone, Copy)]
struct Failure(StatusCode, &'static str);
const BAD: Failure = Failure(StatusCode::BAD_REQUEST, "invalid_request");
const AUTH: Failure = Failure(StatusCode::UNAUTHORIZED, "sign_in_again");
const DOWN: Failure = Failure(StatusCode::SERVICE_UNAVAILABLE, "temporarily_unavailable");

impl From<sqlx::Error> for Failure {
    fn from(_: sqlx::Error) -> Self {
        DOWN
    }
}
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let mut response = (self.0, Json(json!({"error":self.1}))).into_response();
        response.extensions_mut().insert(self);
        if self.0 == StatusCode::TOO_MANY_REQUESTS {
            response
                .headers_mut()
                .insert("retry-after", "60".parse().unwrap());
        }
        response
    }
}
async fn provider_json(mut response: reqwest::Response) -> Result<Value> {
    const LIMIT: usize = 128 * 1024;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| DOWN)? {
        if chunk.len() > LIMIT - body.len() {
            return Err(DOWN);
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| DOWN)
}

fn random() -> Result<String> {
    let mut buf = [0u8; 32];
    SystemRandom::new().fill(&mut buf).map_err(|_| DOWN)?;
    Ok(B64.encode(buf))
}
fn hash(input: &str) -> Vec<u8> {
    digest::digest(&digest::SHA256, input.as_bytes())
        .as_ref()
        .to_vec()
}
fn bearer(headers: &HeaderMap) -> Result<Vec<u8>> {
    headers
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .filter(|t| t.len() == 43)
        .map(hash)
        .ok_or(AUTH)
}
fn request_id(headers: &HeaderMap) -> Result<Uuid> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .ok_or(BAD)
}
// The plan of an account that may use included services now. The lock keeps two
// requests from taking the same rest of an allowance.
async fn lock_plan(tx: &mut sqlx::PgConnection, session: VerifiedSession) -> Result<String> {
    sqlx::query_scalar(
        "SELECT x.plan FROM bird.accounts a JOIN bird.access x ON x.account_id=a.id
        JOIN bird.sessions s ON s.account_id=a.id
        WHERE a.id=$1 AND NOT a.deleting AND x.state='active'
        AND s.session_id=$2 AND s.expires>now() AND s.valid_until>now() FOR UPDATE OF a,x",
    )
    .bind(session.account_id)
    .bind(session.session_id)
    .fetch_optional(tx)
    .await?
    .ok_or(AUTH)
}
#[derive(Clone, Copy, sqlx::FromRow)]
struct VerifiedSession {
    session_id: Uuid,
    account_id: Uuid,
    billing_owner: bool,
    expires: DateTime<Utc>,
}

impl Service {
    async fn limit(&self, scope: &str, max: i32) -> Result<DateTime<Utc>> {
        // Use the database clock to order identity attempts against resets.
        sqlx::query_scalar(
            "INSERT INTO bird.rates AS r VALUES ($1,1,now()+interval '1 minute')
             ON CONFLICT(scope) DO UPDATE
             SET count=CASE WHEN r.expires<=now() THEN 1 ELSE r.count+1 END,
                 expires=CASE WHEN r.expires<=now() THEN excluded.expires ELSE r.expires END
             WHERE r.expires<=now() OR r.count<$2 RETURNING statement_timestamp()",
        )
        .bind(hash(scope))
        .bind(max)
        .fetch_optional(&self.db)
        .await?
        .ok_or(Failure(StatusCode::TOO_MANY_REQUESTS, "retry_later"))
    }
    async fn identify(&self, h: &HeaderMap) -> Result<VerifiedSession> {
        sqlx::query_as(
            "SELECT s.session_id, s.account_id, s.expires, x.billing_owner=a.id AS billing_owner
             FROM bird.sessions s JOIN bird.accounts a ON a.id=s.account_id
             JOIN bird.access x ON x.account_id=a.id
             WHERE s.token=$1 AND s.expires>now() AND s.valid_until>now() AND NOT a.deleting",
        )
        .bind(bearer(h)?)
        .fetch_optional(&self.db)
        .await?
        .ok_or(AUTH)
    }
    async fn limit_account(&self, session: VerifiedSession) -> Result<()> {
        self.limit(&format!("user:{}", session.account_id), self.cfg.requests)
            .await
            .map(|_| ())
    }
    async fn access(&self, session: VerifiedSession) -> Result<Value> {
        let id = session.account_id;
        let (email, plan, status, owner, used, reset, answers): (
            String,
            String,
            String,
            bool,
            i64,
            DateTime<Utc>,
            i64,
        ) = sqlx::query_as(
            "SELECT email,plan,state,billing_owner=id,used,resets_at,answers
            FROM bird.accounts JOIN bird.access x ON x.account_id=id
            JOIN bird.allowance w ON w.account_id=id WHERE id=$1 AND NOT deleting
            AND EXISTS(SELECT 1 FROM bird.sessions WHERE session_id=$2 AND account_id=$1
                AND expires>now() AND valid_until>now())",
        )
        .bind(id)
        .bind(session.session_id)
        .fetch_optional(&self.db)
        .await?
        .ok_or(AUTH)?;
        let included = self.cfg.included(&plan);
        // Less than the shortest piece cannot be used, so it is not left either.
        let left = Some(included - used).filter(|left| *left >= speech::SHORTEST.into());
        let mut access = json!({"id":id,"email":email,"plan":plan,"state":status,"billingOwner":owner,
            "coding":"personal_subscription","speechProvider":self.cfg.provider,"includedSeconds":included,
            "remainingSeconds":left.unwrap_or(0),"resetsAt":reset,"refreshAfterSeconds":60});
        // Missing where answers are off, so that the desktop doesn't offer them.
        if let Some(cfg) = &self.cfg.answers {
            let included = cfg.included(&plan);
            access["includedAnswers"] = included.into();
            access["remainingAnswers"] = (included - answers).max(0).into();
            access["answerProvider"] = cfg.provider.as_str().into();
        }
        Ok(access)
    }
}

async fn ready(State(s): State<App>) -> Result<StatusCode> {
    config::check(&s.db, &s.binding).await?;
    Ok(StatusCode::NO_CONTENT)
}
// Only public deployment identifiers. Never return database or provider configuration.
async fn deployment(State(s): State<App>) -> Json<Value> {
    Json(json!({"version":1,"environment":s.binding.environment,
        "origin":s.binding.origin,"revision":s.cfg.revision}))
}
async fn session(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let session = s.identify(&h).await?;
    s.limit_account(session).await?;
    Ok(Json(
        json!({"version":1,"expiresAt":session.expires,"access":s.access(session).await?,"signOut":"/v1/logout"}),
    ))
}
async fn guard(State(s): State<App>, mut req: Request, next: Next) -> Result<Response> {
    let path = req.uri().path();
    if path.starts_with("/v1/")
        && req
            .headers()
            .get("x-commit-bird-version")
            .is_some_and(|v| v != "1")
    {
        return Err(Failure(StatusCode::UPGRADE_REQUIRED, "update_desktop"));
    }
    // A redirected database or restored snapshot must fail closed before
    // identity requests, usage reservations or even rate counters are written.
    if path.starts_with("/v1/") {
        config::check(&s.db, &s.binding).await?;
    }
    // Authenticate uploads before buffering them or changing rate counters.
    let upload = if matches!(path, "/v1/transcriptions" | "/v1/answers") {
        Some(s.identify(req.headers()).await?)
    } else {
        None
    };
    if matches!(
        path,
        "/v1/identity" | "/v1/exchange" | "/v1/refresh" | "/v1/transcriptions" | "/v1/answers"
    ) {
        let peer = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|a| a.0.ip())
            .unwrap_or(IpAddr::from([127, 0, 0, 1]));
        let ip = if s.cfg.proxy {
            req.headers()
                .get("x-forwarded-for")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.rsplit(',').next()?.trim().parse::<IpAddr>().ok())
                .unwrap_or(peer)
        } else {
            peer
        };
        let cap = if path == "/v1/identity" { 20 } else { 240 };
        s.limit(&format!("{ip}:{path}"), cap).await?;
    }
    if let Some(session) = upload {
        s.limit_account(session).await?;
        req.extensions_mut().insert(session);
    }
    Ok(next.run(req).await)
}

async fn response_headers(mut res: Response) -> Response {
    // Extractor errors can include field names, input values and parser details.
    // Only responses built by Failure carry a reviewed public error code.
    let status = res.status();
    if (status.is_client_error() || status.is_server_error())
        && res.extensions().get::<Failure>().is_none()
    {
        let code = match status {
            StatusCode::METHOD_NOT_ALLOWED => "method_not_allowed",
            StatusCode::PAYLOAD_TOO_LARGE => "request_too_large",
            StatusCode::UNSUPPORTED_MEDIA_TYPE => "unsupported_media_type",
            StatusCode::REQUEST_TIMEOUT => "request_timeout",
            _ if status.is_server_error() => "temporarily_unavailable",
            _ => "invalid_request",
        };
        let mut safe = Failure(status, code).into_response();
        if let Some(allow) = res.headers_mut().remove("allow") {
            safe.headers_mut().insert("allow", allow);
        }
        res = safe;
    }
    let headers = res.headers_mut();
    headers.insert("cache-control", "no-store".parse().unwrap());
    headers.insert("referrer-policy", "no-referrer".parse().unwrap());
    headers.insert("x-content-type-options", "nosniff".parse().unwrap());
    headers.insert("content-security-policy","default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'".parse().unwrap());
    res
}
fn routes(s: App) -> Router {
    Router::new()
        .route("/health", get(|| async { StatusCode::NO_CONTENT }))
        .route("/ready", get(ready))
        .route("/v1/deployment", get(deployment))
        .route(
            "/authorize",
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .route(
            "/account",
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .route(
            "/account.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/account.js"),
                )
            }),
        )
        .route(
            "/auth.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/auth.js"),
                )
            }),
        )
        .route(
            "/auth.css",
            get(|| async {
                (
                    [("content-type", "text/css")],
                    include_str!("../web/auth.css"),
                )
            }),
        )
        .route("/v1/identity", post(auth::identity))
        .route("/v1/exchange", post(auth::exchange))
        .route("/v1/refresh", post(auth::refresh))
        .route("/v1/session", get(session))
        .route("/v1/access", get(session))
        .route("/v1/logout", post(auth::logout))
        .route("/v1/logout-all", post(auth::logout_all))
        .route("/v1/account", axum::routing::delete(auth::delete))
        .route("/v1/plans", get(billing::plans))
        .route("/v1/checkout", post(billing::checkout))
        .route("/v1/portal", post(billing::portal))
        .route(
            "/billing",
            get(|| async { Html(include_str!("../web/billing.html")) }),
        )
        .route(
            "/v1/stripe/events",
            post(billing::events).layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            "/v1/transcriptions",
            post(speech::transcribe).layer(DefaultBodyLimit::max(1_920_044)),
        )
        .route(
            "/v1/answers",
            post(answers::answer).layer(DefaultBodyLimit::max(answers::BODY)),
        )
        .fallback(|| async { Failure(StatusCode::NOT_FOUND, "unknown_route") })
        .layer(DefaultBodyLimit::max(8192))
        .layer(middleware::from_fn_with_state(s.clone(), guard))
        .layer(tower_http::timeout::TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(55),
        ))
        .layer(middleware::map_response(response_headers))
        .with_state(s)
}

enum Mode {
    Start,
    CheckConfig,
    PrepareDeploy,
    CheckDatabase,
    MigrateOnly,
    ServeOnly,
}

impl Mode {
    fn parse() -> Self {
        let mut args = std::env::args_os().skip(1);
        match (args.next().as_deref(), args.next()) {
            (None, None) => Self::Start,
            (Some(arg), None) if arg == "--prepare-deploy" => Self::PrepareDeploy,
            (Some(arg), None) if arg == "--check-config" => Self::CheckConfig,
            (Some(arg), None) if arg == "--check-database" => Self::CheckDatabase,
            (Some(arg), None) if arg == "--migrate-only" => Self::MigrateOnly,
            (Some(arg), None) if arg == "--serve-only" => Self::ServeOnly,
            _ => {
                eprintln!(
                    "Usage: commit-bird-api [--prepare-deploy|--check-config|--check-database|--migrate-only|--serve-only]"
                );
                std::process::exit(2)
            }
        }
    }
}

fn invalid_config<T>(_: Failure) -> T {
    eprintln!("Invalid API configuration. See service/README.md.");
    std::process::exit(2)
}

#[tokio::main]
async fn main() {
    let mode = Mode::parse();
    let (binding, database) = Binding::load().unwrap_or_else(invalid_config);
    let api = match mode {
        Mode::CheckDatabase | Mode::MigrateOnly => None,
        _ => Some(Config::load(&binding).unwrap_or_else(invalid_config)),
    };
    if matches!(mode, Mode::CheckConfig) {
        println!("API configuration valid.");
        return;
    }
    if matches!(mode, Mode::Start) && binding.environment != "local" {
        eprintln!("Hosted deployments require --prepare-deploy followed by --serve-only.");
        std::process::exit(2);
    }
    let Ok(db) = PgPoolOptions::new()
        .max_connections(12)
        .acquire_timeout(Duration::from_secs(3))
        .connect_with(database)
        .await
    else {
        eprintln!("Database unavailable.");
        std::process::exit(3)
    };
    let result = match mode {
        Mode::Start | Mode::MigrateOnly | Mode::PrepareDeploy => {
            tokio::time::timeout(Duration::from_secs(90), config::migrate(&db, &binding))
                .await
                .unwrap_or(Err(DOWN))
        }
        Mode::CheckDatabase | Mode::ServeOnly => config::verify_schema(&db, &binding).await,
        Mode::CheckConfig => unreachable!(),
    };
    if result.is_err() {
        eprintln!("Database migration or environment check failed.");
        std::process::exit(4)
    }
    let Some((cfg, bind)) = api.filter(|_| !matches!(mode, Mode::PrepareDeploy)) else {
        db.close().await;
        println!("Database binding and migration history verified.");
        return;
    };
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(35))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("HTTP client");
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .expect("API port unavailable");
    let state = Arc::new(Service {
        binding,
        cfg,
        db,
        http,
    });
    let worker = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            if auth::retry_deletions(&worker).await.is_err() {
                eprintln!("Account deletion recovery unavailable.");
            }
        }
    });
    tokio::spawn(billing::run(state.clone()));
    let cleanup = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(300));
        loop {
            tick.tick().await;
            if config::check(&cleanup.db, &cleanup.binding).await.is_err() {
                continue;
            }
            for sql in [
                "DELETE FROM bird.grants WHERE expires<now()",
                "DELETE FROM bird.sessions WHERE valid_until<now()",
                "DELETE FROM bird.rates WHERE expires<now()",
                "DELETE FROM bird.chunks c USING bird.allowance w WHERE w.account_id=c.account_id
                 AND c.created<=now()-interval '2 minutes' AND (NOT c.complete OR c.created<w.keeps)",
                "DELETE FROM bird.answers n USING bird.allowance w WHERE w.account_id=n.account_id
                 AND n.created<=now()-interval '2 minutes' AND (NOT n.complete OR n.created<w.keeps)",
            ] {
                let _ = sqlx::query(sql).execute(&cleanup.db).await;
            }
        }
    });
    println!("Commit Bird API ready");
    axum::serve(
        listener,
        routes(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("service stopped");
}
