//! Provider configuration from the [`Env`] map (`src/providers/config.ts`,
//! `src/transcription/config.ts`) and `.env` loading (`src/env.ts`).
//!
//! The port adds endpoint overrides so the app can talk to the local mock
//! server: [`OPENAI_BASE_URL_KEY`] and [`GROQ_BASE_URL_KEY`].

use std::fmt;
use std::path::PathBuf;
use std::sync::LazyLock;

use regex::Regex;

use crate::text::js_trim;
use crate::types::Env;

pub const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
pub const DEFAULT_GROQ_BASE_URL: &str = "https://api.groq.com/openai/v1";
/// Overrides the OpenAI API base URL (agent and OpenAI transcription).
pub const OPENAI_BASE_URL_KEY: &str = "COMMIT_BIRD_OPENAI_BASE_URL";
/// Overrides the Groq OpenAI-compatible base URL (Groq transcription).
pub const GROQ_BASE_URL_KEY: &str = "COMMIT_BIRD_GROQ_BASE_URL";

/// Prefer the new name, including when explicitly set to an empty value.
/// Keep existing local overrides working without changing the process environment.
fn legacy_key(key: &str) -> Option<String> {
    key.strip_prefix("COMMIT_BIRD_").map(|suffix| format!("COPILOT_{suffix}"))
}

pub fn env_os(key: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(key).or_else(|| std::env::var_os(legacy_key(key)?))
}

pub fn env_value<'a>(env: &'a Env, key: &str) -> Option<&'a String> {
    env.get(key).or_else(|| env.get(&legacy_key(key)?))
}

fn trimmed<'a>(env: &'a Env, key: &str) -> Option<&'a str> {
    env_value(env, key)
        .map(|value| js_trim(value))
        .filter(|value| !value.is_empty())
}

fn base_url(env: &Env, key: &str, default: &str) -> String {
    trimmed(env, key)
        .map(|value| value.trim_end_matches('/'))
        .filter(|value| !value.is_empty())
        .unwrap_or(default)
        .to_string()
}

/// `COMMIT_BIRD_OPENAI_BASE_URL` without trailing slashes, or the OpenAI API.
pub fn openai_base_url(env: &Env) -> String {
    base_url(env, OPENAI_BASE_URL_KEY, DEFAULT_OPENAI_BASE_URL)
}

/// `COMMIT_BIRD_GROQ_BASE_URL` without trailing slashes, or the Groq API.
pub fn groq_base_url(env: &Env) -> String {
    base_url(env, GROQ_BASE_URL_KEY, DEFAULT_GROQ_BASE_URL)
}

/// `AgentConfig["provider"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgentProviderKind {
    OpenAi,
    Cursor,
    /// Only in the Rust app: the Codex CLI with its own sign-in, without a key.
    Codex,
}

/// `AGENT_MODEL` for "the model Codex uses by itself".
pub const CODEX_DEFAULT_MODEL: &str = "cli-default";

impl AgentProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Cursor => "cursor",
            Self::Codex => "codex",
        }
    }
}

/// `AgentConfig`. `base_url` is the OpenAI-compatible endpoint
/// ([`openai_base_url`]); the original Cursor provider used the Cursor SDK and had
/// no HTTP endpoint, so it is only meaningful for [`AgentProviderKind::OpenAi`].
#[derive(Clone, PartialEq, Eq)]
pub struct AgentConfig {
    pub provider: AgentProviderKind,
    pub api_key: String,
    /// Empty for the model Codex uses by itself.
    pub model: String,
    /// Paid processing tier of "GPT-6.2 Sol · Fast" and "· Ultrafast".
    pub service_tier: Option<ServiceTier>,
    pub base_url: String,
}

/// `serviceTier`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ServiceTier {
    /// `priority` on Chat Completions.
    Priority,
    /// `ultrafast` on Responses.
    Ultrafast,
}

impl ServiceTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Priority => "priority",
            Self::Ultrafast => "ultrafast",
        }
    }
}

