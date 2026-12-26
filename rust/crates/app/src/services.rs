//! Long-lived services behind the controller: configuration, stores, the AI provider,
//! the capture and transcription session, hotkeys, tray and single-instance signal.
use std::path::PathBuf;
use std::sync::Arc;

use commit_bird_ai::live::{LiveSession, Transcribe};
use commit_bird_ai::service::{AgentProvider, AgentTarget, create_agent_provider};
use commit_bird_ai::stt::{CloudTranscriber, SttTarget};
use commit_bird_core::config;
use commit_bird_core::context::ContextLibrary;
use commit_bird_core::history::MeetingHistory;
use commit_bird_core::modes::MeetingModes;
use commit_bird_core::settings::SettingsStore;
use commit_bird_core::{Env, SecretStore};
use commit_bird_platform::audio::CaptureHandle;
use commit_bird_platform::hotkeys::Hotkeys;
use tokio_util::sync::CancellationToken;

pub struct Services {
    pub account: crate::account::Work,
    pub runtime: tokio::runtime::Runtime,
    pub env: Env,
    pub data_dir: PathBuf,
    pub settings: SettingsStore,
    pub history: MeetingHistory,
    pub modes: MeetingModes,
    pub context: ContextLibrary,
    pub hotkeys: Option<Hotkeys>,
    /// Shortcut names whose system-wide registration is deferred until the overlay shows.
    pub contextual: Vec<String>,
    pub contextual_registered: bool,
    pub provider: Option<Arc<dyn AgentProvider>>,
    pub capture: Option<CaptureHandle>,
    pub live: Option<Arc<LiveSession>>,
    pub chat_cancel: Option<CancellationToken>,
    pub startup_error: String,
    pub paused_transcript: String,
    /// Transcript position where the current chat context starts (`contextStartsAt`).
    pub context_starts_at: usize,
    pub session_started_ms: Option<i64>,
    pub stealth_registered: bool,
}

/// A new agent provider for the configuration in `env` (`createAgentProvider`). The only place
/// that chooses one: the assistant and the workbench each build their own here.
pub fn build_provider(env: &Env) -> Result<Arc<dyn AgentProvider>, String> {
    let cfg = config::read_agent_config(env)?;
    let cli = match cfg.provider {
        config::AgentProviderKind::Codex => Some(commit_bird_term::Cli::Codex),
        config::AgentProviderKind::Claude => Some(commit_bird_term::Cli::ClaudeCode),
        _ => None,
    };
    if let Some(kind) = cli {
        return Ok(Arc::new(crate::codex::CliProvider::new(kind, &cfg.model)));
    }
    if cfg.api_key.is_empty() {
        return Err("AGENT_API_KEY is not set. See .env.example.".into());
    }
    let target = AgentTarget { provider: cfg.provider.as_str().into(), api_key: cfg.api_key, model: cfg.model, service_tier: cfg.service_tier, base_url: cfg.base_url };
    create_agent_provider(&target)
}

impl Services {
    pub fn new(secrets: Arc<dyn SecretStore>, data_dir: PathBuf, isolated: bool) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(4).build().expect("tokio runtime");
        let mut env: Env = std::env::vars().collect();
        config::load_dotenv(&config::dotenv_candidates(), &mut env);
        // An isolated profile must never inherit local provider credentials, even
        // when a developer started the app from a directory containing .env.
        if isolated {
            for name in commit_bird_core::settings::SECRET_KEYS {
                env.remove(*name);
            }
        }
        let mut startup_error = String::new();
        let mut modes = MeetingModes::new(data_dir.join("meeting-modes.json"));
        if modes.load().is_err() {
            startup_error = "Saved meeting modes could not be loaded.".into();
        }
        let settings = SettingsStore::new(data_dir.clone(), secrets);
        if settings.load(&mut env).is_err() {
            startup_error = "Saved settings could not be loaded. Review and save your settings again.".into();
        }
        Self {
            account: Default::default(),
            runtime,
            env,
            history: MeetingHistory::new(data_dir.join("meetings")),
            context: ContextLibrary::new(data_dir.clone()),
            data_dir,
            settings,
            modes,
            hotkeys: None,
            contextual: Vec::new(),
            contextual_registered: false,
            provider: None,
            capture: None,
            live: None,
            chat_cancel: None,
            startup_error,
            paused_transcript: String::new(),
            context_starts_at: 0,
            session_started_ms: None,
            stealth_registered: false,
        }
    }

    pub fn shortcut(&self, key: &str) -> String {
        match self.env.get(key) {
            Some(v) => v.trim().to_string(),
            None => commit_bird_core::settings::setting_default(key).unwrap_or("").to_string(),
        }
    }

    /// The agent provider for the current configuration (`createAgentProvider`).
    pub fn provider(&mut self) -> Result<Arc<dyn AgentProvider>, String> {
        if let Some(p) = &self.provider {
            return Ok(p.clone());
        }
        let provider = build_provider(&self.env)?;
        self.provider = Some(provider.clone());
        Ok(provider)
    }

    pub fn reset_provider(&mut self) {
        if let Some(p) = self.provider.take() {
            // What it still has to clean up is not waited for here: this is the UI thread.
            self.runtime.spawn(async move { p.dispose().await });
        }
    }

    /// The transcriber for the current configuration (`createTranscriptionProvider`).
    pub fn transcriber(&self) -> Result<Arc<dyn Transcribe>, String> {
        let cfg = config::read_transcription_config(&self.env)?;
        let language = self.env.get("MEETING_AUDIO_LANGUAGE").map(String::as_str).unwrap_or("en-US");
        match cfg.provider {
            config::SttProvider::Included => {
                let client = self.account.client.as_ref().filter(|c| c.signed_in).ok_or("Sign in to Commit Bird in Settings → Transcription.")?;
                Ok(Arc::new(crate::account::Speech { account: client.clone(), language: language.to_string() }))
            }
            #[cfg(target_os = "macos")]
            config::SttProvider::Macos => Ok(Arc::new(commit_bird_ai::stt::MacosTranscriber::new(language)?)),
            #[cfg(not(target_os = "macos"))]
            config::SttProvider::Macos => Err("On-device transcription is not available on Windows yet. Choose OpenAI or Groq transcription in Settings.".into()),
            _ => {
                if cfg.api_key.is_empty() {
                    return Err("STT_PROVIDER_API_KEY is not set. See .env.example.".into());
                }
                Ok(Arc::new(CloudTranscriber::new(SttTarget { provider: cfg.provider.as_str().into(), api_key: cfg.api_key, model: cfg.model, url: cfg.url }, language)))
            }
        }
    }

    /// `appState().configurationError`.
    pub fn configuration_error(&self) -> String {
        if !self.startup_error.is_empty() {
            return self.startup_error.clone();
        }
        if self.env.get("STT_PROVIDER").is_some_and(|v| v=="included") {
            return if self.account.client.as_ref().is_some_and(|c| c.signed_in) { String::new() } else { "Sign in to Commit Bird in Settings → Transcription.".into() };
        }
        match config::missing_keys(&self.env) {
            Err(e) => e,
            Ok(missing) if !missing.is_empty() => "Add your API keys in Settings to get started.".into(),
            Ok(_) => match config::read_transcription_config(&self.env) {
                #[cfg(not(target_os = "macos"))]
                Ok(c) if c.provider == config::SttProvider::Macos => "Add a transcription key in Settings. On-device transcription is not available on Windows yet.".into(),
                Err(e) => e,
                _ => String::new(),
            },
        }
    }

    pub fn output_language(&self) -> String {
        commit_bird_core::settings::output_language(&self.env).to_string()
    }
}
