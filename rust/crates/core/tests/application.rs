//! Settings parts of `tests/application.test.cjs` (`validateSettings`, storage and
//! migration). The context library part lives in `tests/context.rs`.
//!
//! The original encrypted API keys inside `settings.json` with Electron's
//! `safeStorage`; the port keeps them in a `SecretStore`. The encryption asserts
//! become: keys are written to the secret store and never to `settings.json` or
//! the public settings, a failing store leaves the file and the environment
//! untouched on save, and a failing store read leaves the environment untouched
//! on load.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use commit_bird_core::settings::*;
use commit_bird_core::{Env, MemorySecretStore, SecretStore};
use serde_json::{Map, Value, json};

fn defaults() -> Map<String, Value> {
    SETTING_DEFAULTS
        .iter()
        .map(|(key, value)| (key.to_string(), json!(value)))
        .collect()
}

fn with(overrides: &[(&str, Value)]) -> Value {
    let mut map = defaults();
    for (key, value) in overrides {
        map.insert(key.to_string(), value.clone());
    }
    Value::Object(map)
}

fn defaults_env() -> Env {
    SETTING_DEFAULTS
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

fn rejects(overrides: &[(&str, Value)], fragment: &str) {
    let error = validate_settings(&with(overrides)).expect_err(fragment);
    assert!(
        error.contains(fragment),
        "{error:?} should contain {fragment:?}"
    );
}

#[test]
fn settings_reject_unsupported_providers_and_conflicting_shortcut_aliases() {
    rejects(&[("AGENT_PROVIDER", json!("unknown"))], "supported agent");
    rejects(
        &[("STT_PROVIDER", json!("unknown"))],
        "supported transcription",
    );
    rejects(
        &[("SCREEN_ASSIST_HOTKEY", json!("Shift+Option+Space"))],
        "different shortcut",
    );
    rejects(
        &[("STEALTH_HOTKEY", json!("Ctrl+Option+Space"))],
        "different shortcut",
    );
    let optional = validate_settings(&with(&[
        ("HOTKEY", json!("")),
        ("OVERLAY_TOGGLE_HOTKEY", json!("")),
    ]))
    .unwrap();
    assert_eq!(optional["HOTKEY"], "");
    assert_eq!(optional["OVERLAY_TOGGLE_HOTKEY"], "");
    rejects(&[("STEALTH_HOTKEY", json!(""))], "Enter a value");
    assert_eq!(
        setting_default("FULL_SCREENSHOT_HOTKEY"),
        Some("Alt+Ctrl+Space")
    );
    rejects(
        &[(
            "FULL_SCREENSHOT_HOTKEY",
            json!(setting_default("HOTKEY").unwrap()),
        )],
        "different shortcut",
    );
    rejects(&[("AGENT_MODEL", json!(" "))], "Enter a value");
    for value in ["29", "101", "50.5", "NaN", "Infinity"] {
        rejects(&[("OVERLAY_OPACITY", json!(value))], "whole percentage");
    }
    assert_eq!(
        validate_settings(&with(&[("OVERLAY_OPACITY", json!("30"))])).unwrap()["OVERLAY_OPACITY"],
        "30"
    );
    assert_eq!(
        validate_settings(&with(&[
            ("AGENT_API_KEY", json!("")),
            ("ignored", json!("untrusted"))
        ]))
        .unwrap(),
        defaults_env()
    );
}

#[test]
fn settings_validation_messages_and_normalization() {
    assert_eq!(
        validate_settings(&Value::Null).unwrap_err(),
        "Invalid settings."
    );
    assert_eq!(
        validate_settings(&json!("text")).unwrap_err(),
        "Invalid settings."
    );
    assert_eq!(
        validate_settings(&json!(5)).unwrap_err(),
        "Invalid settings."
    );
    assert_eq!(
        validate_settings(&json!([])).unwrap_err(),
        "Enter a value for AGENT_PROVIDER."
    );
    assert_eq!(
        validate_settings(&with(&[("AGENT_MODEL", json!(5))])).unwrap_err(),
        "Enter a value for AGENT_MODEL."
    );
    assert_eq!(
        validate_settings(&with(&[("AGENT_MODEL", json!("m".repeat(201)))])).unwrap_err(),
        "AGENT_MODEL is too long."
    );
    assert_eq!(
        validate_settings(&with(&[("OUTPUT_LANGUAGE", json!("xx"))])).unwrap_err(),
        "Choose a supported language."
    );
    assert_eq!(
        validate_settings(&with(&[("AUDIO_SOURCE", json!("line-in"))])).unwrap_err(),
        "Choose an audio source."
    );
    assert_eq!(
        validate_settings(&with(&[("OVERLAY_DISPLAY", json!("second"))])).unwrap_err(),
        "Choose a display."
    );
    assert_eq!(
        validate_settings(&with(&[("AUTO_LAUNCH", json!("yes"))])).unwrap_err(),
        "Choose a login preference."
    );
    assert_eq!(
        validate_settings(&with(&[("AGENT_API_KEY", Value::Null)])).unwrap_err(),
        "Invalid API key."
    );
    assert_eq!(
        validate_settings(&with(&[("OVERLAY_OPACITY", json!("29"))])).unwrap_err(),
        "Overlay opacity must be a whole percentage between 30 and 100."
    );
    assert_eq!(
        validate_settings(&with(&[(
            "SETTINGS_HOTKEY",
            json!("CommandOrControl+Enter")
        )]))
        .unwrap_err(),
        "Each action needs a different shortcut."
    );

    let valid = validate_settings(&with(&[
        ("OVERLAY_DISPLAY", json!("2")),
        ("OVERLAY_OPACITY", json!("1e2")),
        ("AGENT_MODEL", json!("  gpt-5  ")),
        ("AGENT_API_KEY", json!("  secret  ")),
        ("STT_PROVIDER_API_KEY", json!(" ")),
    ]))
    .unwrap();
    assert_eq!(valid["OVERLAY_DISPLAY"], "2");
    assert_eq!(valid["OVERLAY_OPACITY"], "100");
    assert_eq!(valid["AGENT_MODEL"], "gpt-5");
    assert_eq!(valid["AGENT_API_KEY"], "secret");
    assert!(!valid.contains_key("STT_PROVIDER_API_KEY"));
}

/// A secret store whose reads or writes can be made to fail, standing in for the
/// original's unavailable encryption and corrupt ciphertext.
#[derive(Default)]
struct FlakySecrets {
    inner: MemorySecretStore,
    fail_set: AtomicBool,
    fail_get: AtomicBool,
}

impl SecretStore for FlakySecrets {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        if self.fail_get.load(Ordering::SeqCst) {
            return Err("invalid ciphertext".into());
        }
        self.inner.get(key)
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        if self.fail_set.load(Ordering::SeqCst) {
            return Err("credential storage is locked".into());
        }
        self.inner.set(key, value)
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        self.inner.delete(key)
    }
}

