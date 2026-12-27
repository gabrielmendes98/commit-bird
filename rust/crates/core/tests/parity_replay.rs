//! Replays the behaviour recorded from the original TypeScript app
//! (`rust/parity/fixtures/*.json`, see `rust/parity/README.md`) against commit-bird-core.
//!
//! Every case lands in exactly one bucket, and each test prints its counts
//! (`cargo test -p commit-bird-core --test parity_replay -- --nocapture`):
//! - exact: the port returns the recorded output, or fails with the recorded message;
//! - mapped: exact after a fixture-wide normalization listed in [`ALLOWED`] (case `*`);
//! - allowed: a documented difference; the entry pins the port's own result;
//! - partial: some steps of a sequence cannot be expressed in the typed API (skipped,
//!   after checking that the original left the state unchanged); the rest is exact;
//! - not replayable: the input cannot be expressed in the typed Rust API;
//! - elsewhere: replayed by `crates/ai/tests/parity_replay.rs` (the adapters live there).
//!
//! An allow-list entry that is never needed, or whose case matches exactly, fails the test.
//! Error classes (`errorName`) are not modelled: errors cross crates as messages.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use chrono::{Local, Offset, TimeZone};
use commit_bird_core::config::{
    TranscriptionMode, missing_agent_keys, missing_keys, missing_transcription_keys,
    pick_transcription_provider, read_agent_config, read_transcription_config,
};
use commit_bird_core::history::{MeetingHistory, meeting_title, now_ms};
use commit_bird_core::layout::constrain_overlay;
use commit_bird_core::modes::{MeetingModes, ModeReferences};
use commit_bird_core::settings::{
    LEGACY_SHORTCUT_DEFAULTS, MEETING_LANGUAGES, OrderedMap, SECRET_KEYS, SETTING_DEFAULTS,
    SHORTCUT_KEYS, SettingsStore, normalize_shortcut, output_language, public_settings,
    validate_settings_for,
};
use commit_bird_core::text::bounded_text;
use commit_bird_core::types::{Env, MemorySecretStore, Platform, Rect, SecretStore};
use serde_json::{Map, Value, json};

