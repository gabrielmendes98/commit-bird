//! What can go wrong with git, said for people. No value here holds a token or the user and
//! password of an address: free text passes through [`clean`].

use std::fmt;

use crate::gh::redact;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitError {
    NotInstalled,
    TooOld { found: String },
    /// The folder is not there any more.
    NoFolder,
    NotARepository,
    /// Another user owns the folder (`safe.directory`).
    NotTrusted,
    /// There is no remote called `origin`.
    NoRemote,
    Unreachable,
    /// The remote did not accept the sign-in, or the account cannot see the repository.
    NoAccess,
    /// The remote, or for a push this PC, has no such branch.
    NoSuchBranch,
    BranchExists,
    FolderExists,
    /// A file of the repository does not fit into a Windows path in this folder.
    PathTooLong,
    /// The worktree has changes or files that would be lost.
    NotClean,
    /// The remote branch has commits that are not here.
    Behind,
    /// The pre-push hook of the repository said no.
    HookStopped { message: String },
    /// Git or the remote refused for another reason.
    Refused { message: String },
    /// A name, path or id that is not valid.
    BadName,
    TooLarge,
    Unreadable,
    TimedOut,
    Cancelled,
}

impl GitError {
    /// For a push: no answer came, so the branch may have reached the remote.
    pub fn push_unknown(&self) -> bool {
        matches!(self, Self::TimedOut | Self::Cancelled | Self::Unreachable | Self::Unreadable | Self::TooLarge)
    }

    /// One short sentence and, where it helps, the next step.
    pub fn message(&self) -> String {
        let text = match self {
            Self::NotInstalled => "Git is not installed. Install it from git-scm.com, then try again.",
            Self::TooOld { found } => return format!("Git {found} is too old. Install Git 2.30 or newer from git-scm.com."),
            Self::NoFolder => "The folder is not there any more.",
            Self::NotARepository => "The folder is not a Git repository.",
            Self::NotTrusted => "Git does not trust this folder, because another user owns it. Run git status there in a terminal to see how to allow it.",
            Self::NoRemote => "The repository has no remote called origin.",
            Self::Unreachable => "The remote could not be reached. Check the connection and try again.",
            Self::NoAccess => "The remote did not accept the sign-in. Check the account and its access.",
            Self::NoSuchBranch => "There is no such branch.",
            Self::BranchExists => "The branch exists already.",
            Self::FolderExists => "The folder exists already.",
            Self::PathTooLong => "Some file names of the repository are too long for this folder. Choose a shorter sessions folder in Settings.",
            Self::NotClean => "The folder has changes that are not committed.",
            Self::Behind => "The branch on the remote has commits that are not here. Nothing was pushed.",
            Self::HookStopped { message } if message.is_empty() => "The pre-push hook of the repository stopped the push.",
            Self::HookStopped { message } => return format!("The pre-push hook of the repository stopped the push: {}", sentence(message)),
            Self::Refused { message } if message.is_empty() => "Git refused this.",
            Self::Refused { message } => return format!("Git refused this: {}", sentence(message)),
            Self::BadName => "The branch, commit or folder is not valid.",
            Self::TooLarge => "Git's answer is too large to read.",
            Self::Unreadable => "Git's answer could not be read.",
            Self::TimedOut => "Git did not finish in time. An SSH key with a passphrase needs the SSH agent.",
            Self::Cancelled => "Cancelled.",
        };
        text.into()
    }
}

fn sentence(text: &str) -> String {
    let dot = if text.ends_with(['.', '!', '?']) { "" } else { "." };
    format!("{text}{dot}")
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for GitError {}

/// `text` with the user and password of every address (`https://user:secret@host`) replaced.
pub(super) fn hide_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + 3);
        out.push_str(before);
        // The user and password end at the last `@` before the path.
        let end = after.find(|c: char| c == '/' || c.is_whitespace() || matches!(c, '\'' | '"' | '<' | '>')).unwrap_or(after.len());
        let host = after[..end].rfind('@').map_or(0, |last| last + 1);
        if host > 0 {
            out.push_str("***@");
        }
        rest = &after[host..];
    }
    out.push_str(rest);
    out
}

/// Text of git, a hook or a remote for a message: one bounded plain line without credentials,
/// tokens and the `secrets` given.
pub(super) fn clean(text: &str, secrets: &[&str]) -> String {
    redact(&hide_credentials(text), secrets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_error_has_one_short_sentence() {
        let text = |message: &str| message.to_string();
        let all = [
            GitError::NotInstalled,
            GitError::TooOld { found: "2.17.1".into() },
            GitError::NoFolder,
            GitError::NotARepository,
            GitError::NotTrusted,
            GitError::NoRemote,
            GitError::Unreachable,
            GitError::NoAccess,
            GitError::NoSuchBranch,
            GitError::BranchExists,
            GitError::FolderExists,
            GitError::PathTooLong,
            GitError::NotClean,
            GitError::Behind,
            GitError::HookStopped { message: text("tests failed") },
            GitError::HookStopped { message: String::new() },
            GitError::Refused { message: text("Protected branch.") },
            GitError::Refused { message: String::new() },
            GitError::BadName,
            GitError::TooLarge,
            GitError::Unreadable,
            GitError::TimedOut,
            GitError::Cancelled,
        ];
        for error in &all {
            let text = error.to_string();
            assert!(text.len() < 200 && text.ends_with('.') && !text.contains("..") && !text.contains('\n'), "{text}");
        }
        let unknown: Vec<&GitError> = all.iter().filter(|e| e.push_unknown()).collect();
        assert_eq!(unknown, [&GitError::Unreachable, &GitError::TooLarge, &GitError::Unreadable, &GitError::TimedOut, &GitError::Cancelled]);
        assert_eq!(GitError::HookStopped { message: text("tests failed") }.to_string(), "The pre-push hook of the repository stopped the push: tests failed.");
    }

    #[test]
    fn addresses_lose_their_credentials() {
        for (text, expected) in [
            ("fatal: unable to access 'https://octo:hunter2@github.com/acme/api.git/': x", "fatal: unable to access 'https://***@github.com/acme/api.git/': x"),
            ("To https://hunter2@github.com/a/b", "To https://***@github.com/a/b"),
            ("https://a:p@ss@host/x and http://b:c@h2", "https://***@host/x and http://***@h2"),
            ("ssh://git@github.com/a/b", "ssh://***@github.com/a/b"),
            ("https://github.com/a@b/c", "https://github.com/a@b/c"),
            ("git@github.com:a/b.git", "git@github.com:a/b.git"),
            ("no address", "no address"),
            ("ends with ://", "ends with ://"),
            ("caf\u{e9}://\u{e9}:\u{e9}@\u{e9}/", "caf\u{e9}://***@\u{e9}/"),
        ] {
            assert_eq!(hide_credentials(text), expected);
        }
        let cleaned = clean("error: https://x:hunter2@github.com ghp_abc123\nremote: tok-9 is bad\u{7}", &["tok-9"]);
        for leak in ["hunter2", "ghp_abc123", "tok-9", "\n", "\u{7}"] {
            assert!(!cleaned.contains(leak), "{leak:?} in {cleaned}");
        }
    }
}