impl fmt::Debug for AgentConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentConfig")
            .field("provider", &self.provider)
            .field(
                "api_key",
                &if self.api_key.is_empty() {
                    ""
                } else {
                    "<redacted>"
                },
            )
            .field("model", &self.model)
            .field("service_tier", &self.service_tier)
            .field("base_url", &self.base_url)
            .finish()
    }
}

/// `readAgentConfig`: `AGENT_PROVIDER` (trimmed, case-insensitive, default
/// `openai`), `AGENT_API_KEY`, and `AGENT_MODEL` with a per-provider default.
pub fn read_agent_config(env: &Env) -> Result<AgentConfig, String> {
    let provider =
        trimmed(env, "AGENT_PROVIDER").map_or_else(|| "openai".to_string(), str::to_lowercase);
    let model = trimmed(env, "AGENT_MODEL");
    let api_key = trimmed(env, "AGENT_API_KEY")
        .unwrap_or_default()
        .to_string();
    let (provider, default_model) = match provider.as_str() {
        "cursor" => (AgentProviderKind::Cursor, "composer-2.5"),
        "openai" => (AgentProviderKind::OpenAi, "gpt-4.1-mini"),
        "codex" => (AgentProviderKind::Codex, CODEX_DEFAULT_MODEL),
        _ => {
            return Err(format!(
                "Unknown AGENT_PROVIDER \"{provider}\". Choose openai or cursor."
            ));
        }
    };
    let model = model.unwrap_or(default_model);
    let service_tier = match (provider, model) {
        (AgentProviderKind::OpenAi, "gpt-6.2-sol-fast") => Some(ServiceTier::Priority),
        (AgentProviderKind::OpenAi, "gpt-6.2-sol-ultrafast") => Some(ServiceTier::Ultrafast),
        _ => None,
    };
    let model = match provider {
        // The names of the paid tiers are ours, Codex does not know them.
        AgentProviderKind::Codex if [CODEX_DEFAULT_MODEL, "gpt-6.2-sol-fast", "gpt-6.2-sol-ultrafast"].contains(&model) => "",
        _ if service_tier.is_some() => "gpt-6.2-sol",
        _ => model,
    };
    Ok(AgentConfig {
        provider,
        api_key,
        model: model.to_string(),
        service_tier,
        base_url: openai_base_url(env),
    })
}

/// `missingAgentKeys`.
pub fn missing_agent_keys(env: &Env) -> Result<Vec<String>, String> {
    let config = read_agent_config(env)?;
    Ok(if config.api_key.is_empty() && config.provider != AgentProviderKind::Codex {
        vec!["AGENT_API_KEY".into()]
    } else {
        Vec::new()
    })
}

/// `SttProvider`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SttProvider {
    OpenAi,
    Groq,
    Macos,
}

impl SttProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Groq => "groq",
            Self::Macos => "macos",
        }
    }
}

/// `TranscriptionConfig["mode"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TranscriptionMode {
    Live,
    Clip,
    Rotating,
}

impl TranscriptionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Clip => "clip",
            Self::Rotating => "rotating",
        }
    }
}

/// `TranscriptionConfig`. For [`SttProvider::Macos`] (mode `live`) `api_key`,
/// `model` and `url` are empty, as those fields did not exist in the original.
/// `url` is the full `.../audio/transcriptions` endpoint.
#[derive(Clone, PartialEq, Eq)]
pub struct TranscriptionConfig {
    pub provider: SttProvider,
    pub mode: TranscriptionMode,
    pub api_key: String,
    pub model: String,
    pub url: String,
}

impl fmt::Debug for TranscriptionConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TranscriptionConfig")
            .field("provider", &self.provider)
            .field("mode", &self.mode)
            .field(
                "api_key",
                &if self.api_key.is_empty() {
                    ""
                } else {
                    "<redacted>"
                },
            )
            .field("model", &self.model)
            .field("url", &self.url)
            .finish()
    }
}

