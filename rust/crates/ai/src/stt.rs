//! Cloud transcription (`src/transcription/cloud.ts`): OpenAI and Groq share the same
//! multipart protocol.

use std::time::Duration;

use futures_util::future::BoxFuture;
use reqwest::multipart::{Form, Part};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::js;
use crate::live::Transcribe;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::MacosTranscriber;

pub const CANCELLED_MESSAGE: &str = "Transcription was cancelled.";
pub const ABORTED_MESSAGE: &str = "Transcription was cancelled or timed out.";
pub const EMPTY_AUDIO_MESSAGE: &str = "Captured audio is empty.";
pub const EMPTY_TEXT_MESSAGE: &str = "Transcription came back empty.";
pub const MISSING_KEY_MESSAGE: &str = "STT_PROVIDER_API_KEY is not set. See .env.example.";

/// Where to send audio for a user-configured cloud provider.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SttTarget {
    /// `openai` or `groq`.
    pub provider: String,
    pub api_key: String,
    pub model: String,
    /// The full transcription endpoint.
    pub url: String,
}

impl std::fmt::Debug for SttTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SttTarget").field("configured", &!self.api_key.is_empty()).finish_non_exhaustive()
    }
}

impl SttTarget {
    /// `readTranscriptionConfig` for OpenAI (`src/transcription/config.ts:33`).
    pub fn openai(api_key: impl Into<String>) -> Self {
        Self {
            provider: "openai".into(),
            api_key: api_key.into(),
            model: "gpt-4o-mini-transcribe".into(),
            url: "https://api.openai.com/v1/audio/transcriptions".into(),
        }
    }

    /// `readTranscriptionConfig` for Groq (`src/transcription/config.ts:25`).
    pub fn groq(api_key: impl Into<String>) -> Self {
        Self {
            provider: "groq".into(),
            api_key: api_key.into(),
            model: "whisper-large-v3-turbo".into(),
            url: "https://api.groq.com/openai/v1/audio/transcriptions".into(),
        }
    }
}

// The helper sends one JSON line per request. Its OS errors can contain local
// file paths. Only its three known user instructions may leave this boundary.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn local_reply(line: &str) -> Result<String, String> {
    const DENIED: &str = "Speech Recognition was denied. In System Settings, allow Commit Bird Speech.";
    const UNAVAILABLE: &str =
        "SpeechAnalyzer transcription for this language is unavailable on this Mac. macOS 26+ is required.";
    const ASSETS: &str = "Could not download the on-device speech model. Check the network and try again.";
    const FAILED: &str = "On-device transcription failed. Check Speech Recognition access and the selected language.";
    let json: Value = serde_json::from_str(line).map_err(|_| "Bad SpeechAnalyzer output.")?;
    match json.get("ok").and_then(Value::as_bool) {
        Some(true) => Ok(json.get("text").and_then(Value::as_str).unwrap_or_default().trim().to_string()),
        Some(false) => {
            let message = match json.get("error").and_then(Value::as_str).map(str::trim) {
                Some(DENIED) => DENIED,
                Some(UNAVAILABLE) => UNAVAILABLE,
                Some(ASSETS) => ASSETS,
                _ => FAILED,
            };
            Err(message.into())
        }
        None => Err("Bad SpeechAnalyzer output.".into()),
    }
}

// Match the service's limit for a single provider JSON reply.
const REPLY_LIMIT: usize = 128 * 1024;
const UNREACHABLE: &str = "Could not reach the transcription provider. Check your connection and retry.";
const INVALID_REPLY: &str = "The transcription provider returned an invalid response. Try again.";
const TOO_LARGE: &str = "The transcription provider returned too much data. Try a shorter clip.";

// Providers can echo prompts, transcript fragments and credentials. Only local
// copy and the HTTP status may reach live events, the overlay or a diagnostic.
fn rejected(status: u16) -> String {
    let advice = match status {
        300..=399 => "The upload was redirected. Check the provider address.",
        401 | 403 => "Check your transcription key and provider access in Settings.",
        413 => "The recording is too large. Try a shorter clip.",
        429 => "Wait a moment before retrying or check your provider quota.",
        408 | 500..=599 => "The provider is temporarily unavailable. Try again shortly.",
        _ => "Check the selected transcription model and audio settings.",
    };
    format!("Transcription failed ({status}). {advice}")
}

pub const QUOTA: &str = "Transcription failed (429). API quota exhausted. Check your API credits and spending limit.";
const RATE: &str = "Transcription failed (429). Too many requests. Wait a moment before resuming.";
const MODEL: &str = "Transcription failed (404). This project cannot access the transcription model.";
const SCOPE: &str = "Transcription failed (403). Check that this key can create audio transcriptions.";

