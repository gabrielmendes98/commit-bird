//! What can go wrong with the GitHub CLI, said for people. No value here ever holds a
//! token or an Authorization header: the free-text fields (`Restricted::message` and
//! `Refused::message`) pass through [`redact`].

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GhError {
    NotInstalled,
    NotSignedIn,
    /// GitHub no longer accepts the account's sign-in (HTTP 401).
    Expired,
    /// An organization restricts this sign-in (OAuth app restriction, SSO).
    Restricted { message: String },
    /// The account cannot see it (HTTP 403 without a restriction, or 404).
    NoAccess,
    /// HTTP 403 or 404 where GitHub's headers say that the sign-in lacks `admin:org`.
    MissingScope,
    /// GitHub understood the request and said no (HTTP 422 and the other 4xx): an answer, so
    /// nothing was changed.
    Refused { message: String },
    RateLimited { seconds: u64 },
    Unreachable,
    Unreadable,
    TimedOut,
    Cancelled,
}

impl GhError {
    /// For a write: GitHub gave no answer, so the change may have reached it. An answer that
    /// refused (no access, a missing scope, 422, rate limit, a restriction, an expired sign-in)
    /// means it did not.
    pub fn write_unknown(&self) -> bool {
        matches!(self, Self::Unreachable | Self::Unreadable | Self::TimedOut | Self::Cancelled)
    }

    /// One short sentence and, where it helps, the next step.
    pub fn message(&self) -> String {
        match self {
            Self::NotInstalled => {
                "The GitHub CLI is not installed. Install it from cli.github.com, then try again.".into()
            }
            Self::NotSignedIn => {
                "You are not signed in to GitHub. Run gh auth login in a terminal, then try again.".into()
            }
            Self::Expired => {
                "GitHub no longer accepts this sign-in. Run gh auth login again for this account.".into()
            }
            Self::Restricted { message } if message.is_empty() => {
                "An organization restricts this sign-in. Ask an owner to approve it, then try again.".into()
            }
            Self::Restricted { message } => format!(
                "An organization restricts this sign-in: {message} Ask an owner to approve it, then try again."
            ),
            Self::NoAccess => {
                "This account cannot see that. Check the name and your access.".into()
            }
            Self::MissingScope => {
                "The gh login of this account does not have the admin:org scope that GitHub asks for here.".into()
            }
            Self::Refused { message } if message.is_empty() => "GitHub refused this.".into(),
            Self::Refused { message } => {
                let dot = if message.ends_with(['.', '!', '?']) { "" } else { "." };
                format!("GitHub refused this: {message}{dot}")
            }
            Self::RateLimited { seconds } => {
                format!("GitHub asks to slow down. Try again in {seconds} seconds.")
            }
            Self::Unreachable => {
                "GitHub could not be reached. Check the connection and try again.".into()
            }
            Self::Unreadable => "GitHub's answer could not be read.".into(),
            Self::TimedOut => "GitHub did not answer in time. Try again.".into(),
            Self::Cancelled => "Cancelled.".into(),
        }
    }
}

impl fmt::Display for GhError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for GhError {}

const TOKEN_PREFIXES: [&str; 7] = ["gho_", "ghp_", "ghu_", "ghs_", "ghr_", "github_pat_", "ghe_"];
/// Longest text kept from GitHub in an error.
const MESSAGE_MAX: usize = 240;

/// `text` with every token-looking word, the `secrets` given, and anything after
/// `Authorization:`, `Bearer` or `token` replaced by `***`; control characters become
/// spaces and the result is cut to a short length.
pub fn redact(text: &str, secrets: &[&str]) -> String {
    let mut out = String::new();
    for line in text.lines() {
        // Everything from an Authorization: header to the end of the line goes.
        let line = match line.to_ascii_lowercase().find("authorization:") {
            Some(at) => format!("{}Authorization: ***", &line[..at]),
            None => line.to_string(),
        };
        let line = line.as_str();
        let mut hide_next = false;
        for word in line.split_whitespace() {
            let bare = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
            let is_secret = hide_next
                || TOKEN_PREFIXES.iter().any(|p| bare.starts_with(p))
                || secrets.iter().any(|s| !s.is_empty() && word.contains(s));
            hide_next = matches!(word.to_ascii_lowercase().as_str(), "bearer" | "token");
            out.push_str(if is_secret { "***" } else { word });
            out.push(' ');
        }
        out.push('\n');
    }
    let mut text: String = out
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    // Secrets that were split by punctuation inside a word are still removed.
    for secret in secrets.iter().filter(|s| !s.is_empty()) {
        text = text.replace(secret, "***");
    }
    if text.chars().count() > MESSAGE_MAX {
        text = text.chars().take(MESSAGE_MAX).collect::<String>() + "...";
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_error_has_one_short_sentence() {
        let all = [
            GhError::NotInstalled,
            GhError::NotSignedIn,
            GhError::Expired,
            GhError::Restricted { message: "SSO is required.".into() },
            GhError::Restricted { message: String::new() },
            GhError::NoAccess,
            GhError::MissingScope,
            GhError::Refused { message: "Validation Failed".into() },
            GhError::Refused { message: "Already a member.".into() },
            GhError::Refused { message: String::new() },
            GhError::RateLimited { seconds: 42 },
            GhError::Unreachable,
            GhError::Unreadable,
            GhError::TimedOut,
            GhError::Cancelled,
        ];
        // Only an answer that never came leaves a write in doubt.
        let unknown: Vec<&GhError> = all.iter().filter(|e| e.write_unknown()).collect();
        assert_eq!(unknown, [&GhError::Unreachable, &GhError::Unreadable, &GhError::TimedOut, &GhError::Cancelled]);
        for error in &all {
            let text = error.to_string();
            assert!(text.len() < 200 && text.ends_with('.') && !text.contains('\n'), "{text}");
        }
        assert_eq!(GhError::Refused { message: "Validation Failed".into() }.to_string(), "GitHub refused this: Validation Failed.");
        assert!(GhError::MissingScope.to_string().contains("admin:org"));
        assert!(GhError::NotInstalled.to_string().contains("cli.github.com"));
        assert!(GhError::NotSignedIn.to_string().contains("gh auth login"));
        assert!(GhError::Expired.to_string().contains("gh auth login"));
        assert!(GhError::RateLimited { seconds: 42 }.to_string().contains("42 seconds"));
        assert!(GhError::Restricted { message: "SSO is required.".into() }.to_string().contains("SSO is required."));
    }

    #[test]
    fn redact_removes_tokens_headers_and_known_secrets() {
        let text = "Bad token ghp_abcDEF123 and gho_xyz, Authorization: token secret1\nBearer s3cr3t then fine-secret-9 ok";
        let clean = redact(text, &["fine-secret-9"]);
        for leak in ["ghp_", "gho_", "secret1", "s3cr3t", "fine-secret-9", "Authorization: token"] {
            assert!(!clean.contains(leak), "{leak} in {clean}");
        }
        assert!(clean.contains("Bad") && clean.contains("ok"));
        let long = redact(&"word ".repeat(500), &[]);
        assert!(long.chars().count() <= MESSAGE_MAX + 3);
        assert_eq!(redact("a\u{7}b\tc", &[]), "a b c");
    }
}
