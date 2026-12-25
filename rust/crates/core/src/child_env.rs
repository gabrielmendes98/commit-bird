//! Which inherited settings belong to the desktop, its service or the release
//! process. Compare names only. Never include a value in diagnostics.
use std::ffi::OsStr;

const APP_PREFIXES: [&str; 4] = ["BIRD_", "COMMIT_BIRD_", "AGENT_", "STT_"];

/// Excluded from terminals, CLI sessions, reviews, Git and GitHub commands.
/// On Windows names are case insensitive, even if supplied in mixed case.
pub fn private_setting(name: &OsStr) -> bool {
    let mut name = name.to_string_lossy();
    if cfg!(windows) {
        name.to_mut().make_ascii_uppercase();
    }
    let key = name.as_ref();
    APP_PREFIXES.iter().any(|prefix| key.starts_with(prefix))
        || matches!(
            key,
            "PGPASSWORD"
                | "SUPABASE_SERVICE_ROLE_KEY"
                | "SUPABASE_SECRET_KEY"
                | "STRIPE_SECRET_KEY"
                | "STRIPE_WEBHOOK_SECRET"
                | "RAILWAY_TOKEN"
                | "RAILWAY_API_TOKEN"
                | "CSC_LINK"
                | "CSC_KEY_PASSWORD"
                | "APPLE_APP_SPECIFIC_PASSWORD"
        )
}

/// Neither Git (including repository hooks) nor gh needs AI provider credentials.
/// The user's general interactive shell has a separate inheritance policy.
pub fn private_for_git(name: &OsStr) -> bool {
    private_setting(name)
        || matches!(
            name.to_string_lossy().to_ascii_uppercase().as_str(),
            "OPENAI_API_KEY"
                | "ANTHROPIC_API_KEY"
                | "ANTHROPIC_AUTH_TOKEN"
                | "GROQ_API_KEY"
                | "CURSOR_API_KEY"
                | "CODEX_API_KEY"
                | "CODEX_ACCESS_TOKEN"
                | "CLAUDE_CODE_OAUTH_TOKEN"
        )
}

/// Native speech, audio, permission and screenshot helpers start with an empty
/// environment. Their command lines and pipes supply per-request values.
#[cfg(any(target_os = "macos", test))]
pub fn native_environment() -> impl Iterator<Item = (&'static str, std::ffi::OsString)> {
    native_variables(std::env::var_os)
}

#[cfg(any(target_os = "macos", test))]
fn native_variables(
    lookup: impl Fn(&'static str) -> Option<std::ffi::OsString>,
) -> impl Iterator<Item = (&'static str, std::ffi::OsString)> {
    [
        "PATH",
        "HOME",
        "USER",
        "LOGNAME",
        "TMPDIR",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TZ",
        "__CF_USER_TEXT_ENCODING",
        "MEETING_AUDIO_LANGUAGE",
        "AUTO_ANSWER",
    ]
    .into_iter()
    .filter_map(move |key| Some((key, lookup(key)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_service_and_signing_settings_do_not_cross_child_boundaries() {
        for key in [
            "BIRD_DATABASE_URL",
            "BIRD_SUPABASE_SECRET_KEY",
            "BIRD_SPEECH_KEY",
            "COMMIT_BIRD_CERT_SHA1",
            "COMMIT_BIRD_SIGNING_IDENTITY",
            "COMMIT_BIRD_GH",
            "AGENT_API_KEY",
            "STT_PROVIDER_API_KEY",
            "STRIPE_SECRET_KEY",
            "STRIPE_WEBHOOK_SECRET",
            "RAILWAY_TOKEN",
            "PGPASSWORD",
            "CSC_KEY_PASSWORD",
        ] {
            assert!(private_setting(OsStr::new(key)), "{key}");
            assert!(private_for_git(OsStr::new(key)), "{key}");
            assert_eq!(private_setting(OsStr::new(&key.to_lowercase())), cfg!(windows));
        }
        for key in ["OPENAI_API_KEY", "ANTHROPIC_API_KEY", "GROQ_API_KEY", "CODEX_ACCESS_TOKEN", "CURSOR_API_KEY"] {
            assert!(!private_setting(OsStr::new(key)), "{key}");
            assert!(private_for_git(OsStr::new(key)), "{key}");
        }
        for key in ["PATH", "HOME", "GIT_SSH_COMMAND", "SSH_AUTH_SOCK", "MY_AGENT_API_KEY", "FAKE_GH_LOG"] {
            assert!(!private_for_git(OsStr::new(key)), "{key}");
        }
    }

    #[test]
    fn native_helpers_inherit_only_system_settings_and_capture_options() {
        let selected: Vec<_> = native_variables(|_| Some("synthetic".into())).map(|(key, _)| key).collect();
        assert!(selected.iter().all(|key| !private_for_git(OsStr::new(key))));
        for key in ["HOME", "TMPDIR", "MEETING_AUDIO_LANGUAGE", "AUTO_ANSWER"] {
            assert!(selected.contains(&key));
        }
        for key in ["AUDIO_SOURCE", "GH_TOKEN", "GITHUB_TOKEN", "SSH_AUTH_SOCK", "DYLD_INSERT_LIBRARIES", "UNRELATED"] {
            assert!(!selected.contains(&key));
        }
        assert_eq!(native_variables(|_| None).count(), 0);
    }
}
