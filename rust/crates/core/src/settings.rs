//! Settings (`src/settings-config.ts`, `src/settings.ts`).
//!
//! The configuration store is the [`Env`] map, as `process.env` was in the
//! original: `.env` values are loaded first and saved settings overlay them.
//! `settings.json` keeps the original keys and format; API keys live in a
//! [`SecretStore`] instead of being encrypted inside the file.

use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;

use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::paths::write_file_atomic;
use crate::text::{js_cmp, js_len, js_number, js_trim};
use crate::types::{Env, Platform, SecretStore};

/// Supported meeting and output languages, in display order (`meetingLanguages`).
pub const MEETING_LANGUAGES: &[(&str, &str)] = &[
    ("en-US", "English"),
    ("pt-BR", "Portuguese (Brazil)"),
    ("es-ES", "Spanish"),
    ("fr-FR", "French"),
    ("de-DE", "German"),
    ("it-IT", "Italian"),
    ("ja-JP", "Japanese"),
    ("ko-KR", "Korean"),
    ("zh-CN", "Mandarin Chinese"),
];

/// Every setting and its default, in the original order (`settingDefaults`).
pub const SETTING_DEFAULTS: &[(&str, &str)] = &[
    ("AGENT_PROVIDER", "openai"),
    ("AGENT_MODEL", "gpt-4.1-mini"),
    ("OVERLAY_OPACITY", "100"),
    ("MEETING_AUDIO_LANGUAGE", "en-US"),
    ("OUTPUT_LANGUAGE", "en-US"),
    ("AUDIO_SOURCE", "system"),
    ("AUTO_ANSWER", "off"),
    ("OVERLAY_DISPLAY", "primary"),
    ("AUTO_LAUNCH", "off"),
    ("STT_PROVIDER", "auto"),
    ("HOTKEY", "CommandOrControl+Shift+\\"),
    ("SCREENSHOT_HOTKEY", "Alt+Shift+Space"),
    ("FULL_SCREENSHOT_HOTKEY", "Alt+Ctrl+Space"),
    ("STEALTH_HOTKEY", "Alt+Shift+S"),
    ("OVERLAY_TOGGLE_HOTKEY", "CommandOrControl+\\"),
    ("OVERLAY_LEFT_HOTKEY", "CommandOrControl+Left"),
    ("OVERLAY_RIGHT_HOTKEY", "CommandOrControl+Right"),
    ("OVERLAY_UP_HOTKEY", "CommandOrControl+Up"),
    ("OVERLAY_DOWN_HOTKEY", "CommandOrControl+Down"),
    ("OVERLAY_SCROLL_UP_HOTKEY", "CommandOrControl+Shift+Up"),
    ("OVERLAY_SCROLL_DOWN_HOTKEY", "CommandOrControl+Shift+Down"),
    ("OVERLAY_OPACITY_DOWN_HOTKEY", "Alt+Shift+-"),
    ("OVERLAY_OPACITY_UP_HOTKEY", "Alt+Shift+="),
    ("OVERLAY_RESET_HOTKEY", "Alt+Shift+0"),
    ("SCREEN_ASSIST_HOTKEY", "CommandOrControl+Enter"),
    ("IMPROVE_SOLUTION_HOTKEY", "Alt+Shift+I"),
    ("CLEAR_CHAT_HOTKEY", "CommandOrControl+R"),
    ("SETTINGS_HOTKEY", "CommandOrControl+,"),
];

/// Settings kept in the [`SecretStore`], never in `settings.json` (`secretKeys`).
pub const SECRET_KEYS: &[&str] = &["AGENT_API_KEY", "STT_PROVIDER_API_KEY"];