/// `pickTranscriptionProvider`: `STT_PROVIDER` (trimmed, case-insensitive,
/// default `auto`); `speech` and `local` mean `macos`; `auto` picks OpenAI when
/// `STT_PROVIDER_API_KEY` is set and macOS otherwise, whatever the agent uses.
pub fn pick_transcription_provider(env: &Env) -> Result<SttProvider, String> {
    let explicit =
        trimmed(env, "STT_PROVIDER").map_or_else(|| "auto".to_string(), str::to_lowercase);
    match explicit.as_str() {
        "macos" | "speech" | "local" => Ok(SttProvider::Macos),
        "openai" => Ok(SttProvider::OpenAi),
        "groq" => Ok(SttProvider::Groq),
        "auto" if trimmed(env, "STT_PROVIDER_API_KEY").is_some() => Ok(SttProvider::OpenAi),
        "auto" => Ok(SttProvider::Macos),
        _ => Err(format!(
            "Unknown STT_PROVIDER \"{explicit}\". Choose auto, macos, openai, or groq."
        )),
    }
}

/// `readTranscriptionConfig`.
pub fn read_transcription_config(env: &Env) -> Result<TranscriptionConfig, String> {
    let provider = pick_transcription_provider(env)?;
    let api_key = trimmed(env, "STT_PROVIDER_API_KEY")
        .unwrap_or_default()
        .to_string();
    let (model, base) = match provider {
        SttProvider::Macos => {
            return Ok(TranscriptionConfig {
                provider,
                mode: TranscriptionMode::Live,
                api_key: String::new(),
                model: String::new(),
                url: String::new(),
            });
        }
        SttProvider::Groq => ("whisper-large-v3-turbo", groq_base_url(env)),
        SttProvider::OpenAi => ("gpt-4o-mini-transcribe", openai_base_url(env)),
    };
    Ok(TranscriptionConfig {
        provider,
        mode: TranscriptionMode::Rotating,
        api_key,
        model: model.into(),
        url: format!("{base}/audio/transcriptions"),
    })
}

/// `missingTranscriptionKeys`.
pub fn missing_transcription_keys(env: &Env) -> Result<Vec<String>, String> {
    let config = read_transcription_config(env)?;
    Ok(
        if config.provider == SttProvider::Macos || !config.api_key.is_empty() {
            Vec::new()
        } else {
            vec!["STT_PROVIDER_API_KEY".into()]
        },
    )
}

/// `missingKeys` (`src/env.ts:98`): agent keys, then transcription keys, without
/// duplicates.
pub fn missing_keys(env: &Env) -> Result<Vec<String>, String> {
    let mut keys = missing_agent_keys(env)?;
    for key in missing_transcription_keys(env)? {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    Ok(keys)
}

/// `.env` files the original looked for (`loadEnv`): the working directory, the
/// application folder (here the executable's folder) and its parent.
pub fn dotenv_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join(".env"));
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
    {
        candidates.push(dir.join(".env"));
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join(".env"));
        }
    }
    candidates
}

/// Load each existing file in order into `env` without overriding keys that are
/// already present, even with an empty value (`dotenv.config({ override: false })`),
/// so earlier files win. Unreadable files are skipped, as dotenv did.
pub fn load_dotenv(paths: &[PathBuf], env: &mut Env) {
    for path in paths {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        for (key, value) in parse_dotenv(&String::from_utf8_lossy(&bytes)) {
            env.entry(key).or_insert(value);
        }
    }
}

/// JS `\s` as a regex class.
const JS_SPACE: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

/// dotenv 17's `LINE` expression with JS character classes spelled out.
static LINE: LazyLock<Regex> = LazyLock::new(|| {
    let s = JS_SPACE;
    Regex::new(&format!(
        r#"(?m)^{s}*(?:export{s}+)?([A-Za-z0-9_.-]+)(?:{s}*={s}*?|:{s}+?)({s}*'(?:\\'|[^'])*'|{s}*"(?:\\"|[^"])*"|{s}*`(?:\\`|[^`])*`|[^#\r\n]+)?{s}*(?:#[^\n\r\x{{2028}}\x{{2029}}]*)?$"#
    ))
    .expect("valid dotenv expression")
});

