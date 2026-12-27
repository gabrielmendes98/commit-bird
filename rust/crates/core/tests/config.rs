//! Configuration parts of `tests/providers.test.cjs` and
//! `tests/transcription.test.cjs`, plus `.env` loading and the base URL overrides.

use std::fs;

use commit_bird_core::Env;
use commit_bird_core::config::*;

fn env(pairs: &[(&str, &str)]) -> Env {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

fn keys(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn default_selects_openai_and_requires_the_shared_agent_key() {
    assert_eq!(
        read_agent_config(&env(&[])).unwrap(),
        AgentConfig {
            provider: AgentProviderKind::OpenAi,
            api_key: String::new(),
            model: "gpt-4.1-mini".into(),
            service_tier: None,
            base_url: DEFAULT_OPENAI_BASE_URL.into(),
        }
    );
    assert_eq!(
        missing_agent_keys(&env(&[])).unwrap(),
        keys(&["AGENT_API_KEY"])
    );
    assert_eq!(
        missing_agent_keys(&env(&[("AGENT_API_KEY", "key")])).unwrap(),
        keys(&[])
    );
    assert_eq!(
        missing_agent_keys(&env(&[
            ("OPENAI_API_KEY", "old-key"),
            ("CURSOR_API_KEY", "old-key")
        ]))
        .unwrap(),
        keys(&["AGENT_API_KEY"])
    );
}

#[test]
fn both_providers_use_agent_api_key_and_their_own_model_defaults() {
    for (provider, kind, model) in [
        ("openai", AgentProviderKind::OpenAi, "gpt-4.1-mini"),
        ("cursor", AgentProviderKind::Cursor, "composer-2.5"),
    ] {
        let upper = format!(" {} ", provider.to_uppercase());
        let base = env(&[("AGENT_PROVIDER", &upper), ("AGENT_API_KEY", " key ")]);
        let config = read_agent_config(&base).unwrap();
        assert_eq!(
            (
                config.provider,
                config.api_key.as_str(),
                config.model.as_str()
            ),
            (kind, "key", model)
        );
        assert_eq!(config.provider.as_str(), provider);
        assert_eq!(missing_agent_keys(&base).unwrap(), keys(&[]));
        let mut blank = base.clone();
        blank.insert("AGENT_API_KEY".into(), " ".into());
        assert_eq!(
            missing_agent_keys(&blank).unwrap(),
            keys(&["AGENT_API_KEY"])
        );
        let mut custom = base.clone();
        custom.insert("AGENT_MODEL".into(), " custom-model ".into());
        assert_eq!(read_agent_config(&custom).unwrap().model, "custom-model");
    }
}

/// Only in the Rust app.
#[test]
fn codex_needs_no_key_and_never_gets_a_paid_tier() {
    let base = env(&[("AGENT_PROVIDER", " Codex ")]);
    let config = read_agent_config(&base).unwrap();
    assert_eq!(
        (config.provider.as_str(), config.model.as_str()),
        ("codex", "")
    );
    assert_eq!(missing_agent_keys(&base).unwrap(), keys(&[]));
    for (model, used) in [
        ("cli-default", ""),
        ("gpt-6.2-sol-fast", ""),
        ("gpt-6.2-sol-ultrafast", ""),
        (" ", ""),
        ("gpt-6.2-sol", "gpt-6.2-sol"),
    ] {
        let config = read_agent_config(&env(&[("AGENT_PROVIDER", "codex"), ("AGENT_MODEL", model)])).unwrap();
        assert_eq!((config.model.as_str(), config.service_tier), (used, None), "{model}");
    }
    // Speech keeps its own provider and key.
    assert_eq!(
        missing_keys(&env(&[("AGENT_PROVIDER", "codex"), ("STT_PROVIDER", "groq")])).unwrap(),
        keys(&["STT_PROVIDER_API_KEY"])
    );
}

#[test]
fn claude_uses_the_cli_account_and_its_model() {
    let values = env(&[("AGENT_PROVIDER", "Claude"), ("AGENT_MODEL", "cli-default")]);
    let config = read_agent_config(&values).unwrap();
    assert_eq!(config.provider, AgentProviderKind::Claude);
    assert_eq!(config.provider.as_str(), "claude");
    assert_eq!(config.model, "");
    assert!(missing_agent_keys(&values).unwrap().is_empty());
}

#[test]
fn included_answers_need_no_key_and_name_no_model() {
    for model in ["cli-default", "gpt-6.2-sol", "gpt-6.2-sol-fast", " "] {
        let values = env(&[("AGENT_PROVIDER", " Included "), ("AGENT_MODEL", model)]);
        let config = read_agent_config(&values).unwrap();
        assert_eq!((config.provider.as_str(), config.model.as_str(), config.service_tier), ("included", "", None));
        assert!(missing_agent_keys(&values).unwrap().is_empty());
    }
}

#[test]
fn removed_and_unknown_providers_are_rejected() {
    for provider in ["openai-compatible", "typo"] {
        let error = read_agent_config(&env(&[("AGENT_PROVIDER", provider)])).unwrap_err();
        assert_eq!(
            error,
            format!("Unknown AGENT_PROVIDER \"{provider}\". Choose openai, cursor, codex, claude or included.")
        );
        assert!(missing_agent_keys(&env(&[("AGENT_PROVIDER", provider)])).is_err());
    }
}

#[test]
fn auto_selects_openai_with_the_stt_key_and_macos_without_it_independently_of_the_agent() {
    assert_eq!(
        pick_transcription_provider(&env(&[])).unwrap(),
        SttProvider::Macos
    );
    assert_eq!(
        pick_transcription_provider(&env(&[
            ("AGENT_API_KEY", "key"),
            ("AGENT_PROVIDER", "openai")
        ]))
        .unwrap(),
        SttProvider::Macos
    );
    assert_eq!(
        pick_transcription_provider(&env(&[("STT_PROVIDER_API_KEY", "key")])).unwrap(),
        SttProvider::OpenAi
    );
    assert_eq!(
        pick_transcription_provider(&env(&[("STT_PROVIDER_API_KEY", " ")])).unwrap(),
        SttProvider::Macos
    );
    assert_eq!(
        pick_transcription_provider(&env(&[
            ("OPENAI_API_KEY", "old-key"),
            ("GROQ_API_KEY", "old-key")
        ]))
        .unwrap(),
        SttProvider::Macos
    );
}

#[test]
fn explicit_selection_aliases_and_key_validation_share_one_configuration_resolver() {
    for provider in ["macos", "speech", "local"] {
        let upper = format!(" {} ", provider.to_uppercase());
        assert_eq!(
            read_transcription_config(&env(&[("STT_PROVIDER", &upper)])).unwrap(),
            TranscriptionConfig {
                provider: SttProvider::Macos,
                mode: TranscriptionMode::Live,
                api_key: String::new(),
                model: String::new(),
                url: String::new(),
            }
        );
        assert_eq!(
            missing_transcription_keys(&env(&[("STT_PROVIDER", provider)])).unwrap(),
            keys(&[])
        );
    }
    for (provider, kind, key, model) in [
        (
            "openai",
            SttProvider::OpenAi,
            "STT_PROVIDER_API_KEY",
            "gpt-4o-mini-transcribe",
        ),
        (
            "groq",
            SttProvider::Groq,
            "STT_PROVIDER_API_KEY",
            "whisper-large-v3-turbo",
        ),
    ] {
        let base = env(&[("STT_PROVIDER", provider), (key, " secret ")]);
        let config = read_transcription_config(&base).unwrap();
        assert_eq!(config.provider, kind);
        assert_eq!(config.provider.as_str(), provider);
        assert_eq!(config.api_key, "secret");
        assert_eq!(config.model, model);
        assert_eq!(config.mode, TranscriptionMode::Rotating);
        assert_eq!(config.mode.as_str(), "rotating");
        assert_eq!(missing_transcription_keys(&base).unwrap(), keys(&[]));
        assert_eq!(
            missing_transcription_keys(&env(&[("STT_PROVIDER", provider)])).unwrap(),
            keys(&[key])
        );
        assert_eq!(
            missing_transcription_keys(&env(&[
                ("STT_PROVIDER", provider),
                ("AGENT_API_KEY", "agent-key")
            ]))
            .unwrap(),
            keys(&[key])
        );
        assert_eq!(
            missing_transcription_keys(&env(&[("STT_PROVIDER", provider), (key, " ")])).unwrap(),
            keys(&[key])
        );
        let mut with_agent = base.clone();
        with_agent.extend(env(&[
            ("AGENT_PROVIDER", "cursor"),
            ("AGENT_API_KEY", "cursor-key"),
        ]));
        assert_eq!(
            read_transcription_config(&with_agent).unwrap().api_key,
            "secret"
        );
    }
    let error = read_transcription_config(&env(&[("STT_PROVIDER", "typo")])).unwrap_err();
    assert_eq!(
        error,
        "Unknown STT_PROVIDER \"typo\". Choose auto, macos, openai, groq, or included."
    );
}

#[test]
fn cloud_endpoints_default_to_the_real_apis_and_can_be_overridden() {
    let openai = read_transcription_config(&env(&[("STT_PROVIDER", "openai")])).unwrap();
    assert_eq!(openai.url, "https://api.openai.com/v1/audio/transcriptions");
    let groq = read_transcription_config(&env(&[("STT_PROVIDER", "groq")])).unwrap();
    assert_eq!(
        groq.url,
        "https://api.groq.com/openai/v1/audio/transcriptions"
    );
    assert_eq!(
        read_agent_config(&env(&[])).unwrap().base_url,
        "https://api.openai.com/v1"
    );

    let mock = env(&[
        (OPENAI_BASE_URL_KEY, " http://127.0.0.1:8787/v1/ "),
        (GROQ_BASE_URL_KEY, "http://127.0.0.1:8787/openai/v1"),
    ]);
    assert_eq!(
        read_agent_config(&mock).unwrap().base_url,
        "http://127.0.0.1:8787/v1"
    );
    let mut openai = mock.clone();
    openai.insert("STT_PROVIDER".into(), "openai".into());
    assert_eq!(
        read_transcription_config(&openai).unwrap().url,
        "http://127.0.0.1:8787/v1/audio/transcriptions"
    );
    let mut groq = mock.clone();
    groq.insert("STT_PROVIDER".into(), "groq".into());
    assert_eq!(
        read_transcription_config(&groq).unwrap().url,
        "http://127.0.0.1:8787/openai/v1/audio/transcriptions"
    );
    assert_eq!(
        openai_base_url(&env(&[(OPENAI_BASE_URL_KEY, "  ")])),
        DEFAULT_OPENAI_BASE_URL
    );
    assert_eq!(groq_base_url(&env(&[])), DEFAULT_GROQ_BASE_URL);
}

#[test]
fn missing_keys_combines_agent_and_transcription_keys_without_duplicates() {
    assert_eq!(missing_keys(&env(&[])).unwrap(), keys(&["AGENT_API_KEY"]));
    assert_eq!(
        missing_keys(&env(&[("STT_PROVIDER", "groq")])).unwrap(),
        keys(&["AGENT_API_KEY", "STT_PROVIDER_API_KEY"])
    );
    assert_eq!(
        missing_keys(&env(&[
            ("AGENT_API_KEY", "a"),
            ("STT_PROVIDER_API_KEY", "b")
        ]))
        .unwrap(),
        keys(&[])
    );
    assert!(missing_keys(&env(&[("STT_PROVIDER", "typo")])).is_err());
}

#[test]
fn dotenv_files_load_in_order_without_overriding_existing_keys() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.env");
    let second = dir.path().join("second.env");
    fs::write(
        &first,
        "AGENT_API_KEY=from-first\nAGENT_MODEL=ignored\n# comment\nexport STT_PROVIDER=\"groq\"\n",
    )
    .unwrap();
    fs::write(
        &second,
        "AGENT_API_KEY=from-second\nOUTPUT_LANGUAGE=pt-BR\n",
    )
    .unwrap();
    let mut target = env(&[("AGENT_MODEL", "")]);
    load_dotenv(
        &[
            dir.path().join("missing.env"),
            first,
            second,
            dir.path().to_path_buf(),
        ],
        &mut target,
    );
    assert_eq!(
        target,
        env(&[
            ("AGENT_API_KEY", "from-first"),
            ("AGENT_MODEL", ""),
            ("STT_PROVIDER", "groq"),
            ("OUTPUT_LANGUAGE", "pt-BR")
        ])
    );
    assert!(
        dotenv_candidates()
            .iter()
            .all(|path| path.ends_with(".env"))
    );
}
#[test]
fn included_uses_no_local_key_or_direct_provider_fallback() {
    let settings = env(&[("STT_PROVIDER", "included"), ("STT_PROVIDER_API_KEY","personal-marker")]);
    let cfg = read_transcription_config(&settings).unwrap();
    assert_eq!(cfg.provider, SttProvider::Included);
    assert!(cfg.api_key.is_empty() && cfg.model.is_empty() && cfg.url.is_empty());
    assert!(missing_transcription_keys(&env(&[("STT_PROVIDER","included")])).unwrap().is_empty());
}