/// Only copy generated here may be retained after a request. Neither a provider
/// message nor an arbitrary transport error is safe to keep in the event list.
pub fn cloud_diagnostic(message: &str) -> Option<String> {
    if let Some(known) = [QUOTA, RATE, MODEL, SCOPE, UNREACHABLE, INVALID_REPLY, TOO_LARGE, ABORTED_MESSAGE]
        .into_iter().find(|known| *known == message) {
        return Some(known.to_owned());
    }
    let code = message.strip_prefix("Transcription failed (")?.split_once(')')?.0.parse::<u16>().ok()?;
    let local = rejected(code);
    ((300..=599).contains(&code) && local == message).then_some(local)
}

// Read only a bounded error envelope and compare exact machine codes. Never
// display provider-supplied text, including when the envelope is malformed.
fn rejection_detail(status: u16, body: &Value) -> String {
    let code = |name: &str| ["code", "type"].iter().any(|field| body["error"][*field].as_str() == Some(name));
    match status {
        429 if code("insufficient_quota") || code("billing_hard_limit_reached") || code("credit_balance_exhausted") => QUOTA.into(),
        429 if code("rate_limit_exceeded") => RATE.into(),
        404 if code("model_not_found") => MODEL.into(),
        403 if code("insufficient_permissions") => SCOPE.into(),
        _ => rejected(status),
    }
}

async fn reply(response: reqwest::Response) -> Result<Value, String> {
    let status = response.status();
    if !status.is_success() {
        let code = status.as_u16();
        if matches!(code, 403 | 404 | 429)
            && let Ok(Ok(body)) = tokio::time::timeout(Duration::from_secs(2), read_json(response)).await
        {
            return Err(rejection_detail(code, &body));
        }
        return Err(rejected(code));
    }
    read_json(response).await
}

async fn read_json(mut response: reqwest::Response) -> Result<Value, String> {
    if response.content_length().is_some_and(|size| size > REPLY_LIMIT as u64) {
        return Err(TOO_LARGE.into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| UNREACHABLE)? {
        if chunk.len() > REPLY_LIMIT - body.len() {
            return Err(TOO_LARGE.into());
        }
        body.extend_from_slice(&chunk);
    }
    let body = body.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&body);
    serde_json::from_slice(body).map_err(|_| INVALID_REPLY.into())
}

/// `CloudTranscriptionProvider`.
pub struct CloudTranscriber {
    target: SttTarget,
    language: String,
    client: Option<reqwest::Client>,
    disposed: CancellationToken,
    timeout: Duration,
}

impl CloudTranscriber {
    /// `language` is `MEETING_AUDIO_LANGUAGE` (for example `en-US`); the request sends
    /// the part before the first `-`, and an empty value means `en-US`.
    pub fn new(config: SttTarget, language: &str) -> Self {
        let locale = if language.is_empty() { "en-US" } else { language };
        Self {
            target: config,
            language: locale.split('-').next().unwrap_or_default().to_string(),
            // Never replay a private recording or prompt at a redirected URL.
            client: reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().ok(),
            disposed: CancellationToken::new(),
            timeout: Duration::from_secs(60),
        }
    }

    /// `createTranscriptionProvider`: rejects a missing key.
    pub fn create(config: SttTarget, language: &str) -> Result<Self, String> {
        if config.api_key.is_empty() {
            return Err(MISSING_KEY_MESSAGE.into());
        }
        Ok(Self::new(config, language))
    }

    /// Overrides the 60 s limit for the whole request.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The `language` form value.
    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn target(&self) -> &SttTarget {
        &self.target
    }

