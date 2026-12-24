//! Streamed Chat Completions, and Responses for the Ultrafast tier
//! (`src/providers/openai.ts`), over `reqwest`, with the
//! request, retry, error and stream handling of the `openai` npm SDK (v6) it used:
//! `timeout: 60_000` until the response headers arrive, `maxRetries: 1`, status errors
//! formatted by `APIError.makeMessage`, and the SDK's SSE decoder.

use std::hash::{BuildHasher, Hasher};
use std::sync::Mutex;
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap};
use commit_bird_core::config::ServiceTier;
use serde::Serialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::js;
use crate::request::AgentRequest;
use crate::service::AgentProvider;

/// `APIUserAbortError`: the request was cancelled or the provider disposed.
pub const ABORTED_MESSAGE: &str = "Request was aborted.";
/// `APIConnectionTimeoutError`.
pub const TIMEOUT_MESSAGE: &str = "Request timed out.";
/// `APIConnectionError`.
pub const CONNECTION_MESSAGE: &str = "Connection error.";
pub const REFUSAL_MESSAGE: &str = "The agent declined this request.";
pub const CONTENT_FILTER_MESSAGE: &str = "The agent response was blocked by the provider's content filter.";
pub const LENGTH_MESSAGE: &str = "The agent response reached the provider's output limit. Try a shorter request.";
pub const EMPTY_MESSAGE: &str = "The agent returned an empty response. Check that the model supports this request.";
pub const ULTRAFAST_INCOMPLETE_MESSAGE: &str = "The Ultrafast response ended before completion.";
pub const ULTRAFAST_FAILED_MESSAGE: &str = "The Ultrafast response failed.";
pub const ULTRAFAST_CUT_MESSAGE: &str = "The Ultrafast response stream ended before completion.";

/// `reasoning_effort` for the live meeting models (`src/providers/openai.ts:7`); unknown
/// and custom model IDs keep the API default.
pub fn reasoning_effort(model: &str) -> Option<&'static str> {
    match model {
        "gpt-6.2-sol" | "gpt-6.1-terra" | "gpt-6-luna" => Some("low"),
        "gpt-6.2-astra" => Some("medium"),
        "gpt-5.4-mini" => Some("none"),
        _ => None,
    }
}

#[derive(Serialize)]
struct ChatBody<'a> {
    model: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    service_tier: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'static str>,
    messages: (SystemMessage<'a>, UserMessage<'a>),
    stream: bool,
}