/// What the port does instead, for one allow-listed case.
#[derive(Clone, Copy, Debug)]
enum Port {
    /// Fails with exactly this message.
    Error(&'static str),
    /// Fails with a message containing this text (wording from the OS).
    ErrorContains(&'static str),
    /// Returns this JSON.
    Output(&'static str),
    /// The input (or some steps of it) cannot be expressed in the Rust API.
    NotReplayable,
    /// Fixture-wide normalization applied before an exact comparison (case `*`).
    Mapped,
}

struct Allowed {
    fixture: &'static str,
    case: &'static str,
    port: Port,
    reason: &'static str,
}

const ALLOWED: &[Allowed] = &[
    Allowed {
        fixture: "agent_config",
        case: "readAgentConfig: unknown provider",
        port: Port::Error("Unknown AGENT_PROVIDER \"anthropic\". Choose openai, cursor, codex, claude or included."),
        reason: "The desktop also lists both supported CLI assistants in the error.",
    },
    Allowed {
        fixture: "agent_config",
        case: "missingAgentKeys: unknown provider",
        port: Port::Error("Unknown AGENT_PROVIDER \"anthropic\". Choose openai, cursor, codex, claude or included."),
        reason: "The desktop also lists both supported CLI assistants in the error.",
    },
    Allowed {
        fixture: "agent_config",
        case: "missingKeys (env.ts, process.env): invalid agent provider throws",
        port: Port::Error("Unknown AGENT_PROVIDER \"bad\". Choose openai, cursor, codex, claude or included."),
        reason: "The desktop also lists both supported CLI assistants in the error.",
    },
    Allowed {
        fixture: "agent_config",
        case: "readAgentConfig: removed provider claude",
        port: Port::Output(r#"{"provider":"claude","apiKey":"","model":""}"#),
        reason: "The desktop uses the signed-in Claude Code CLI and its default model.",
    },
    Allowed {
        fixture: "agent_config",
        case: "missingAgentKeys: removed provider claude",
        port: Port::Output("[]"),
        reason: "The Claude Code CLI uses its own sign-in.",
    },
    Allowed {
        fixture: "agent_config",
        case: "missingKeys (env.ts, process.env): invalid stt provider throws",
        port: Port::Error("Unknown STT_PROVIDER \"bad\". Choose auto, macos, openai, groq, or included."),
        reason: "The desktop now offers included transcription alongside the original providers.",
    },
    Allowed {
        fixture: "transcription_config",
        case: "pickTranscriptionProvider: unknown provider",
        port: Port::Error("Unknown STT_PROVIDER \"whisper\". Choose auto, macos, openai, groq, or included."),
        reason: "The desktop now offers included transcription alongside the original providers.",
    },
    Allowed {
        fixture: "transcription_config",
        case: "readTranscriptionConfig: unknown provider",
        port: Port::Error("Unknown STT_PROVIDER \"whisper\". Choose auto, macos, openai, groq, or included."),
        reason: "The desktop now offers included transcription alongside the original providers.",
    },
    Allowed {
        fixture: "transcription_config",
        case: "missingTranscriptionKeys: unknown provider",
        port: Port::Error("Unknown STT_PROVIDER \"whisper\". Choose auto, macos, openai, groq, or included."),
        reason: "The desktop now offers included transcription alongside the original providers.",
    },
    Allowed {
        fixture: "transcription_config",
        case: "pickTranscriptionProvider: typo provider with key",
        port: Port::Error("Unknown STT_PROVIDER \"typo\". Choose auto, macos, openai, groq, or included."),
        reason: "The desktop now offers included transcription alongside the original providers.",
    },
    Allowed {
        fixture: "transcription_config",
        case: "readTranscriptionConfig: typo provider with key",
        port: Port::Error("Unknown STT_PROVIDER \"typo\". Choose auto, macos, openai, groq, or included."),
        reason: "The desktop now offers included transcription alongside the original providers.",
    },
    Allowed {
        fixture: "transcription_config",
        case: "missingTranscriptionKeys: typo provider with key",
        port: Port::Error("Unknown STT_PROVIDER \"typo\". Choose auto, macos, openai, groq, or included."),
        reason: "The desktop now offers included transcription alongside the original providers.",
    },
    Allowed {
        fixture: "settings_tables",
        case: "outputLanguage OUTPUT_LANGUAGE=\"toString\"",
        port: Port::Output("\"English\""),
        reason: "original bug: meetingLanguages[locale] finds Object.prototype.toString; the port falls back to English",
    },
    Allowed {
        fixture: "settings_tables",
        case: "outputLanguage OUTPUT_LANGUAGE=\"constructor\"",
        port: Port::Output("\"English\""),
        reason: "original bug: meetingLanguages[locale] finds the Object constructor; the port falls back to English",
    },
    Allowed {
        fixture: "settings_store",
        case: "*",
        port: Port::Mapped,
        reason: "API keys live in a SecretStore, not as safeStorage ciphertext in settings.json: fixture ciphertext is moved to and compared with the store",
    },
    Allowed {
        fixture: "settings_store",
        case: "malformed settings.json throws",
        port: Port::Error("key must be a string at line 1 column 2"),
        reason: "engine-dependent JSON parse message (serde_json instead of V8)",
    },
    Allowed {
        fixture: "settings_store",
        case: "encryption unavailable with secret",
        port: Port::Error(
            "Credential storage is unavailable. Settings were not saved. (encryption is unavailable)",
        ),
        reason: "Windows credential storage wording instead of macOS safeStorage",
    },
    Allowed {
        fixture: "constrain_overlay",
        case: "primary 1920x1080 / fractional",
        port: Port::NotReplayable,
        reason: "Rect holds whole physical pixels; Electron DIP bounds could be fractional",
    },
    Allowed {
        fixture: "constrain_overlay",
        case: "menu-bar offset 1440x875 at y=25 / fractional",
        port: Port::NotReplayable,
        reason: "Rect holds whole physical pixels; Electron DIP bounds could be fractional",
    },
    Allowed {
        fixture: "constrain_overlay",
        case: "left display at negative x / fractional",
        port: Port::NotReplayable,
        reason: "Rect holds whole physical pixels; Electron DIP bounds could be fractional",
    },
    Allowed {
        fixture: "constrain_overlay",
        case: "display above at negative y / fractional",
        port: Port::NotReplayable,
        reason: "Rect holds whole physical pixels; Electron DIP bounds could be fractional",
    },
    Allowed {
        fixture: "constrain_overlay",
        case: "right display offset / fractional",
        port: Port::NotReplayable,
        reason: "Rect holds whole physical pixels; Electron DIP bounds could be fractional",
    },
    Allowed {
        fixture: "constrain_overlay",
        case: "tiny 400x300 / fractional",
        port: Port::NotReplayable,
        reason: "Rect holds whole physical pixels; Electron DIP bounds could be fractional",
    },
    Allowed {
        fixture: "meeting_modes",
        case: "*",
        port: Port::Mapped,
        reason: "save() ids are random v4 UUIDs in the port and a counter in the recorder; ids are paired in creation order",
    },
    Allowed {
        fixture: "meeting_modes",
        case: "choose built-ins, aliases and unknown ids",
        port: Port::NotReplayable,
        reason: "choose(42): the typed API takes &str",
    },
    Allowed {
        fixture: "meeting_modes",
        case: "save error paths",
        port: Port::NotReplayable,
        reason: "undefined id, numeric title or instructions, and non-array references cannot be passed to the typed API",
    },
    Allowed {
        fixture: "meeting_modes",
        case: "malformed JSON",
        port: Port::Error("key must be a string at line 1 column 2"),
        reason: "engine-dependent JSON parse message (serde_json instead of V8)",
    },
    Allowed {
        fixture: "meeting_modes",
        case: "JSON null",
        port: Port::Error("Cannot read saved meeting modes."),
        reason: "the original leaks a V8 TypeError for a `null` file; the port reports its own unreadable-file message",
    },
    Allowed {
        fixture: "history",
        case: "*",
        port: Port::Mapped,
        reason: "add(): the id is a random v4 UUID and endedAt the wall clock (Date.now is not injectable); both are checked, then paired",
    },
    Allowed {
        fixture: "history",
        case: "get(number)",
        port: Port::NotReplayable,
        reason: "the typed API takes &str ids",
    },
    Allowed {
        fixture: "history",
        case: "get(undefined)",
        port: Port::NotReplayable,
        reason: "the typed API takes &str ids",
    },
    Allowed {
        fixture: "history",
        case: "edit title number",
        port: Port::NotReplayable,
        reason: "the typed API takes &str titles",
    },
    Allowed {
        fixture: "history",
        case: "edit notes undefined",
        port: Port::NotReplayable,
        reason: "the typed API takes &str notes",
    },
    Allowed {
        fixture: "history",
        case: "get(malformed file)",
        port: Port::Error("expected value at line 1 column 1"),
        reason: "engine-dependent JSON parse message (serde_json instead of V8)",
    },
    Allowed {
        fixture: "history",
        case: "get(directory named like a meeting)",
        port: Port::ErrorContains("os error"),
        reason: "engine-dependent: the OS error for reading a directory instead of Node's EISDIR",
    },
];

// ---------------------------------------------------------------------------
// Harness

fn load_fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../parity/fixtures")
        .join(format!("{name}.json"));
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn short(value: &impl std::fmt::Debug) -> String {
    let text = format!("{value:?}");
    if text.chars().count() > 400 {
        format!("{}…", text.chars().take(400).collect::<String>())
    } else {
        text
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Bucket {
    Exact,
    Mapped,
    Allowed,
    Partial,
    NotReplayable,
    Elsewhere,
}

struct Replay {
    fixture: &'static str,
    data: Value,
    counts: BTreeMap<&'static str, usize>,
    seen: usize,
    hit: Vec<&'static str>,
    failures: Vec<String>,
}

impl Replay {
    fn new(fixture: &'static str) -> Self {
        Self {
            fixture,
            data: load_fixture(fixture),
            counts: BTreeMap::new(),
            seen: 0,
            hit: Vec::new(),
            failures: Vec::new(),
        }
    }

    fn cases(&self) -> Vec<Value> {
        self.data["cases"].as_array().expect("cases").clone()
    }

    fn entry(&self, case: &str) -> Option<&'static Allowed> {
        ALLOWED
            .iter()
            .find(|entry| entry.fixture == self.fixture && entry.case == case)
    }

    fn put(&mut self, bucket: Bucket) {
        self.seen += 1;
        let label = match bucket {
            Bucket::Exact => "exact",
            Bucket::Mapped => "mapped",
            Bucket::Allowed => "allowed",
            Bucket::Partial => "partial",
            Bucket::NotReplayable => "not replayable",
            Bucket::Elsewhere => "elsewhere",
        };
        *self.counts.entry(label).or_default() += 1;
        if bucket == Bucket::Mapped {
            self.hit.push("*");
        }
    }

    fn fail(&mut self, message: String) {
        self.seen += 1;
        self.failures.push(message);
    }

    /// A case whose input the typed API cannot express; it must be allow-listed.
    fn not_replayable(&mut self, name: &str) {
        match self.entry(name) {
            Some(entry) if matches!(entry.port, Port::NotReplayable) => {
                self.hit.push(entry.case);
                self.put(Bucket::NotReplayable);
            }
            _ => self.fail(format!("{name}: not replayable but not allow-listed")),
        }
    }

    /// Compare `actual` with the recorded output or error.
    fn check(&mut self, case: &Value, actual: Result<Value, String>) {
        let expected = expected_of(case);
        self.check_against(case, expected, actual, false);
    }

    /// Compare with an `expected` value that may have been normalized (`mapped`).
    fn check_against(
        &mut self,
        case: &Value,
        expected: Result<Value, String>,
        actual: Result<Value, String>,
        mapped: bool,
    ) {
        let name = case["name"].as_str().expect("case name");
        let entry = self.entry(name);
        if actual == expected {
            if let Some(entry) = entry {
                self.fail(format!(
                    "{name}: allow-listed ({}) but matches exactly; remove the entry",
                    entry.reason
                ));
                return;
            }
            self.put(if mapped { Bucket::Mapped } else { Bucket::Exact });
            return;
        }
        let allowed = entry.is_some_and(|entry| port_matches(entry.port, &actual));
        if allowed {
            self.hit.push(entry.expect("entry").case);
            self.put(Bucket::Allowed);
        } else {
            self.fail(format!(
                "{name}:\n    expected {}\n    actual   {}",
                short(&expected),
                short(&actual)
            ));
        }
    }

    fn finish(self, expected_cases: usize) {
        let total = self.data["cases"].as_array().map_or(0, Vec::len);
        let mut problems = self.failures;
        if total != expected_cases {
            problems.push(format!(
                "fixture has {total} cases, README says {expected_cases}"
            ));
        }
        if self.seen != total {
            problems.push(format!("bucketed {} of {total} cases", self.seen));
        }
        for entry in ALLOWED.iter().filter(|entry| entry.fixture == self.fixture) {
            if !self.hit.contains(&entry.case) {
                problems.push(format!(
                    "allow-list entry never needed: {:?} ({})",
                    entry.case, entry.reason
                ));
            }
        }
        let counts: Vec<String> = self
            .counts
            .iter()
            .map(|(label, count)| format!("{label} {count}"))
            .collect();
        println!(
            "parity {}: {total} cases: {}",
            self.fixture,
            counts.join(", ")
        );
        assert!(
            problems.is_empty(),
            "{} mismatches:\n{}",
            self.fixture,
            problems.join("\n")
        );
    }
}

fn port_matches(port: Port, actual: &Result<Value, String>) -> bool {
    match port {
        Port::Error(message) => actual.as_ref().err().is_some_and(|e| e == message),
        Port::ErrorContains(text) => actual.as_ref().err().is_some_and(|e| e.contains(text)),
        Port::Output(json) => actual.as_ref().ok() == Some(&serde_json::from_str(json).unwrap()),
        Port::NotReplayable | Port::Mapped => false,
    }
}

fn expected_of(case: &Value) -> Result<Value, String> {
    match case.get("error") {
        Some(error) => Err(error.as_str().expect("error message").to_string()),
        None => Ok(case["output"].clone()),
    }
}

fn is_undefined(value: &Value) -> bool {
    matches!(value, Value::Object(map) if map.len() == 1 && map.get("$undefined") == Some(&Value::Bool(true)))
}

/// `{"$undefined": true}` becomes a missing property (the recorder's `decode`).
fn decode(value: &Value) -> Option<Value> {
    if is_undefined(value) {
        return None;
    }
    Some(match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter_map(|(key, value)| decode(value).map(|value| (key.clone(), value)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| decode(item).unwrap_or(Value::Null))
                .collect(),
        ),
        other => other.clone(),
    })
}

fn platform(value: &Value) -> Platform {
    match value.as_str() {
        Some("darwin") => Platform::Darwin,
        Some("win32") => Platform::Win32,
        Some("linux") => Platform::Linux,
        other => panic!("unknown platform {other:?}"),
    }
}

fn env_of(value: &Value) -> Env {
    value
        .as_object()
        .map(|map| {
            map.iter()
                .filter_map(|(key, value)| value.as_str().map(|value| (key.clone(), value.into())))
                .collect()
        })
        .unwrap_or_default()
}

fn env_json(env: &Env) -> Value {
    Value::Object(
        env.iter()
            .map(|(key, value)| (key.clone(), Value::String(value.clone())))
            .collect(),
    )
}

fn str_of(case: &Value, key: &str) -> String {
    case["input"][key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} is not a string"))
        .to_string()
}

/// Standard base64, enough for the fake safeStorage ciphertext.
fn base64_decode(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut buffer, mut bits) = (0u32, 0);
    for byte in text.bytes().filter(|byte| *byte != b'=') {
        let index = ALPHABET.iter().position(|c| *c == byte).expect("base64");
        buffer = (buffer << 6) | index as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    out
}

/// The fake `safeStorage.decryptString(Buffer.from(stored, "base64"))`.
fn decrypt(cipher: &str) -> String {
    let plain = String::from_utf8(base64_decode(cipher)).unwrap();
    plain.strip_prefix("enc:").unwrap_or(&plain).to_string()
}

// ---------------------------------------------------------------------------
// Settings

#[test]
fn normalize_shortcut_replays() {
    let mut replay = Replay::new("normalize_shortcut");
    for case in replay.cases() {
        let value = str_of(&case, "value");
        let actual = normalize_shortcut(&value, platform(&case["input"]["platform"]));
        replay.check(&case, Ok(json!(actual)));
    }
    replay.finish(142);
}

#[test]
fn validate_settings_replays() {
    let mut replay = Replay::new("validate_settings");
    for case in replay.cases() {
        let input = decode(&case["input"]).unwrap_or(Value::Null);
        let actual = validate_settings_for(&input, platform(&case["platform"]));
        replay.check(&case, actual.map(|env| env_json(&env)));
    }
    replay.finish(278);
}

fn pairs(items: &[(&str, &str)]) -> Value {
    json!(items.iter().map(|(k, v)| [k, v]).collect::<Vec<_>>())
}

#[test]
fn settings_tables_replay() {
    let mut replay = Replay::new("settings_tables");
    for case in replay.cases() {
        let actual = match (case["fn"].as_str(), case["name"].as_str().unwrap()) {
            (Some("outputLanguage"), _) => json!(output_language(&env_of(&case["input"]["env"]))),
            (None, "settingDefaults") => pairs(SETTING_DEFAULTS),
            (None, "secretKeys") => json!(SECRET_KEYS),
            (None, "shortcutKeys") => json!(SHORTCUT_KEYS),
            (None, "legacyShortcutDefaults") => pairs(LEGACY_SHORTCUT_DEFAULTS),
            (None, "meetingLanguages") => pairs(MEETING_LANGUAGES),
            (None, "blank-allowed keys (behavioural)") => {
                // As the recorder derived it: validate the defaults with one key blank.
                let defaults: Map<String, Value> = SETTING_DEFAULTS
                    .iter()
                    .map(|(key, value)| (key.to_string(), json!(value)))
                    .collect();
                let blank: Vec<&str> = SETTING_DEFAULTS
                    .iter()
                    .map(|(key, _)| *key)
                    .filter(|key| {
                        let mut input = defaults.clone();
                        input.insert(key.to_string(), json!(""));
                        validate_settings_for(&Value::Object(input), Platform::Win32).is_ok()
                    })
                    .collect();
                json!(blank)
            }
            other => panic!("unknown settings_tables case {other:?}"),
        };
        replay.check(&case, Ok(actual));
    }
    replay.finish(22);
}

/// `encryptionAvailable: false`: every call fails.
struct UnavailableSecrets;

impl SecretStore for UnavailableSecrets {
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Err("encryption is unavailable".into())
    }
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Err("encryption is unavailable".into())
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Err("encryption is unavailable".into())
    }
}

fn stored_secrets(store: &MemorySecretStore) -> BTreeMap<String, String> {
    SECRET_KEYS
        .iter()
        .filter_map(|key| {
            store
                .get(key)
                .unwrap()
                .map(|value| (key.to_string(), value))
        })
        .collect()
}

#[test]
fn settings_store_replays() {
    let mut replay = Replay::new("settings_store");
    for case in replay.cases() {
        let input = &case["input"];
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        match case["fn"].as_str() {
            Some("loadSettings") => {
                let secrets = Arc::new(MemorySecretStore::default());
                let mut mapped = false;
                match &input["settingsJson"] {
                    Value::Null => {}
                    Value::String(text) => fs::write(&file, text).unwrap(),
                    Value::Object(stored) => {
                        let mut stored = stored.clone();
                        for key in SECRET_KEYS {
                            if let Some(Value::String(cipher)) = stored.remove(*key) {
                                secrets.set(key, &decrypt(&cipher)).unwrap();
                                mapped = true;
                            }
                        }
                        fs::write(&file, Value::Object(stored).to_string()).unwrap();
                    }
                    other => fs::write(&file, other.to_string()).unwrap(),
                }
                let store = SettingsStore::new(dir.path(), secrets);
                let mut env = env_of(&input["env"]);
                let before = env.clone();
                let actual = store.load(&mut env).map(|()| json!({ "env": env_json(&env) }));
                if actual.is_err() {
                    assert_eq!(env, before, "{}: env changed on error", case["name"]);
                }
                replay.check_against(&case, expected_of(&case), actual, mapped);
            }
            Some("publicSettings") => {
                let actual = serde_json::to_value(public_settings(&env_of(&input["env"]))).unwrap();
                replay.check(&case, Ok(actual));
            }
            Some("saveSettings") => {
                if let Some(existing) = input["existingSettingsJson"].as_object() {
                    fs::write(&file, Value::Object(existing.clone()).to_string()).unwrap();
                }
                let before_file = fs::read_to_string(&file).ok();
                let memory = Arc::new(MemorySecretStore::default());
                let secrets: Arc<dyn SecretStore> = if input["encryptionAvailable"] == json!(false) {
                    Arc::new(UnavailableSecrets)
                } else {
                    memory.clone()
                };
                let store = SettingsStore::new(dir.path(), secrets);
                let mut env = env_of(&input["env"]);
                let before_env = env.clone();
                let actual = store.save(&env_of(&input["input"]), &mut env).map(|()| {
                    let names: Vec<String> = fs::read_dir(dir.path())
                        .unwrap()
                        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                        .collect();
                    json!({
                        "settingsJsonText": fs::read_to_string(&file).unwrap(),
                        "env": env_json(&env),
                        "tmpLeft": names != ["settings.json"],
                    })
                });
                if actual.is_err() {
                    assert_eq!(fs::read_to_string(&file).ok(), before_file, "file written on error");
                    assert_eq!(env, before_env, "env changed on error");
                }
                // The recorded file holds the ciphertext; the port keeps it in the store.
                let mut expected = expected_of(&case);
                let mut mapped = false;
                let mut expected_secrets = BTreeMap::new();
                if let Ok(output) = &mut expected {
                    let text = output["settingsJsonText"].as_str().unwrap();
                    let mut stored: OrderedMap = serde_json::from_str(text).unwrap();
                    // The rewrite below is byte-faithful: serde's pretty printer
                    // reproduces `JSON.stringify(stored, null, 2)` for this file.
                    assert_eq!(serde_json::to_string_pretty(&stored).unwrap(), text);
                    let mut kept = OrderedMap::new();
                    for (key, value) in stored.iter() {
                        if SECRET_KEYS.contains(&key) {
                            expected_secrets.insert(key.to_string(), decrypt(value));
                        } else {
                            kept.insert(key, value);
                        }
                    }
                    mapped = kept.len() != stored.len();
                    stored = kept;
                    output["settingsJsonText"] = json!(serde_json::to_string_pretty(&stored).unwrap());
                }
                if actual.is_ok() {
                    assert_eq!(stored_secrets(&memory), expected_secrets, "{}: secrets", case["name"]);
                }
                replay.check_against(&case, expected, actual, mapped);
            }
            other => panic!("unknown settings_store fn {other:?}"),
        }
    }
    replay.finish(30);
}

// ---------------------------------------------------------------------------
// Provider configuration

fn keys_json(result: Result<Vec<String>, String>) -> Result<Value, String> {
    result.map(|keys| json!(keys))
}

#[test]
fn agent_config_replays() {
    let mut replay = Replay::new("agent_config");
    for case in replay.cases() {
        let env = env_of(&case["input"]["env"]);
        let actual = match case["fn"].as_str() {
            // `base_url` is a port-only field (mock server override) and is not compared.
            Some("readAgentConfig") => read_agent_config(&env).map(|config| {
                let mut value = json!({ "provider": config.provider.as_str(), "apiKey": config.api_key, "model": config.model });
                if let Some(tier) = config.service_tier {
                    value["serviceTier"] = json!(tier.as_str());
                }
                value
            }),
            Some("missingAgentKeys") => keys_json(missing_agent_keys(&env)),
            Some("missingKeys") => keys_json(missing_keys(&env)),
            Some("createAgentProvider") => {
                replay.put(Bucket::Elsewhere);
                continue;
            }
            other => panic!("unknown agent_config fn {other:?}"),
        };
        replay.check(&case, actual);
    }
    replay.finish(53);
}

#[test]
fn transcription_config_replays() {
    let mut replay = Replay::new("transcription_config");
    for case in replay.cases() {
        let env = env_of(&case["input"]["env"]);
        let actual = match case["fn"].as_str() {
            Some("pickTranscriptionProvider") => {
                pick_transcription_provider(&env).map(|provider| json!(provider.as_str()))
            }
            Some("readTranscriptionConfig") => read_transcription_config(&env).map(|config| {
                if config.mode == TranscriptionMode::Live {
                    json!({ "provider": config.provider.as_str(), "mode": config.mode.as_str() })
                } else {
                    json!({
                        "provider": config.provider.as_str(), "mode": config.mode.as_str(),
                        "apiKey": config.api_key, "model": config.model, "url": config.url,
                    })
                }
            }),
            Some("missingTranscriptionKeys") => keys_json(missing_transcription_keys(&env)),
            Some("createTranscriptionProvider") => {
                replay.put(Bucket::Elsewhere);
                continue;
            }
            other => panic!("unknown transcription_config fn {other:?}"),
        };
        replay.check(&case, actual);
    }
    replay.finish(68);
}

// ---------------------------------------------------------------------------
// Layout and text

fn rect(value: &Value) -> Option<Rect> {
    let field = |key: &str| {
        let number = value[key].as_f64()?;
        (number.fract() == 0.0).then_some(number as i32)
    };
    Some(Rect {
        x: field("x")?,
        y: field("y")?,
        width: field("width")?,
        height: field("height")?,
    })
}

#[test]
fn constrain_overlay_replays() {
    let mut replay = Replay::new("constrain_overlay");
    for case in replay.cases() {
        let (Some(bounds), Some(work_area)) = (
            rect(&case["input"]["bounds"]),
            rect(&case["input"]["workArea"]),
        ) else {
            replay.not_replayable(case["name"].as_str().unwrap());
            continue;
        };
        let out = constrain_overlay(bounds, work_area);
        replay.check(
            &case,
            Ok(json!({ "width": out.width, "height": out.height, "x": out.x, "y": out.y })),
        );
    }
    replay.finish(39);
}

#[test]
fn bounded_text_replays() {
    let mut replay = Replay::new("bounded_text");
    for case in replay.cases() {
        let input = &case["input"];
        let actual = bounded_text(
            input["text"].as_str(),
            input["max"].as_u64().unwrap() as usize,
            input["label"].as_str().unwrap(),
            input["optional"].as_bool().unwrap(),
        );
        replay.check(&case, actual.map(|text| json!(text)));
    }
    replay.finish(32);
}

// ---------------------------------------------------------------------------
// Meeting modes

fn modes_state(modes: &MeetingModes) -> Value {
    let list = modes.list();
    json!({
        "selected": list.selected,
        "active": modes.active().id,
        "modes": list.modes.iter().map(|mode| if mode.built_in {
            mode.mode.id.clone()
        } else {
            format!("{} (custom)", mode.mode.id)
        }).collect::<Vec<_>>(),
        "custom": list.modes.iter().filter(|mode| !mode.built_in).collect::<Vec<_>>(),
        "file": match fs::read_to_string(modes.file()) {
            Err(_) => Value::Null,
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| json!({ "unparsedText": text })),
        },
    })
}

/// Fixture ids paired with the ids the port generated, in creation order.
#[derive(Default)]
struct Ids(Vec<(String, String)>);

impl Ids {
    fn to_port(&self, id: &str) -> String {
        self.0
            .iter()
            .find(|(fixture, _)| fixture == id)
            .map_or_else(|| id.to_string(), |(_, port)| port.clone())
    }
    fn to_fixture(&self, value: Value) -> Value {
        let mut text = value.to_string();
        for (fixture, port) in &self.0 {
            text = text.replace(port.as_str(), fixture);
        }
        serde_json::from_str(&text).unwrap()
    }
}

enum Step {
    Done(Result<Value, String>),
    /// The arguments cannot be passed to the typed API.
    Unexpressible,
}

fn mode_step(modes: &mut MeetingModes, ids: &Ids, op: &str, args: &[Value]) -> Step {
    let ok = |result: Result<(), String>| Step::Done(result.map(|()| json!(true)));
    match op {
        "load" => ok(modes.load()),
        "active" => Step::Done(Ok(serde_json::to_value(modes.active()).unwrap())),
        "choose" | "remove" => match args[0].as_str() {
            Some(id) if op == "choose" => ok(modes.choose(&ids.to_port(id))),
            Some(id) => ok(modes.remove(&ids.to_port(id))),
            None => Step::Unexpressible,
        },
        "save" => {
            let id = match &args[0] {
                Value::Null => None,
                Value::String(id) => Some(ids.to_port(id)),
                _ => return Step::Unexpressible,
            };
            let (Some(title), Some(instructions)) = (args[1].as_str(), args[2].as_str()) else {
                return Step::Unexpressible;
            };
            let references = match args.get(3) {
                None => ModeReferences::Keep,
                Some(value) if is_undefined(value) => ModeReferences::Keep,
                Some(Value::Null) => ModeReferences::Clear,
                Some(Value::Array(items)) if items.iter().all(Value::is_string) => {
                    ModeReferences::Set(items.iter().map(|item| item.as_str().unwrap().into()).collect())
                }
                Some(_) => return Step::Unexpressible,
            };
            ok(modes.save(id.as_deref(), title, instructions, references))
        }
        other => panic!("unknown meeting_modes op {other}"),
    }
}

#[test]
fn meeting_modes_replay() {
    let mut replay = Replay::new("meeting_modes");
    let mut skipped_steps = 0;
    for case in replay.cases() {
        let name = case["name"].as_str().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("meeting-modes.json");
        match &case["input"]["modesJson"] {
            Value::Null => {}
            Value::String(text) => fs::write(&file, text).unwrap(),
            other => fs::write(&file, other.to_string()).unwrap(),
        }
        let mut modes = MeetingModes::new(&file);
        let Some(steps) = case["input"]["steps"].as_array() else {
            modes.load().unwrap();
            let actual = match name {
                "list() on a fresh install" => serde_json::to_value(modes.list()).unwrap(),
                "active() on a fresh install" => serde_json::to_value(modes.active()).unwrap(),
                other => panic!("unknown meeting_modes case {other}"),
            };
            replay.check(&case, Ok(actual));
            continue;
        };
        let expected = case["output"].as_array().unwrap();
        let mut ids = Ids::default();
        let (mut allowed, mut skipped, mut failure) = (false, false, None);
        let all_steps = std::iter::once(json!(["load"])).chain(steps.iter().cloned());
        for (index, step) in all_steps.enumerate() {
            let step = step.as_array().unwrap().clone();
            let (op, args) = (step[0].as_str().unwrap(), &step[1..]);
            let want = &expected[index];
            match mode_step(&mut modes, &ids, op, args) {
                Step::Unexpressible => {
                    // Skipping is sound only when the original changed nothing.
                    let before = &expected[index.saturating_sub(1)]["state"];
                    if want.get("error").is_none() || (index > 0 && &want["state"] != before) {
                        failure = Some(format!("step {index} {op}: unexpressible step changed the state"));
                        break;
                    }
                    skipped = true;
                    skipped_steps += 1;
                }
                Step::Done(result) => {
                    if op == "save" && result.is_ok() && args[0].is_null() {
                        let fixture_id = want["state"]["selected"].as_str().unwrap_or_default();
                        ids.0.push((fixture_id.to_string(), modes.active().id));
                    }
                    let mut got = json!({ "op": op, "args": args });
                    match result {
                        Ok(value) => got["ok"] = value,
                        Err(error) => got["error"] = json!(error),
                    }
                    got["state"] = modes_state(&modes);
                    let mut got = ids.to_fixture(got);
                    if &got != want {
                        let entry = replay.entry(name);
                        if let (Some(Port::Error(message)), Some(error)) =
                            (entry.map(|entry| entry.port), got.get("error"))
                            && error == message
                        {
                            got["error"] = want["error"].clone();
                        }
                        if &got == want {
                            allowed = true;
                        } else {
                            failure = Some(format!(
                                "step {index} {op}:\n    expected {}\n    actual   {}",
                                short(want),
                                short(&got)
                            ));
                            break;
                        }
                    }
                }
            }
        }
        let entry = replay.entry(name).map(|entry| entry.case);
        match failure {
            Some(message) => replay.fail(format!("{name}: {message}")),
            None if allowed || skipped => {
                if entry.is_none() {
                    replay.fail(format!("{name}: differs or skips steps without an allow-list entry"));
                    continue;
                }
                replay.hit.push(entry.unwrap());
                replay.put(if allowed { Bucket::Allowed } else { Bucket::Partial });
            }
            None if entry.is_some() => replay.fail(format!("{name}: allow-listed but exact")),
            None => replay.put(if ids.0.is_empty() { Bucket::Exact } else { Bucket::Mapped }),
        }
    }
    println!("parity meeting_modes: {skipped_steps} steps not replayable");
    replay.finish(15);
}

// ---------------------------------------------------------------------------
// Meeting history

fn write_meetings(dir: &Path, stamp: &Value) {
    for meeting in stamp["meetings"].as_array().unwrap() {
        let file = dir.join(format!("{}.json", meeting["id"].as_str().unwrap()));
        fs::write(file, meeting.to_string()).unwrap();
    }
}

fn history_value<T: serde::Serialize>(result: Result<T, String>) -> Result<Value, String> {
    result.map(|value| serde_json::to_value(value).unwrap())
}

#[test]
fn history_replays() {
    let mut replay = Replay::new("history");
    let stamp = replay.data["directory"].clone();
    let fixed = tempfile::tempdir().unwrap();
    write_meetings(fixed.path(), &stamp);
    for (name, content) in stamp["extraFiles"].as_object().unwrap() {
        fs::write(fixed.path().join(name), content.as_str().unwrap()).unwrap();
    }
    for name in stamp["directories"].as_array().unwrap() {
        fs::create_dir(fixed.path().join(name.as_str().unwrap())).unwrap();
    }
    let shared = MeetingHistory::new(fixed.path());
    for case in replay.cases() {
        let input = &case["input"];
        let name = case["name"].as_str().unwrap();
        let id = input["id"].as_str();
        let actual = match case["fn"].as_str().unwrap() {
            "list" => {
                let history = match input["directory"].as_str() {
                    Some("missing") => MeetingHistory::new(fixed.path().join("nope")),
                    _ => shared.clone(),
                };
                // `list(query = "")`: an omitted query is the empty query.
                let query = input["query"].as_str().unwrap_or_default();
                history_value(history.list(query))
            }
            "markdown" => shared.markdown(id.unwrap()).map(|text| json!(text)),
            "get" => match id {
                Some(id) => history_value(shared.get(id)),
                None => {
                    replay.not_replayable(name);
                    continue;
                }
            },
            "edit" => {
                let (Some(title), Some(notes)) = (input["title"].as_str(), input["notes"].as_str())
                else {
                    replay.not_replayable(name);
                    continue;
                };
                let dir = tempfile::tempdir().unwrap();
                write_meetings(dir.path(), &stamp);
                let history = MeetingHistory::new(dir.path());
                history.edit(id.unwrap(), title, notes).map(|meeting| {
                    let text = fs::read_to_string(dir.path().join(format!("{}.json", meeting.id)));
                    json!({ "result": meeting, "fileText": text.unwrap() })
                })
            }
            "delete" => {
                let dir = tempfile::tempdir().unwrap();
                write_meetings(dir.path(), &stamp);
                let history = MeetingHistory::new(dir.path());
                history.delete(id.unwrap()).map(|()| {
                    let remaining = history.list("").unwrap();
                    json!({ "remaining": remaining.iter().map(|item| item.id.clone()).collect::<Vec<_>>() })
                })
            }
            "add" => {
                replay_add(&mut replay, &case);
                continue;
            }
            other => panic!("unknown history fn {other}"),
        };
        replay.check(&case, actual);
    }
    replay.finish(50);
}

/// `add()` with the clock and the id generator of the port: both are checked, then the
/// recorded values are substituted so the rest compares exactly.
fn replay_add(replay: &mut Replay, case: &Value) {
    let input = &case["input"];
    let expected = &case["output"]["meeting"];
    let started = input["startedAt"].as_i64().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let history = MeetingHistory::new(dir.path().join("history"));
    let before = now_ms();
    let meeting = history.add(started, input["transcript"].as_str().unwrap()).unwrap();
    let after = now_ms();
    assert!((before..=after).contains(&meeting.ended_at), "endedAt is the clock");
    assert!(
        regex::Regex::new(r"^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$")
            .unwrap()
            .is_match(&meeting.id),
        "{}",
        meeting.id
    );
    let file = fs::read_to_string(dir.path().join("history").join(format!("{}.json", meeting.id)));
    let mut text = json!({
        "meeting": meeting,
        "fileText": file.unwrap(),
        "listed": history.list("").unwrap(),
    })
    .to_string();
    text = text
        .replace(&meeting.id, expected["id"].as_str().unwrap())
        .replace(
            &format!("\"endedAt\":{}", meeting.ended_at),
            &format!("\"endedAt\":{}", expected["endedAt"]),
        )
        .replace(
            &format!("\\\"endedAt\\\":{}", meeting.ended_at),
            &format!("\\\"endedAt\\\":{}", expected["endedAt"]),
        );
    // Titles use the local time zone; the fixture was recorded in America/Sao_Paulo
    // (UTC-3 on both dates). Elsewhere only the format can be checked.
    let offset = Local
        .timestamp_millis_opt(started)
        .unwrap()
        .offset()
        .fix()
        .local_minus_utc();
    if offset != -3 * 3600 {
        assert_eq!(meeting.title, meeting_title(started));
        text = text.replace(&meeting.title, expected["title"].as_str().unwrap());
    }
    let actual: Value = serde_json::from_str(&text).unwrap();
    replay.check_against(case, expected_of(case), Ok(actual), true);
}