#[test]
fn settings_keep_keys_in_secret_storage_preserve_keys_on_blank_input_and_never_expose_credentials_to_the_ui()
 {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(FlakySecrets::default());
    let store = SettingsStore::new(dir.path(), secrets.clone());
    let file = dir.path().join("settings.json");
    let mut env = Env::new();

    fs::write(
        &file,
        r#"{"HOTKEY":"Alt+Space","OVERLAY_UP_HOTKEY":"Ctrl+9","OVERLAY_DOWN_HOTKEY":""}"#,
    )
    .unwrap();
    store.load(&mut env).unwrap();
    assert_eq!(
        &public_settings(&env).values["HOTKEY"],
        setting_default("HOTKEY").unwrap()
    );
    assert_eq!(&public_settings(&env).values["OVERLAY_UP_HOTKEY"], "Ctrl+9");
    assert_eq!(&public_settings(&env).values["OVERLAY_DOWN_HOTKEY"], "");
    fs::write(&file, r#"{"shortcutVersion":"2","HOTKEY":"Alt+Space"}"#).unwrap();
    store.load(&mut env).unwrap();
    assert_eq!(&public_settings(&env).values["HOTKEY"], "Alt+Space");

    env.insert("AGENT_API_KEY".into(), "original-key".into());
    env.insert("STT_PROVIDER_API_KEY".into(), "speech-key".into());
    let input = validate_settings(&with(&[
        ("OVERLAY_OPACITY", json!("65")),
        ("AGENT_API_KEY", json!("")),
        ("STT_PROVIDER_API_KEY", json!("")),
    ]))
    .unwrap();
    store.save(&input, &mut env).unwrap();
    let stored_text = fs::read_to_string(&file).unwrap();
    assert!(!stored_text.contains("original-key"));
    assert!(!stored_text.contains("speech-key"));
    assert!(!stored_text.contains("API_KEY"));
    assert!(
        !serde_json::to_string(&public_settings(&env))
            .unwrap()
            .contains("original-key")
    );
    assert!(public_settings(&env).has_agent_key);
    assert!(public_settings(&env).has_transcription_key);
    assert_eq!(
        secrets.get("AGENT_API_KEY").unwrap().as_deref(),
        Some("original-key")
    );
    assert_eq!(
        secrets.get("STT_PROVIDER_API_KEY").unwrap().as_deref(),
        Some("speech-key")
    );

    env.remove("AGENT_API_KEY");
    env.remove("OVERLAY_OPACITY");
    store.load(&mut env).unwrap();
    assert_eq!(env["AGENT_API_KEY"], "original-key");
    assert_eq!(&public_settings(&env).values["OVERLAY_OPACITY"], "65");

    secrets.fail_set.store(true, Ordering::SeqCst);
    let mut replacement = defaults_env();
    replacement.insert("AGENT_API_KEY".into(), "replacement".into());
    let error = store.save(&replacement, &mut env).unwrap_err();
    assert!(
        error.contains("unavailable") && error.contains("Settings were not saved."),
        "{error}"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), stored_text);
    assert_eq!(env["AGENT_API_KEY"], "original-key");
    secrets.fail_set.store(false, Ordering::SeqCst);

    let mut corrupt: Value = serde_json::from_str(&stored_text).unwrap();
    corrupt["AGENT_PROVIDER"] = json!("cursor");
    fs::write(&file, serde_json::to_string(&corrupt).unwrap()).unwrap();
    secrets.fail_get.store(true, Ordering::SeqCst);
    assert!(
        store
            .load(&mut env)
            .unwrap_err()
            .contains("invalid ciphertext")
    );
    assert_eq!(env["AGENT_PROVIDER"], "openai");
}

