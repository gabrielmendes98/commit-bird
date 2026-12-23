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

/// Where to send audio; mirrors the cloud variant of core's `TranscriptionConfig` until
/// it lands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SttTarget {
    /// `openai` or `groq`.
    pub provider: String,
    pub api_key: String,
    pub model: String,
    /// The full transcription endpoint.
    pub url: String,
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

/// `CloudTranscriptionProvider`.
pub struct CloudTranscriber {
    target: SttTarget,
    language: String,
    client: reqwest::Client,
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
            client: reqwest::Client::new(),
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

    /// Uploads one WAV file and returns the trimmed text. `prompt` (the end of the
    /// previous transcript) is sent as the `prompt` field when non-empty. Without
    /// `allow_empty`, empty text is an error.
    pub async fn transcribe(
        &self,
        wav: Vec<u8>,
        file_name: &str,
        prompt: Option<&str>,
        allow_empty: bool,
        cancel: CancellationToken,
    ) -> Result<String, String> {
        if self.disposed.is_cancelled() || cancel.is_cancelled() {
            return Err(CANCELLED_MESSAGE.into());
        }
        if wav.len() <= 44 {
            return Err(EMPTY_AUDIO_MESSAGE.into());
        }
        let file = Part::bytes(wav)
            .file_name(file_name.to_string())
            .mime_str("audio/wav")
            .map_err(|error| format!("Transcription failed: {error}"))?;
        let mut form = Form::new()
            .part("file", file)
            .text("model", self.target.model.clone())
            .text("language", self.language.clone())
            .text("response_format", "json");
        if let Some(prompt) = prompt.filter(|prompt| !prompt.is_empty()) {
            form = form.text("prompt", prompt.to_string());
        }
        let request = async {
            let failed = |error: reqwest::Error| format!("Transcription failed: {error}");
            let response = self
                .client
                .post(&self.target.url)
                .bearer_auth(&self.target.api_key)
                .multipart(form)
                .send()
                .await
                .map_err(failed)?;
            let status = response.status();
            let body = response.bytes().await.map_err(failed)?;
            if !status.is_success() {
                let text = String::from_utf8_lossy(&body);
                return Err(format!("STT failed ({}): {}", status.as_u16(), js::head_string(&text, 400)));
            }
            let body = body.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&body);
            let json: Value =
                serde_json::from_slice(body).map_err(|error| format!("Transcription failed: {error}"))?;
            let text = json.get("text").and_then(Value::as_str).map(js::trim).unwrap_or_default();
            if text.is_empty() && !allow_empty {
                return Err(EMPTY_TEXT_MESSAGE.into());
            }
            Ok(text.to_string())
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