/// Keyboard shortcut settings (`shortcutKeys`). Every one except `STEALTH_HOTKEY`
/// may be blank, which disables it.
pub const SHORTCUT_KEYS: &[&str] = &[
    "HOTKEY",
    "SCREENSHOT_HOTKEY",
    "FULL_SCREENSHOT_HOTKEY",
    "STEALTH_HOTKEY",
    "OVERLAY_TOGGLE_HOTKEY",
    "OVERLAY_LEFT_HOTKEY",
    "OVERLAY_RIGHT_HOTKEY",
    "OVERLAY_UP_HOTKEY",
    "OVERLAY_DOWN_HOTKEY",
    "OVERLAY_SCROLL_UP_HOTKEY",
    "OVERLAY_SCROLL_DOWN_HOTKEY",
    "OVERLAY_OPACITY_DOWN_HOTKEY",
    "OVERLAY_OPACITY_UP_HOTKEY",
    "OVERLAY_RESET_HOTKEY",
    "SCREEN_ASSIST_HOTKEY",
    "IMPROVE_SOLUTION_HOTKEY",
    "CLEAR_CHAT_HOTKEY",
    "SETTINGS_HOTKEY",
];

/// Shortcut defaults of the first shortcut scheme. A saved value equal to one of
/// these is replaced by the current default when the file predates
/// [`SHORTCUT_VERSION`] (`legacyShortcutDefaults`).
pub const LEGACY_SHORTCUT_DEFAULTS: &[(&str, &str)] = &[
    ("HOTKEY", "Alt+Space"),
    ("OVERLAY_TOGGLE_HOTKEY", "Alt+Shift+B"),
    ("OVERLAY_LEFT_HOTKEY", "Alt+Shift+Left"),
    ("OVERLAY_RIGHT_HOTKEY", "Alt+Shift+Right"),
    ("OVERLAY_UP_HOTKEY", "Alt+Shift+Up"),
    ("OVERLAY_DOWN_HOTKEY", "Alt+Shift+Down"),
    ("OVERLAY_SCROLL_UP_HOTKEY", "Alt+Control+Up"),
    ("OVERLAY_SCROLL_DOWN_HOTKEY", "Alt+Control+Down"),
    ("SCREEN_ASSIST_HOTKEY", "CommandOrControl+Shift+Enter"),
    ("CLEAR_CHAT_HOTKEY", "Alt+Shift+Backspace"),
];

/// `shortcutVersion` written to every saved `settings.json`.
pub const SHORTCUT_VERSION: &str = "2";

/// File name inside the settings directory.
pub const SETTINGS_FILE: &str = "settings.json";
const RUST_SETTINGS_FILE: &str = "settings.rust.json";

/// The default of one setting.
pub fn setting_default(key: &str) -> Option<&'static str> {
    SETTING_DEFAULTS
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, value)| *value)
}

fn is_shortcut(key: &str) -> bool {
    SHORTCUT_KEYS.contains(&key)
}

fn is_optional_shortcut(key: &str) -> bool {
    is_shortcut(key) && key != "STEALTH_HOTKEY"
}

/// The language answers are written in (`outputLanguage`): the display name of
/// `OUTPUT_LANGUAGE`, English when it is missing or unsupported.
pub fn output_language(env: &Env) -> &'static str {
    let locale = env.get("OUTPUT_LANGUAGE").map(String::as_str);
    MEETING_LANGUAGES
        .iter()
        .find(|(code, _)| Some(*code) == locale)
        .map_or(MEETING_LANGUAGES[0].1, |(_, name)| *name)
}

/// Canonical form of an Electron accelerator for duplicate detection
/// (`normalizeShortcut`): lower case, aliases folded (`CommandOrControl` is `cmd`
/// on macOS and `ctrl` elsewhere, `Option` is `alt`, `Control` is `ctrl`), sorted
/// modifiers, and `Return`, `Esc`, `Backslash`, `Comma` mapped to their keys.
pub fn normalize_shortcut(value: &str, platform: Platform) -> String {
    let lower = value.to_lowercase();
    let mut tokens: Vec<&str> = lower.split('+').map(js_trim).collect();
    let key = tokens.pop().unwrap_or("");
    let mut parts: Vec<&str> = tokens
        .into_iter()
        .map(|token| match token {
            "commandorcontrol" | "cmdorctrl" => {
                if platform == Platform::Darwin {
                    "cmd"
                } else {
                    "ctrl"
                }
            }
            "command" => "cmd",
            "option" => "alt",
            "control" => "ctrl",
            other => other,
        })
        .collect();
    parts.sort_by(|a, b| js_cmp(a, b));
    parts.push(match key {
        "return" => "enter",
        "esc" => "escape",
        "backslash" => "\\",
        "comma" => ",",
        other => other,
    });
    parts.join("+")
}