#[test]
fn saved_settings_file_keeps_the_original_format() {
    let dir = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(
        dir.path().join("nested"),
        Arc::new(MemorySecretStore::default()),
    );
    let mut env = Env::new();
    let input = validate_settings(&with(&[("AGENT_API_KEY", json!("key"))])).unwrap();
    store.save(&input, &mut env).unwrap();
    let text = fs::read_to_string(store.file()).unwrap();
    let saved: OrderedMap = serde_json::from_str(&text).unwrap();
    let names: Vec<&str> = saved.iter().map(|(key, _)| key).collect();
    let mut expected: Vec<&str> = SETTING_DEFAULTS.iter().map(|(key, _)| *key).collect();
    expected.push("shortcutVersion");
    assert_eq!(names, expected);
    assert_eq!(saved.get("shortcutVersion"), Some("2"));
    assert!(
        text.starts_with("{\n  \"AGENT_PROVIDER\": \"openai\",\n"),
        "{text}"
    );
    assert_eq!(env["AGENT_API_KEY"], "key");
    assert_eq!(
        store.secrets.get("AGENT_API_KEY").unwrap().as_deref(),
        Some("key")
    );
}

#[test]
fn keys_are_read_only_from_the_secret_store_and_removed_when_no_key_remains() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::default());
    let store = SettingsStore::new(dir.path(), secrets.clone());
    // A settings.json written by the Electron app holds safeStorage ciphertext.
    fs::write(
        store.file(),
        r#"{"AGENT_API_KEY":"ZW5jcnlwdGVk","AGENT_MODEL":"gpt-5","shortcutVersion":"2"}"#,
    )
    .unwrap();
    let mut env = Env::new();
    store.load(&mut env).unwrap();
    assert_eq!(env.get("AGENT_API_KEY"), None);
    assert_eq!(env["AGENT_MODEL"], "gpt-5");

    secrets.set("STT_PROVIDER_API_KEY", "stale").unwrap();
    store.save(&defaults_env(), &mut env).unwrap();
    assert_eq!(secrets.get("STT_PROVIDER_API_KEY").unwrap(), None);
    assert_eq!(secrets.get("AGENT_API_KEY").unwrap(), None);
}