#[derive(Serialize)]
struct SystemMessage<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Serialize)]
struct UserMessage<'a> {
    role: &'static str,
    content: Vec<ContentPart<'a>>,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ContentPart<'a> {
    Text { text: &'a str },
    ImageUrl { image_url: ImageUrl },
}

#[derive(Serialize)]
struct ImageUrl {
    url: String,
}

/// The body of a streaming Responses request (Ultrafast).
#[derive(Serialize)]
struct ResponsesBody<'a> {
    model: &'a str,
    service_tier: &'static str,
    reasoning: Reasoning,
    instructions: &'a str,
    input: [ResponsesInput<'a>; 1],
    store: bool,
    stream: bool,
}

#[derive(Serialize)]
struct Reasoning {
    #[serde(skip_serializing_if = "Option::is_none")]
    effort: Option<&'static str>,
}

#[derive(Serialize)]
struct ResponsesInput<'a> {
    role: &'static str,
    content: Vec<ResponsesPart<'a>>,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ResponsesPart<'a> {
    InputText { text: &'a str },
    InputImage { image_url: String, detail: &'static str },
}

/// The OpenAI adapter.
pub struct OpenAiProvider {
    api_key: String,
    model: String,
    service_tier: Option<ServiceTier>,
    base_url: String,
    client: reqwest::Client,
    /// Cancelled by [`OpenAiProvider::dispose`]; replaced so later requests still work.
    active: Mutex<CancellationToken>,
    timeout: Duration,
    retry_base: Duration,
}

impl OpenAiProvider {
    pub const DEFAULT_BASE_URL: &'static str = "https://api.openai.com/v1";

    /// `base_url` is the API root such as `https://api.openai.com/v1`; empty uses that.
    pub fn new(api_key: impl Into<String>, model: impl Into<String>, base_url: impl Into<String>) -> Self {
        let base_url: String = base_url.into();
        let base_url = if base_url.is_empty() { Self::DEFAULT_BASE_URL.to_string() } else { base_url };
        Self {
            api_key: api_key.into(),
            model: model.into(),
            service_tier: None,
            base_url: base_url.trim_end_matches('/').to_string(),
            client: reqwest::Client::new(),
            active: Mutex::new(CancellationToken::new()),
            timeout: Duration::from_secs(60),
            retry_base: Duration::from_millis(500),
        }
    }

    /// The paid processing tier of the configured model (`AgentConfig::service_tier`).
    pub fn with_service_tier(mut self, tier: Option<ServiceTier>) -> Self {
        self.service_tier = tier;
        self
    }

    /// Overrides the 60 s time limit for receiving the response headers.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Overrides the 0.5 s base delay before the retry (the SDK applies up to 25 % jitter).
    pub fn with_retry_delay(mut self, delay: Duration) -> Self {
        self.retry_base = delay;
        self
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    fn shutdown_token(&self) -> CancellationToken {
        self.active.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
    }

    /// Aborts every active request (`dispose()` in the original).
    pub fn dispose(&self) {
        let mut active = self.active.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        active.cancel();
        *active = CancellationToken::new();
    }

    /// Streams one answer. `on_text` receives the accumulated text after each delta; the
    /// result is trimmed. Cancelling `cancel` or disposing the provider fails the call
    /// with "Request was aborted.".
    pub async fn answer(
        &self,
        request: &AgentRequest,
        mut on_text: impl FnMut(&str) + Send,
        cancel: CancellationToken,
    ) -> Result<String, String> {
        let shutdown = self.shutdown_token();
        if cancel.is_cancelled() || shutdown.is_cancelled() {
            return Err(ABORTED_MESSAGE.into());
        }
        let ultrafast = self.service_tier == Some(ServiceTier::Ultrafast);
        let (path, body) = if ultrafast { ("responses", self.responses_body(request)?) } else { ("chat/completions", self.body(request)?) };
        let work = async {
            let response = self.send(path, body).await?;
            read_stream(response, ultrafast, &mut on_text).await
        };
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(ABORTED_MESSAGE.into()),
            _ = shutdown.cancelled() => Err(ABORTED_MESSAGE.into()),
            result = work => result,
        }
    }

    fn body(&self, request: &AgentRequest) -> Result<Vec<u8>, String> {
        let mut content = Vec::new();
        if let Some(text) = request.text.as_deref().filter(|text| !text.is_empty()) {
            content.push(ContentPart::Text { text });
        }
        for image in &request.images {
            content.push(ContentPart::ImageUrl {
                image_url: ImageUrl { url: format!("data:{};base64,{}", image.mime, image.base64) },
            });
        }
        let body = ChatBody {
            model: &self.model,
            service_tier: self.service_tier.map(ServiceTier::as_str),
            reasoning_effort: reasoning_effort(&self.model),
            messages: (
                SystemMessage { role: "system", content: &request.instructions },
                UserMessage { role: "user", content },
            ),
            stream: true,
        };
        serde_json::to_vec(&body).map_err(|error| error.to_string())
    }

    fn responses_body(&self, request: &AgentRequest) -> Result<Vec<u8>, String> {
        let mut content = Vec::new();
        if let Some(text) = request.text.as_deref().filter(|text| !text.is_empty()) {
            content.push(ResponsesPart::InputText { text });
        }
        for image in &request.images {
            content.push(ResponsesPart::InputImage { image_url: format!("data:{};base64,{}", image.mime, image.base64), detail: "auto" });
        }
        let body = ResponsesBody {
            model: &self.model,
            service_tier: ServiceTier::Ultrafast.as_str(),
            reasoning: Reasoning { effort: reasoning_effort(&self.model) },
            instructions: &request.instructions,
            input: [ResponsesInput { role: "user", content }],
            store: false,
            stream: true,
        };
        serde_json::to_vec(&body).map_err(|error| error.to_string())
    }

    /// Sends the request, retrying once like `maxRetries: 1` (connection failures,
    /// timeouts, 408, 409, 429 and 5xx, or as `x-should-retry` says).
    async fn send(&self, path: &str, body: Vec<u8>) -> Result<reqwest::Response, String> {
        let url = format!("{}/{path}", self.base_url);
        let mut retries_remaining = 1;
        loop {
            let attempt = self
                .client
                .post(&url)
                .bearer_auth(&self.api_key)
                .header(CONTENT_TYPE, "application/json")
                .header(ACCEPT, "application/json")
                .body(body.clone())
                .send();
            let failure = match tokio::time::timeout(self.timeout, attempt).await {
                Err(_) => TIMEOUT_MESSAGE.to_string(),
                Ok(Err(error)) if error.is_timeout() => TIMEOUT_MESSAGE.to_string(),
                Ok(Err(_)) => CONNECTION_MESSAGE.to_string(),
                Ok(Ok(response)) if response.status().is_success() => return Ok(response),
                Ok(Ok(response)) => {
                    if retries_remaining > 0 && should_retry(&response) {
                        retries_remaining -= 1;
                        let delay = retry_delay(response.headers()).unwrap_or_else(|| self.default_delay());
                        drop(response);
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    let status = response.status().as_u16();
                    let text = match response.bytes().await {
                        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                        Err(error) => error.to_string(),
                    };
                    return Err(status_error(status, &text));
                }
            };
            if retries_remaining == 0 {
                return Err(failure);
            }
            retries_remaining -= 1;
            tokio::time::sleep(self.default_delay()).await;
        }
    }

    /// `calculateDefaultRetryTimeoutMillis` for the first retry: 0.5 s less up to 25 %.
    fn default_delay(&self) -> Duration {
        let random = std::collections::hash_map::RandomState::new().build_hasher().finish();
        let jitter = 1.0 - (random as f64 / u64::MAX as f64) * 0.25;
        self.retry_base.mul_f64(jitter)
    }
}

fn should_retry(response: &reqwest::Response) -> bool {
    match response.headers().get("x-should-retry").and_then(|value| value.to_str().ok()) {
        Some("true") => return true,
        Some("false") => return false,
        _ => {}
    }
    let status = response.status().as_u16();
    matches!(status, 408 | 409 | 429) || status >= 500
}

/// `retry-after-ms`, then `retry-after` in seconds.
fn retry_delay(headers: &HeaderMap) -> Option<Duration> {
    let parse = |name: &str| headers.get(name)?.to_str().ok()?.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    let millis = parse("retry-after-ms").filter(|ms| *ms != 0.0).or_else(|| parse("retry-after").map(|s| s * 1000.0))?;
    Some(Duration::from_secs_f64(millis.max(0.0) / 1000.0))
}

/// The SDK's status error: the parsed body's `error`, or the raw text when the body is
/// not JSON, formatted by `APIError.makeMessage` (for example `401 Invalid key`).
fn status_error(status: u16, text: &str) -> String {
    let json: Option<Value> = serde_json::from_str(text).ok();
    let truthy = json.as_ref().is_some_and(js::truthy);
    let error = if truthy { json.as_ref().and_then(|value| value.get("error")) } else { None };
    make_message(Some(status), error, if truthy { None } else { Some(text) })
}

/// `APIError.makeMessage`.
fn make_message(status: Option<u16>, error: Option<&Value>, message: Option<&str>) -> String {
    let error = error.filter(|error| js::truthy(error));
    let msg = match error {
        Some(error) => match error.get("message").filter(|message| js::truthy(message)) {
            Some(Value::String(message)) => message.clone(),
            Some(message) => message.to_string(),
            None => error.to_string(),
        },
        None => message.unwrap_or_default().to_string(),
    };
    match (status, msg.is_empty()) {
        (Some(status), false) => format!("{status} {msg}"),
        (Some(status), true) => format!("{status} status code (no body)"),
        (None, false) => msg,
        (None, true) => "(no status code or body)".into(),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

/// The SDK's `LineDecoder` + `SSEDecoder`: bytes are buffered until a complete line
/// (`\n`, `\r\n` or `\r`), so events and UTF-8 sequences may span reads; an event is
/// dispatched on a blank line.
#[derive(Debug, Default)]
pub(crate) struct SseDecoder {
    line: Vec<u8>,
    after_cr: bool,
    event: Option<String>,
    data: Vec<String>,
}

impl SseDecoder {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        let mut events = Vec::new();
        for &byte in bytes {
            if std::mem::take(&mut self.after_cr) && byte == b'\n' {
                continue;
            }
            match byte {
                b'\n' => self.end_line(&mut events),
                b'\r' => {
                    self.end_line(&mut events);
                    self.after_cr = true;
                }
                _ => self.line.push(byte),
            }
        }
        events
    }

    fn end_line(&mut self, events: &mut Vec<SseEvent>) {
        let line = String::from_utf8_lossy(&std::mem::take(&mut self.line)).into_owned();
        if line.is_empty() {
            if self.event.as_deref().unwrap_or("").is_empty() && self.data.is_empty() {
                return;
            }
            events.push(SseEvent { event: self.event.take(), data: std::mem::take(&mut self.data).join("\n") });
            return;
        }
        if line.starts_with(':') {
            return;
        }
        let (field, value) = line.split_once(':').unwrap_or((&line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => self.event = Some(value.to_string()),
            "data" => self.data.push(value.to_string()),
            _ => {}
        }
    }
}

async fn read_stream(response: reqwest::Response, ultrafast: bool, on_text: &mut (impl FnMut(&str) + Send)) -> Result<String, String> {
    let mut stream = response.bytes_stream();
    let mut decoder = SseDecoder::default();
    let mut full = String::new();
    'read: while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| if error.is_timeout() { TIMEOUT_MESSAGE } else { CONNECTION_MESSAGE })?;
        for event in decoder.push(&chunk) {
            if event.data.starts_with("[DONE]") {
                break 'read;
            }
            if event.event.as_deref().is_some_and(|name| name.starts_with("thread.")) {
                continue;
            }
            let data: Value = serde_json::from_str(&event.data).map_err(|error| error.to_string())?;
            if let Some(error) = data.get("error").filter(|error| js::truthy(error)) {
                return Err(make_message(None, Some(error), None));
            }
            if !ultrafast {
                apply_chunk(&data, &mut full, on_text)?;
            } else if apply_response_event(&data, &mut full, on_text)? {
                return finished(&full);
            }
        }
    }
    if ultrafast { Err(ULTRAFAST_CUT_MESSAGE.into()) } else { finished(&full) }
}

/// The whole answer, trimmed.
fn finished(full: &str) -> Result<String, String> {
    let answer = js::trim(full);
    if answer.is_empty() {
        return Err(EMPTY_MESSAGE.into());
    }
    Ok(answer.to_string())
}

/// One Responses event (`answerUltrafast`); `true` once the response is complete.
fn apply_response_event(data: &Value, full: &mut String, on_text: &mut (impl FnMut(&str) + Send)) -> Result<bool, String> {
    let response = data.get("response");
    match data.get("type").and_then(Value::as_str) {
        Some("response.output_text.delta") => {
            full.push_str(data.get("delta").and_then(Value::as_str).unwrap_or_default());
            on_text(full);
            Ok(false)
        }
        Some("response.refusal.delta" | "response.refusal.done") => Err(REFUSAL_MESSAGE.into()),
        Some("response.incomplete") => {
            let reason = response.and_then(|r| r.get("incomplete_details")).and_then(|d| d.get("reason")).and_then(Value::as_str);
            Err(if reason == Some("content_filter") { CONTENT_FILTER_MESSAGE } else { ULTRAFAST_INCOMPLETE_MESSAGE }.into())
        }
        Some("response.failed") => {
            let message = response.and_then(|r| r.get("error")).and_then(|e| e.get("message")).and_then(Value::as_str);
            Err(message.unwrap_or(ULTRAFAST_FAILED_MESSAGE).into())
        }
        Some("error") => Err(data.get("message").and_then(Value::as_str).unwrap_or_default().into()),
        Some("response.completed") => Ok(true),
        _ => Ok(false),
    }
}

/// One `chat.completion.chunk`, checked in the original's order: refusal, content
/// (then `on_text`), finish reason.
fn apply_chunk(data: &Value, full: &mut String, on_text: &mut (impl FnMut(&str) + Send)) -> Result<(), String> {
    let Some(choice) = data.get("choices").and_then(|choices| choices.get(0)) else {
        return Ok(());
    };
    let delta = choice.get("delta");
    if delta.and_then(|delta| delta.get("refusal")).is_some_and(js::truthy) {
        return Err(REFUSAL_MESSAGE.into());
    }
    if let Some(Value::String(content)) = delta.and_then(|delta| delta.get("content"))
        && !content.is_empty()
    {
        full.push_str(content);
        on_text(full);
    }
    match choice.get("finish_reason").and_then(Value::as_str) {
        Some("content_filter") => Err(CONTENT_FILTER_MESSAGE.into()),
        Some("length") => Err(LENGTH_MESSAGE.into()),
        _ => Ok(()),
    }
}

impl AgentProvider for OpenAiProvider {
    fn answer<'a>(
        &'a self,
        request: &'a AgentRequest,
        on_text: &'a mut (dyn FnMut(&str) + Send),
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(OpenAiProvider::answer(self, request, on_text, cancel))
    }

    fn dispose(&self) -> BoxFuture<'_, ()> {
        OpenAiProvider::dispose(self);
        Box::pin(async {})
    }
}
