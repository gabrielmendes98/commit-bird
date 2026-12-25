//! What a started program is not told: the settings and keys of this app, and what describes
//! the terminal this app was started from.

use std::ffi::{OsStr, OsString};

/// How the names of the app's own variables begin. The keys of the person for other programs
/// (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GH_TOKEN` and the like) are theirs and stay.
const OWN: [&str; 4] = ["BIRD_", "COMMIT_BIRD_", "AGENT_", "STT_"];

/// Variables of the terminal or CLI this app was started from. They describe that one.
const OF_ANOTHER_TERMINAL: [&str; 9] = [
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "TERMINAL_EMULATOR",
    "WT_SESSION",
    "WT_PROFILE_ID",
    "ConEmuANSI",
    "NO_COLOR",
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
];

/// Whether a shell, a CLI or a review may have a variable of this name. Windows does not
/// tell upper from lower case in names, so this does not either there.
pub(crate) fn is_shared(name: &OsStr) -> bool {
    // A name that is no Unicode is compared as far as it can be read.
    let name = name.to_string_lossy();
    let same = |a: &str, b: &str| if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b };
    let own = OWN.iter().any(|start| name.get(..start.len()).is_some_and(|begin| same(begin, start)));
    !own && !OF_ANOTHER_TERMINAL.iter().any(|other| same(&name, other))
}

/// The names in the environment of this process that must not be passed on.
pub(crate) fn not_shared() -> Vec<OsString> {
    std::env::vars_os().map(|(name, _)| name).filter(|name| !is_shared(name)).collect()
}

/// Variables with which Codex finds its own folder and the certificates of a network.
const PLACES_OF_CODEX: [&str; 3] = ["CODEX_HOME", "CODEX_SQLITE_HOME", "CODEX_CA_CERTIFICATE"];

/// The names that would make Codex use a key, an account or a service other than the one the
/// person signed in to. An answer in a meeting must not be paid with an API key by surprise.
pub(crate) fn of_another_account() -> Vec<OsString> {
    std::env::vars_os().map(|(name, _)| name).filter(|name| names_another_account(name)).collect()
}

fn names_another_account(name: &OsStr) -> bool {
    let name = name.to_string_lossy().to_uppercase();
    (name.starts_with("OPENAI_") || name.starts_with("CODEX_")) && !PLACES_OF_CODEX.contains(&name.as_str())
}

/// The verifier and the coding terminal must see the same personal login.
pub(crate) fn alternate_auth(name: &OsStr) -> bool {
    let key = name.to_string_lossy().to_ascii_uppercase();
    matches!(key.as_str(), "BASH_ENV" | "ENV") || names_another_account(name) || key.starts_with("ANTHROPIC_") ||
        key.starts_with("CLAUDE_CODE_USE_") || key.starts_with("CLAUDE_CODE_OAUTH_") ||
        key == "CLAUDE_CODE_API_KEY_HELPER_TTL_MS"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meeting_uses_the_sign_in_of_codex_and_no_key() {
        for name in ["OPENAI_API_KEY", "OPENAI_BASE_URL", "openai_api_key", "CODEX_API_KEY", "CODEX_ACCESS_TOKEN", "CODEX_OSS_BASE_URL"] {
            assert!(names_another_account(OsStr::new(name)), "{name}");
        }
        for name in ["CODEX_HOME", "CODEX_CA_CERTIFICATE", "PATH", "HTTPS_PROXY", "MY_OPENAI_KEY", ""] {
            assert!(!names_another_account(OsStr::new(name)), "{name}");
        }
    }

    #[test]
    fn own_variables_stay_here_and_those_of_the_person_go_on() {
        for own in [
            "COMMIT_BIRD_DATA_DIR",
            "BIRD_SUPABASE_SECRET_KEY",
            "BIRD_DATABASE_URL",
            "BIRD_SPEECH_KEY",
            "AGENT_API_KEY",
            "STT_PROVIDER_API_KEY",
            "COMMIT_BIRD_RUN",
            "CLAUDECODE",
            "WT_SESSION",
        ] {
            assert!(!is_shared(OsStr::new(own)), "{own}");
            assert_eq!(is_shared(OsStr::new(&own.to_lowercase())), !cfg!(windows), "{own}");
        }
        for shared in [
            "PATH",
            "OPENAI_API_KEY",
            "GROQ_API_KEY",
            "ANTHROPIC_API_KEY",
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "FAKE_GH_STATE",
            "SSH_AGENT_PID",
            "MY_COMMIT_BIRD_X",
            "AGENT",
            "ação",
            "",
        ] {
            assert!(is_shared(OsStr::new(shared)), "{shared}");
        }
    }
}