#[test]
fn legacy_shortcut_defaults_migrate_from_saved_or_inherited_values() {
    let dir = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(dir.path(), Arc::new(MemorySecretStore::default()));
    fs::write(
        store.file(),
        r#"{"CLEAR_CHAT_HOTKEY":"alt+shift+backspace ","SCREEN_ASSIST_HOTKEY":"Alt+Enter"}"#,
    )
    .unwrap();
    let mut env: Env = [(
        "OVERLAY_TOGGLE_HOTKEY".to_string(),
        "Alt+Shift+B".to_string(),
    )]
    .into();
    store.load(&mut env).unwrap();
    assert_eq!(env["CLEAR_CHAT_HOTKEY"], "CommandOrControl+R");
    assert_eq!(env["OVERLAY_TOGGLE_HOTKEY"], "CommandOrControl+\\");
    assert_eq!(env["SCREEN_ASSIST_HOTKEY"], "Alt+Enter");
    assert!(!env.contains_key("HOTKEY"));

    // A missing file counts as unversioned too, so inherited legacy values migrate.
    let empty = SettingsStore::new(
        dir.path().join("none"),
        Arc::new(MemorySecretStore::default()),
    );
    let mut inherited: Env = [("HOTKEY".to_string(), "Alt+Space".to_string())].into();
    empty.load(&mut inherited).unwrap();
    assert_eq!(inherited["HOTKEY"], "CommandOrControl+Shift+\\");
}

#[test]
fn public_settings_fill_defaults_and_normalize_providers() {
    let env: Env = [
        ("AGENT_PROVIDER", " CURSOR "),
        ("STT_PROVIDER", "Speech"),
        ("AGENT_MODEL", " "),
        ("OVERLAY_OPACITY", ""),
        ("HOTKEY", " Alt+K "),
        ("STT_PROVIDER_API_KEY", " "),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect();
    let public = public_settings(&env);
    assert_eq!(&public.values["AGENT_PROVIDER"], "cursor");
    assert_eq!(&public.values["STT_PROVIDER"], "macos");
    assert_eq!(&public.values["AGENT_MODEL"], "composer-2.5");
    assert_eq!(&public.values["OVERLAY_OPACITY"], "100");
    assert_eq!(&public.values["HOTKEY"], "Alt+K");
    assert_eq!(&public.values["SCREENSHOT_HOTKEY"], "Alt+Shift+Space");
    assert_eq!(public.values.len(), SETTING_DEFAULTS.len());
    let mut codex = env.clone();
    codex.insert("AGENT_PROVIDER".into(), "codex".into());
    assert_eq!(&public_settings(&codex).values["AGENT_MODEL"], "cli-default");
    codex.insert("AGENT_PROVIDER".into(), "Included".into());
    assert_eq!(&public_settings(&codex).values["AGENT_MODEL"], "cli-default");
    assert_eq!(public.shortcut_defaults.len(), SHORTCUT_KEYS.len());
    assert_eq!(
        public.shortcut_defaults.get("HOTKEY"),
        setting_default("HOTKEY")
    );
    assert!(!public.has_agent_key);
    assert!(!public.has_transcription_key);
    let json: Value = serde_json::to_value(&public).unwrap();
    let mut fields: Vec<&String> = json.as_object().unwrap().keys().collect();
    fields.sort();
    assert_eq!(
        fields,
        [
            "hasAgentKey",
            "hasTranscriptionKey",
            "shortcutDefaults",
            "values"
        ]
    );
}