/// Validate settings submitted by the settings form (`validateSettings`). Every
/// setting in [`SETTING_DEFAULTS`] must be a string; values are trimmed. API keys
/// are optional and only included when non-blank, so a blank key field keeps the
/// stored key. Unknown fields are dropped. Shortcut conflicts are detected for
/// the current platform, as the original used `process.platform`.
pub fn validate_settings(input: &Value) -> Result<Env, String> {
    validate_settings_for(input, Platform::current())
}

/// [`validate_settings`] with shortcut conflicts detected as on `platform`
/// (`CommandOrControl` is `Cmd` on macOS and `Ctrl` elsewhere).
pub fn validate_settings_for(input: &Value, platform: Platform) -> Result<Env, String> {
    let source: Option<&Map<String, Value>> = match input {
        Value::Object(map) => Some(map),
        // Arrays are objects in JS; they have none of the setting names.
        Value::Array(_) => None,
        _ => return Err("Invalid settings.".into()),
    };
    let field = |key: &str| source.and_then(|map| map.get(key));
    let mut result = Env::new();
    for (key, _) in SETTING_DEFAULTS {
        let value = match field(key) {
            Some(Value::String(value))
                if is_optional_shortcut(key) || !js_trim(value).is_empty() =>
            {
                js_trim(value)
            }
            _ => return Err(format!("Enter a value for {key}.")),
        };
        if js_len(value) > 200 {
            return Err(format!("{key} is too long."));
        }
        result.insert((*key).to_string(), value.to_string());
    }
    let value = |key: &str| result[key].as_str();
    if !["openai", "cursor", "codex", "claude", "included"].contains(&value("AGENT_PROVIDER")) {
        return Err("Choose a supported agent provider.".into());
    }
    if !["auto", "macos", "openai", "groq", "included"].contains(&value("STT_PROVIDER")) {
        return Err("Choose a supported transcription provider.".into());
    }
    for key in ["MEETING_AUDIO_LANGUAGE", "OUTPUT_LANGUAGE"] {
        if !MEETING_LANGUAGES
            .iter()
            .any(|(code, _)| *code == value(key))
        {
            return Err("Choose a supported language.".into());
        }
    }
    if !["system", "microphone", "both"].contains(&value("AUDIO_SOURCE")) {
        return Err("Choose an audio source.".into());
    }
    let display = value("OVERLAY_DISPLAY");
    if !(display == "primary"
        || display == "cursor"
        || (!display.is_empty() && display.bytes().all(|b| b.is_ascii_digit())))
    {
        return Err("Choose a display.".into());
    }
    if !["on", "off"].contains(&value("AUTO_LAUNCH")) {
        return Err("Choose a login preference.".into());
    }
    if !["on", "off"].contains(&value("AUTO_ANSWER")) {
        return Err("Choose an auto-answer preference.".into());
    }
    let opacity = js_number(value("OVERLAY_OPACITY"));
    if !(opacity.is_finite() && opacity.fract() == 0.0 && (30.0..=100.0).contains(&opacity)) {
        return Err("Overlay opacity must be a whole percentage between 30 and 100.".into());
    }
    result.insert("OVERLAY_OPACITY".into(), (opacity as i64).to_string());
    let mut shortcuts: Vec<String> = SHORTCUT_KEYS
        .iter()
        .map(|key| result[*key].as_str())
        .filter(|value| !value.is_empty())
        .map(|value| normalize_shortcut(value, platform))
        .collect();
    let count = shortcuts.len();
    shortcuts.sort();
    shortcuts.dedup();
    if shortcuts.len() != count {
        return Err("Each action needs a different shortcut.".into());
    }
    for key in SECRET_KEYS {
        match field(key) {
            None => {}
            Some(Value::String(secret)) => {
                let secret = js_trim(secret);
                if !secret.is_empty() {
                    result.insert((*key).to_string(), secret.to_string());
                }
            }
            Some(_) => return Err("Invalid API key.".into()),
        }
    }
    Ok(result)
}

