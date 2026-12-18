//! What a started program is not told: the settings and keys of this app, and what describes
//! the terminal this app was started from.

use std::ffi::{OsStr, OsString};

/// How the names of the app's own variables begin. The keys of the person for other programs
/// (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GH_TOKEN` and the like) are theirs and stay.
const OWN: [&str; 4] = ["COPILOT_", "AGENT_", "STT_", "MEETING_COPILOT_"];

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_variables_stay_here_and_those_of_the_person_go_on() {
        for own in [
            "COPILOT_DATA_DIR",
            "AGENT_API_KEY",
            "STT_PROVIDER_API_KEY",
            "MEETING_COPILOT_RUN",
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
            "MY_COPILOT_X",
            "AGENT",
            "ação",
            "",
        ] {
            assert!(is_shared(OsStr::new(shared)), "{shared}");
        }
    }
}