    /// A metadata request and an explicitly requested synthetic upload have
    /// independent permissions. Return only locally written, bounded feedback.
    pub async fn check(&self, sample: bool, cancel: CancellationToken) -> Result<(), &'static str> {
        if self.target.api_key.is_empty() { return Err("Save a transcription key first."); }
        let result = if sample {
            let wav = crate::audio::wav_bytes(&[0; 16_000], 16_000, 1);
            self.upload(wav, "check.wav", None, cancel).await.and_then(|json| {
                json["text"].is_string().then_some(()).ok_or_else(|| INVALID_REPLY.to_owned())
            })
        } else {
            let base = self.target.url.strip_suffix("/audio/transcriptions")
                .ok_or("Check the provider address.")?;
            let request = async {
                let response = self.client.as_ref().ok_or(UNREACHABLE)?
                    .get(format!("{base}/models/{}", self.target.model))
                    .bearer_auth(&self.target.api_key)
                    .send().await.map_err(|_| UNREACHABLE)?;
                let json = reply(response).await?;
                (json["id"].as_str() == Some(&self.target.model)).then_some(())
                    .ok_or_else(|| INVALID_REPLY.to_owned())
            };
            tokio::select! {
                biased;
                _ = cancel.cancelled() => Err(CANCELLED_MESSAGE.into()),
                _ = self.disposed.cancelled() => Err(CANCELLED_MESSAGE.into()),
                result = tokio::time::timeout(self.timeout, request) =>
                    result.unwrap_or_else(|_| Err(ABORTED_MESSAGE.into())),
            }
        };
        result.map_err(|e| match e.as_str() {
            QUOTA => "API quota exhausted. Check your provider credits and spending limit.",
            RATE => "Rate limit reached. Try again later.",
            CANCELLED_MESSAGE | ABORTED_MESSAGE => "Check cancelled or timed out.",
            UNREACHABLE => "Connection failed. Check the network and provider address.",
            INVALID_REPLY | TOO_LARGE => "Unexpected response from the provider.",
            _ if e.starts_with("Transcription failed (401)") => "Key rejected. Check your saved transcription key.",
            _ if e.starts_with("Transcription failed (403)") && !sample =>
                "Model lookup denied. This key may still allow transcription.",
            _ if e.starts_with("Transcription failed (403)") => "This key cannot create transcriptions.",
            _ if e.starts_with("Transcription failed (404)") => "Transcription model unavailable for this project.",
            _ if e.starts_with("Transcription failed (429)") => "Request limited. Check the provider’s rate and quota limits.",
            _ if e.starts_with("Transcription failed (3") => "Redirect refused. Check the provider address.",
            _ if e.starts_with("Transcription failed (5") => "Provider temporarily unavailable. Try again later.",
            _ => "Check failed. Review the provider and model settings.",
        })
    }

    /// Uploads one WAV file and returns the trimmed text. Only an explicit,
    /// non-empty prompt is sent. Live sessions leave it unset to avoid echoes.
    /// Without `allow_empty`, empty text is an error.
    pub async fn transcribe(
        &self,
        wav: Vec<u8>,
        file_name: &str,
        prompt: Option<&str>,
        allow_empty: bool,
        cancel: CancellationToken,
    ) -> Result<String, String> {
        let json = self.upload(wav, file_name, prompt, cancel).await?;
        let text = json.get("text").and_then(Value::as_str).map(js::trim).unwrap_or_default();
        if text.is_empty() && !allow_empty {
            return Err(EMPTY_TEXT_MESSAGE.into());
        }
        Ok(text.to_string())
    }

    async fn upload(
        &self,
        wav: Vec<u8>,
        file_name: &str,
        prompt: Option<&str>,
        cancel: CancellationToken,
    ) -> Result<Value, String> {
        if self.disposed.is_cancelled() || cancel.is_cancelled() {
            return Err(CANCELLED_MESSAGE.into());
        }
        if wav.len() <= 44 {
            return Err(EMPTY_AUDIO_MESSAGE.into());
        }
        let file = Part::bytes(wav)
            .file_name(file_name.to_string())
            .mime_str("audio/wav")
            .map_err(|_| "Could not prepare the audio upload.")?;
        let mut form = Form::new()
            .part("file", file)
            .text("model", self.target.model.clone())
            .text("language", self.language.clone())
            .text("response_format", "json");
        if let Some(prompt) = prompt.filter(|prompt| !prompt.is_empty()) {
            form = form.text("prompt", prompt.to_string());
        }
        let request = async {
            let response = self
                .client
                .as_ref()
                .ok_or(UNREACHABLE)?
                .post(&self.target.url)
                .bearer_auth(&self.target.api_key)
                .multipart(form)
                .send()
                .await
                .map_err(|_| UNREACHABLE)?;
            reply(response).await
        };
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(ABORTED_MESSAGE.into()),
            _ = self.disposed.cancelled() => Err(ABORTED_MESSAGE.into()),
            result = tokio::time::timeout(self.timeout, request) => result.unwrap_or_else(|_| Err(ABORTED_MESSAGE.into())),
        }
    }

    /// Aborts in-flight uploads and rejects later ones.
    pub fn dispose(&self) {
        self.disposed.cancel();
    }
}

/// The live path transcribes with `allow_empty` (`createLiveSession` in `cloud.ts`).
impl Transcribe for CloudTranscriber {
    fn transcribe<'a>(
        &'a self,
        wav: Vec<u8>,
        file_name: &'a str,
        prompt: Option<&'a str>,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(CloudTranscriber::transcribe(self, wav, file_name, prompt, true, cancel))
    }
}