/// String map that keeps insertion order, so JSON output lists settings in the
/// original order (`serde_json::Map` sorts its keys).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrderedMap(Vec<(String, String)>);

impl OrderedMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    /// Replace the value in place, or append the entry.
    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let (key, value) = (key.into(), value.into());
        match self.0.iter_mut().find(|(name, _)| *name == key) {
            Some(entry) => entry.1 = value,
            None => self.0.push((key, value)),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn to_env(&self) -> Env {
        self.0.iter().cloned().collect()
    }
}

impl std::ops::Index<&str> for OrderedMap {
    type Output = str;

    fn index(&self, key: &str) -> &str {
        self.get(key)
            .unwrap_or_else(|| panic!("no entry for {key}"))
    }
}

impl<K: Into<String>, V: Into<String>> FromIterator<(K, V)> for OrderedMap {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(entries: I) -> Self {
        let mut map = Self::new();
        for (key, value) in entries {
            map.insert(key, value);
        }
        map
    }
}

impl Serialize for OrderedMap {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in &self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for OrderedMap {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct OrderedVisitor;
        impl<'de> Visitor<'de> for OrderedVisitor {
            type Value = OrderedMap;
            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a map of strings")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<OrderedMap, A::Error> {
                let mut map = OrderedMap::new();
                while let Some((key, value)) = access.next_entry::<String, String>()? {
                    map.insert(key, value);
                }
                Ok(map)
            }
        }
        deserializer.deserialize_map(OrderedVisitor)
    }
}

/// What the settings form may see (`publicSettings`): current values with
/// defaults filled in, the shortcut defaults, and whether each API key is set.
/// Never contains a key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicSettings {
    pub values: OrderedMap,
    pub shortcut_defaults: OrderedMap,
    pub has_agent_key: bool,
    pub has_transcription_key: bool,
}

/// `publicSettings` (`src/settings.ts:110`). A blank shortcut stays blank (it is
/// disabled); any other blank setting shows its default. Provider names are
/// lower-cased, the `speech` and `local` aliases show as `macos`, and the Cursor
/// and Codex providers show their own default model.
pub fn public_settings(env: &Env) -> PublicSettings {
    let current = |key: &str| env.get(key).map(|value| js_trim(value));
    let mut values: OrderedMap = SETTING_DEFAULTS
        .iter()
        .map(|(key, fallback)| {
            let value = if is_shortcut(key) {
                current(key).unwrap_or(fallback)
            } else {
                current(key)
                    .filter(|value| !value.is_empty())
                    .unwrap_or(fallback)
            };
            (*key, value)
        })
        .collect();
    let agent_provider = values["AGENT_PROVIDER"].to_lowercase();
    values.insert("AGENT_PROVIDER", agent_provider.as_str());
    let mut stt_provider = values["STT_PROVIDER"].to_lowercase();
    if stt_provider == "speech" || stt_provider == "local" {
        stt_provider = "macos".into();
    }
    values.insert("STT_PROVIDER", stt_provider);
    if current("AGENT_MODEL").is_none_or(str::is_empty) {
        match agent_provider.as_str() {
            "cursor" => values.insert("AGENT_MODEL", "composer-2.5"),
            "codex" | "claude" | "included" => values.insert("AGENT_MODEL", crate::config::CODEX_DEFAULT_MODEL),
            _ => {}
        }
    }
    let has = |key: &str| current(key).is_some_and(|value| !value.is_empty());
    PublicSettings {
        values,
        shortcut_defaults: SHORTCUT_KEYS
            .iter()
            .map(|key| (*key, setting_default(key).unwrap_or_default()))
            .collect(),
        has_agent_key: has("AGENT_API_KEY"),
        has_transcription_key: has("STT_PROVIDER_API_KEY"),
    }
}

/// `settings.json` in `dir` plus API keys in `secrets` (`src/settings.ts`).
#[derive(Clone)]
pub struct SettingsStore {
    pub dir: PathBuf,
    pub secrets: Arc<dyn SecretStore>,
}