/// dotenv 17's `parse`: `KEY=value` lines with optional `export`, comments,
/// single, double or backtick quotes (multi-line allowed), `\n` and `\r` escapes
/// inside double quotes. A repeated key keeps its last value.
pub fn parse_dotenv(source: &str) -> Vec<(String, String)> {
    let lines = source.replace("\r\n", "\n").replace('\r', "\n");
    let mut entries: Vec<(String, String)> = Vec::new();
    for captures in LINE.captures_iter(&lines) {
        let key = captures[1].to_string();
        let value = js_trim(captures.get(2).map_or("", |m| m.as_str()));
        let double_quoted = value.starts_with('"');
        let mut value = strip_quotes(value);
        if double_quoted {
            value = value.replace("\\n", "\n").replace("\\r", "\r");
        }
        match entries.iter_mut().find(|(name, _)| *name == key) {
            Some(entry) => entry.1 = value,
            None => entries.push((key, value)),
        }
    }
    entries
}

/// `value.replace(/^(['"`])([\s\S]*)\1$/mg, '$2')` without backreferences.
fn strip_quotes(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let line_end = |c: char| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    let mut out = String::with_capacity(value.len());
    let mut index = 0;
    while index < chars.len() {
        let line_start = index == 0 || line_end(chars[index - 1]);
        if line_start && matches!(chars[index], '\'' | '"' | '`') {
            let quote = chars[index];
            let close = (index + 1..chars.len()).rev().find(|&end| {
                chars[end] == quote && (end + 1 == chars.len() || line_end(chars[end + 1]))
            });
            if let Some(end) = close {
                out.extend(&chars[index + 1..end]);
                index = end + 1;
                continue;
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(source: &str) -> Vec<(String, String)> {
        parse_dotenv(source)
    }

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn current_endpoint_overrides_take_precedence_over_legacy_names() {
        let mut env = Env::from([
            ("COPILOT_OPENAI_BASE_URL".into(), "http://localhost:8787/v1/".into()),
            ("COPILOT_GROQ_BASE_URL".into(), "http://localhost:8787/openai/v1/".into()),
        ]);
        assert_eq!(openai_base_url(&env), "http://localhost:8787/v1");
        assert_eq!(groq_base_url(&env), "http://localhost:8787/openai/v1");
        env.insert(OPENAI_BASE_URL_KEY.into(), "http://localhost:9000/v1".into());
        env.insert(GROQ_BASE_URL_KEY.into(), String::new());
        assert_eq!(openai_base_url(&env), "http://localhost:9000/v1");
        assert_eq!(groq_base_url(&env), DEFAULT_GROQ_BASE_URL);
    }

    #[test]
    fn dotenv_parse_matches_dotenv_17() {
        let source = "# comment\r\nBASIC=basic\nexport EXPORTED = exported value \nEMPTY=\nQUOTED='single # not comment'\nDOUBLE=\"a\\nb\"\nBACK=`back`\nCOMMENT=value # trailing\nMULTI=\"line one\nline two\"\nCOLON: colon\nBASIC=override\nJSON={\"a\":1}\n  INDENTED=yes\nSPACED_QUOTE= 'kept'\n";
        assert_eq!(
            parsed(source),
            pairs(&[
                ("BASIC", "override"),
                ("EXPORTED", "exported value"),
                ("EMPTY", ""),
                ("QUOTED", "single # not comment"),
                ("DOUBLE", "a\nb"),
                ("BACK", "back"),
                ("COMMENT", "value"),
                ("MULTI", "line one\nline two"),
                ("COLON", "colon"),
                ("JSON", "{\"a\":1}"),
                ("INDENTED", "yes"),
                ("SPACED_QUOTE", "kept"),
            ])
        );
        assert_eq!(parsed("\u{feff}KEY=value"), pairs(&[("KEY", "value")]));
        assert_eq!(parsed("SINGLE='a\\nb'"), pairs(&[("SINGLE", "a\\nb")]));
        assert_eq!(parsed("not a line\n=missing\n"), pairs(&[]));
    }

    #[test]
    fn strip_quotes_keeps_unbalanced_quotes() {
        assert_eq!(strip_quotes("'open"), "'open");
        assert_eq!(strip_quotes("\"a\" b \""), "a\" b ");
        assert_eq!(strip_quotes("plain"), "plain");
    }
}
