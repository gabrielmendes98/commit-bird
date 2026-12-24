//! Local mock of the OpenAI and Groq HTTP APIs that Commit Bird calls.
//!
//! Routes (see `docs/ARCHITECTURE.md`, section commit-bird-mock):
//! - `POST /v1/chat/completions`: streamed (SSE) or plain Chat Completions with canned replies
//! - `POST /v1/responses`: streamed Responses (the Ultrafast tier), same replies
//! - `POST /v1/audio/transcriptions`, `POST /openai/v1/audio/transcriptions`: multipart WAV upload
//! - `/skribby/...` and `/vexa/...`: the services that send an agent to a meeting (`agent.rs`)
//! - `GET /health`
//! - `GET /__requests` (last 50 API requests), `DELETE /__requests` (clear and rewind the script)
//!
//! API routes require `Authorization: Bearer <any key>` and honour the control headers
//! `x-mock-status`, `x-mock-delay-ms`, and for chat `x-mock-finish` and `x-mock-refusal`.

pub mod agent;
pub mod chat;
pub mod cli;
pub mod error;
pub mod gh;
mod gh_people;
pub mod gh_pulls;
pub mod gh_state;
pub mod log;
pub mod replies;
pub mod room;
pub mod script;
pub mod transcription;
pub mod wav;

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use axum::Router;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{Method, StatusCode, Uri};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use serde_json::json;
use tokio::net::TcpListener;

use crate::error::ApiError;
use crate::log::{RecordedRequest, RequestLog};

/// Default `PORT`.
pub const DEFAULT_PORT: u16 = 8787;
/// Default `MOCK_DELAY_MS` between streamed chunks.
pub const DEFAULT_DELAY_MS: u64 = 25;
/// Largest request body accepted. Full-screen screenshots arrive base64-encoded inside JSON,
/// far above axum's 2 MB default.
pub const BODY_LIMIT: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct MockConfig {
    /// Pause between streamed chunks.
    pub delay: Duration,
    /// Print one line per API request to stdout.
    pub access_log: bool,
    /// How long a step of an agent's script takes.
    pub agent_step: Duration,
}

impl Default for MockConfig {
    fn default() -> Self {
        Self {
            delay: Duration::from_millis(DEFAULT_DELAY_MS),
            access_log: false,
            agent_step: Duration::from_millis(agent::DEFAULT_STEP_MS),
        }
    }
}

impl MockConfig {
    /// Reads `MOCK_DELAY_MS` and `MOCK_AGENT_STEP_MS`, falling back to the default when unset or not a number.
    pub fn from_env() -> Self {
        let read = |name: &str, default: u64| {
            let value = std::env::var(name).ok();
            let ms = value.and_then(|v| v.trim().parse::<u64>().ok());
            Duration::from_millis(ms.unwrap_or(default))
        };
        Self {
            delay: read("MOCK_DELAY_MS", DEFAULT_DELAY_MS),
            access_log: true,
            agent_step: read("MOCK_AGENT_STEP_MS", agent::DEFAULT_STEP_MS),
        }
    }
}

/// Shared server state.
#[derive(Default)]
pub struct AppState {
    pub config: MockConfig,
    pub log: RequestLog,
    /// Next sentence of the meeting script to return.
    pub script_cursor: AtomicUsize,
    pub completion_ids: AtomicU64,
    pub agents: agent::Agents,
}

impl AppState {
    pub fn new(config: MockConfig) -> Self {
        Self {
            config,
            ..Self::default()
        }
    }

    /// Adds `record` to the request log, echoing it to stdout when the access log is on.
    pub fn record(&self, record: RecordedRequest) {
        if self.config.access_log {
            let detail = record
                .summary
                .get("reply_kind")
                .or_else(|| record.summary.get("text"))
                .map(|v| {
                    format!(
                        " -> {}",
                        log::truncate_chars(v.as_str().unwrap_or_default(), 60)
                    )
                })
                .unwrap_or_default();
            println!(
                "{} {} {} {} model={}{detail}",
                record.timestamp,
                record.method,
                record.path,
                record.status,
                record.model.as_deref().unwrap_or("-"),
            );
        }
        self.log.push(record);
    }
}

/// The mock's router with fresh state.
pub fn app(config: MockConfig) -> Router {
    router(Arc::new(AppState::new(config)))
}

/// The mock's router over existing state.
pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/v1/chat/completions", post(chat::chat_completions))
        .route("/v1/responses", post(chat::responses))
        .route(
            "/v1/audio/transcriptions",
            post(transcription::transcriptions),
        )
        .route(
            "/openai/v1/audio/transcriptions",
            post(transcription::transcriptions),
        )
        .merge(agent::router())
        .route("/health", get(health))
        .route("/__requests", get(list_requests).delete(clear_requests))
        .fallback(unknown_route)
        .method_not_allowed_fallback(wrong_method)
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .with_state(state)
}

/// Serves until `shutdown` resolves.
pub async fn serve(
    listener: TcpListener,
    config: MockConfig,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, app(config))
        .with_graceful_shutdown(shutdown)
        .await
}

async fn health(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "service": "commit-bird-mock",
        "version": env!("CARGO_PKG_VERSION"),
        "delay_ms": state.config.delay.as_millis() as u64,
    }))
}

async fn list_requests(State(state): State<Arc<AppState>>) -> Json<Vec<RecordedRequest>> {
    Json(state.log.snapshot())
}

/// Clears the log and rewinds the meeting script, so each end-to-end test starts the same way.
async fn clear_requests(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let cleared = state.log.clear();
    state.script_cursor.store(0, Ordering::Relaxed);
    Json(json!({ "cleared": cleared }))
}

async fn unknown_route(State(state): State<Arc<AppState>>, method: Method, uri: Uri) -> Response {
    let message = format!(
        "Unknown request URL: {method} {}. Please check the URL for typos.",
        uri.path()
    );
    record_error(
        &state,
        &method,
        &uri,
        ApiError::new(StatusCode::NOT_FOUND, message, "invalid_request_error")
            .with_code("unknown_url"),
    )
}

async fn wrong_method(State(state): State<Arc<AppState>>, method: Method, uri: Uri) -> Response {
    let message = format!("Method {method} is not allowed for {}.", uri.path());
    record_error(
        &state,
        &method,
        &uri,
        ApiError::new(
            StatusCode::METHOD_NOT_ALLOWED,
            message,
            "invalid_request_error",
        ),
    )
}

fn record_error(state: &AppState, method: &Method, uri: &Uri, error: ApiError) -> Response {
    let mut record = RecordedRequest::new(method.as_str(), uri.path());
    record.status = error.status.as_u16();
    record.error = Some(error.message.clone());
    state.record(record);
    error.into_response()
}