impl SettingsStore {
    pub fn new(dir: impl Into<PathBuf>, secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            dir: dir.into(),
            secrets,
        }
    }

    pub fn file(&self) -> PathBuf {
        let rust = self.dir.join(RUST_SETTINGS_FILE);
        if rust.exists() {
            rust
        } else {
            self.dir.join(SETTINGS_FILE)
        }
    }

    /// A legacy profile can contain opaque Electron safeStorage values. Read
    /// its non-secret defaults once, then leave the original intact for rollback.
    fn save_path(&self) -> Result<PathBuf, String> {
        let rust = self.dir.join(RUST_SETTINGS_FILE);
        if rust.try_exists().map_err(|error| error.to_string())? {
            return Ok(rust);
        }
        let original = self.dir.join(SETTINGS_FILE);
        let bytes = match fs::read(&original) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(original),
            Err(error) => return Err(error.to_string()),
        };
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(settings))
                if !SECRET_KEYS.iter().any(|key| settings.contains_key(*key)) =>
            {
                Ok(original)
            }
            // Preserve malformed files as well. Saving can recover the Rust
            // preferences without destroying potentially recoverable data.
            _ => Ok(rust),
        }
    }

    /// `loadSettings`: overlay the saved settings and the stored API keys onto
    /// `env`. Files without `shortcutVersion: "2"` have legacy default shortcuts
    /// (saved, or inherited from `env`) replaced by the current defaults. Nothing
    /// in `env` changes when reading fails.
    pub fn load(&self, env: &mut Env) -> Result<(), String> {
        let stored = match fs::read(self.file()) {
            Ok(bytes) => match serde_json::from_str::<Value>(&String::from_utf8_lossy(&bytes))
                .map_err(|error| error.to_string())?
            {
                Value::Object(map) => map,
                _ => Map::new(),
            },
            Err(error) if error.kind() == ErrorKind::NotFound => Map::new(),
            Err(error) => return Err(error.to_string()),
        };
        let mut loaded = Env::new();
        for (key, _) in SETTING_DEFAULTS {
            if let Some(Value::String(value)) = stored.get(*key) {
                loaded.insert((*key).to_string(), value.clone());
            }
        }
        for key in SECRET_KEYS {
            if let Some(value) = self.secrets.get(key)? {
                loaded.insert((*key).to_string(), value);
            }
        }
        if stored.get("shortcutVersion").and_then(Value::as_str) != Some(SHORTCUT_VERSION) {
            for (key, legacy) in LEGACY_SHORTCUT_DEFAULTS {
                let current = loaded.get(*key).or_else(|| env.get(*key));
                if current
                    .is_some_and(|value| js_trim(value).to_lowercase() == legacy.to_lowercase())
                {
                    loaded.insert(
                        (*key).to_string(),
                        setting_default(key).unwrap_or_default().to_string(),
                    );
                }
            }
        }
        env.extend(loaded);
        Ok(())
    }

    /// `saveSettings`: store `input` (normally the output of
    /// [`validate_settings`]) and apply it to `env`. Each API key is the non-blank
    /// value in `input`, else the current one in `env`; it goes to the secret
    /// store, never to `settings.json`. Nothing is written to the file and `env`
    /// is unchanged when the secret store cannot store or remove a key.
    pub fn save(&self, input: &Env, env: &mut Env) -> Result<(), String> {
        let destination = self.save_path()?;
        let mut stored = OrderedMap::new();
        for (key, _) in SETTING_DEFAULTS {
            if let Some(value) = input.get(*key) {
                stored.insert(*key, value.as_str());
            }
        }
        for (key, value) in input {
            if !SECRET_KEYS.contains(&key.as_str()) && key != "shortcutVersion" {
                stored.insert(key.as_str(), value.as_str());
            }
        }
        stored.insert("shortcutVersion", SHORTCUT_VERSION);
        let unavailable = |error: String| {
            format!("Credential storage is unavailable. Settings were not saved. ({error})")
        };
        for key in SECRET_KEYS {
            let value = input
                .get(*key)
                .filter(|value| !value.is_empty())
                .cloned()
                .or_else(|| {
                    env.get(*key)
                        .map(|value| js_trim(value).to_string())
                        .filter(|value| !value.is_empty())
                });
            match value {
                Some(value) => self.secrets.set(key, &value).map_err(unavailable)?,
                // Without a key nothing needs the store, so an unreadable store does
                // not block saving (`src/settings.ts:52` only encrypts when a value
                // exists). A key it does report is still removed.
                None => {
                    if let Ok(Some(_)) = self.secrets.get(key) {
                        self.secrets.delete(key).map_err(unavailable)?;
                    }
                }
            }
        }
        let text = serde_json::to_string_pretty(&stored).map_err(|error| error.to_string())?;
        write_file_atomic(&destination, text.as_bytes())?;
        for (key, value) in input {
            env.insert(key.clone(), value.clone());
        }
        Ok(())
    }

    /// Same as the free function [`public_settings`].
    pub fn public_settings(&self, env: &Env) -> PublicSettings {
        public_settings(env)
    }
}

impl fmt::Debug for SettingsStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SettingsStore")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_rust_preferences_preserves_the_electron_profile_and_its_ciphertext() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = Arc::new(crate::MemorySecretStore::default());
        let store = SettingsStore::new(dir.path(), secrets.clone());
        let old = store.file();
        let original = br#"{"AGENT_API_KEY":"opaque","AGENT_MODEL":"old"}"#;
        fs::write(&old, original).unwrap();
        let mut env = Env::new();
        store.load(&mut env).unwrap();
        assert_eq!(env["AGENT_MODEL"], "old");
        assert!(!env.contains_key("AGENT_API_KEY"));
        let input = Env::from([
            ("AGENT_MODEL".into(), "new".into()),
            ("AGENT_API_KEY".into(), "secret".into()),
        ]);
        store.save(&input, &mut env).unwrap();
        assert_eq!(fs::read(&old).unwrap(), original);
        assert_eq!(store.file(), dir.path().join(RUST_SETTINGS_FILE));
        assert!(
            !fs::read_to_string(store.file())
                .unwrap()
                .contains("API_KEY")
        );
        let mut restored = Env::new();
        SettingsStore::new(dir.path(), secrets)
            .load(&mut restored)
            .unwrap();
        assert_eq!(restored["AGENT_MODEL"], "new");
        assert_eq!(restored["AGENT_API_KEY"], "secret");
    }

    #[test]
    fn normalize_shortcut_folds_aliases_per_platform() {
        assert_eq!(
            normalize_shortcut("CommandOrControl+Shift+\\", Platform::Win32),
            "ctrl+shift+\\"
        );
        assert_eq!(
            normalize_shortcut("CommandOrControl+Shift+\\", Platform::Darwin),
            "cmd+shift+\\"
        );
        assert_eq!(
            normalize_shortcut("CmdOrCtrl+Backslash", Platform::Linux),
            "ctrl+\\"
        );
        assert_eq!(
            normalize_shortcut("Shift+Option+Space", Platform::Win32),
            "alt+shift+space"
        );
        assert_eq!(
            normalize_shortcut(" Control + Command + Return", Platform::Darwin),
            "cmd+ctrl+enter"
        );
        assert_eq!(normalize_shortcut("Alt+Esc", Platform::Win32), "alt+escape");
        assert_eq!(
            normalize_shortcut("CommandOrControl+Comma", Platform::Win32),
            "ctrl+,"
        );
        assert_eq!(normalize_shortcut("", Platform::Win32), "");
    }

    #[test]
    fn output_language_falls_back_to_english() {
        let mut env = Env::new();
        assert_eq!(output_language(&env), "English");
        env.insert("OUTPUT_LANGUAGE".into(), "pt-BR".into());
        assert_eq!(output_language(&env), "Portuguese (Brazil)");
        env.insert("OUTPUT_LANGUAGE".into(), "xx".into());
        assert_eq!(output_language(&env), "English");
    }

    #[test]
    fn ordered_map_round_trips_in_order() {
        let map: OrderedMap = [("b", "1"), ("a", "2")].into_iter().collect();
        let json = serde_json::to_string(&map).unwrap();
        assert_eq!(json, r#"{"b":"1","a":"2"}"#);
        assert_eq!(serde_json::from_str::<OrderedMap>(&json).unwrap(), map);
        assert_eq!(&map["a"], "2");
    }
}
