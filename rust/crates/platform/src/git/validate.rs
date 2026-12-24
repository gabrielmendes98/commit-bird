//! The only values that can reach the command line of git. Each can only be made by the checks
//! below, so the process starter never sees a free string and no value can be read as an
//! option, a range or another ref.

use std::path::{Component, Path, PathBuf};

use commit_bird_core::workbench::sessions::{is_commit, is_session_branch};

use super::error::GitError;

const BRANCH_MAX: usize = 200;
const PATH_MAX: usize = 1_000;

/// A branch name that git accepts (`git check-ref-format --branch`), without `refs/heads/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Branch(String);

impl Branch {
    pub(super) fn new(name: &str) -> Result<Self, GitError> {
        let part_ok = |part: &str| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock");
        let ok = name.len() <= BRANCH_MAX
            && name.split('/').all(part_ok)
            && !name.starts_with('-')
            && !name.ends_with('.')
            && name != "@"
            && name != "HEAD"
            && !name.contains("..")
            && !name.contains("@{")
            && !name.chars().any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c));
        if ok { Ok(Self(name.to_string())) } else { Err(GitError::BadName) }
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

/// A ticket branch. Only branches of this form may be pushed by the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SessionBranch(String);

impl SessionBranch {
    pub(super) fn new(name: &str) -> Result<Self, GitError> {
        if is_session_branch(name) { Ok(Self(name.to_string())) } else { Err(GitError::BadName) }
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

/// The branch of a local isolated session. A project or session label cannot be used as a ref.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ProjectBranch(String);

impl ProjectBranch {
    pub(super) fn new(id: &str) -> Result<Self, GitError> {
        if !commit_bird_core::workbench::is_id(id) { return Err(GitError::BadName); }
        Ok(Self(format!("commit-bird/session-{id}")))
    }
    pub(super) fn as_str(&self) -> &str { &self.0 }
}

/// A full commit id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Commit(String);

impl Commit {
    pub(super) fn new(id: &str) -> Result<Self, GitError> {
        if is_commit(id) { Ok(Self(id.to_string())) } else { Err(GitError::BadName) }
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

/// What can be looked up with `rev-parse`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Name {
    Head,
    /// `refs/heads/<branch>`
    Local(Branch),
    /// `refs/remotes/origin/<branch>`
    Origin(Branch),
}

impl Name {
    pub(super) fn text(&self) -> String {
        match self {
            Self::Head => "HEAD".into(),
            Self::Local(branch) => format!("refs/heads/{}", branch.as_str()),
            Self::Origin(branch) => format!("refs/remotes/origin/{}", branch.as_str()),
        }
    }
}

/// A full path for git: absolute, without `..`, control characters, and the `\\?\` form that
/// git does not understand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Folder(PathBuf);

impl Folder {
    pub(super) fn new(path: &Path) -> Result<Self, GitError> {
        let text = path.to_str().ok_or(GitError::BadName)?;
        let ok = path.is_absolute()
            && text.len() <= PATH_MAX
            && !text.starts_with("\\\\?\\")
            && !text.chars().any(char::is_control)
            && !path.components().any(|part| matches!(part, Component::ParentDir));
        if ok { Ok(Self(path.to_path_buf())) } else { Err(GitError::BadName) }
    }

    pub(super) fn as_path(&self) -> &Path {
        &self.0
    }
}

/// What a diff is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Range {
    /// `<from>..<to>`
    Commits { from: Commit, to: Commit },
    /// Everything in the folder that differs from the last commit, staged or not.
    Uncommitted,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branches() {
        for ok in ["main", "feature/login", "v1.2", "release-2026", "caf\u{e9}", "a/b/c", "x@y", "HEAD2", "dependabot/npm_and_yarn/x-1.0.0"] {
            assert!(Branch::new(ok).is_ok(), "{ok}");
        }
        for bad in [
            "", "-x", "--force", "a b", "a\tb", "a\nb", "a..b", "a~1", "a^", "a:b", "+a:b", "a?", "a*", "a[b", r"a\b", "/a", "a/", "a//b", ".a", "a/.b", "a.lock", "a.lock/b", "a.", "@", "a@{1}", "HEAD",
            &"x".repeat(201),
        ] {
            assert!(Branch::new(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn only_branches_of_the_app_can_be_made_or_pushed() {
        assert!(SessionBranch::new("ticket-12-speed-up").is_ok());
        for bad in ["main", "master", "develop", "ticket-12", "feature/x", "ticket-1-a:main", "+ticket-1-a", "--all", "--mirror", "refs/heads/main", "ticket-1-a/../main"] {
            assert!(SessionBranch::new(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn commits_are_full_ids() {
        assert!(Commit::new(&"a1".repeat(20)).is_ok() && Commit::new(&"0f".repeat(32)).is_ok());
        for bad in ["", "HEAD", "a1b2c3d", "--force", "main", &"A1".repeat(20), &"g1".repeat(20), &format!("{}^", "a1".repeat(20)), &format!("{}\n", "a1".repeat(20))] {
            assert!(Commit::new(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn folders_are_full_paths() {
        let temp = std::env::temp_dir();
        for ok in [temp.clone(), temp.join("a b"), temp.join("s\u{e3}o jo\u{e3}o"), temp.join("a'b&c;$(x)%PATH%")] {
            assert!(Folder::new(&ok).is_ok(), "{ok:?}");
        }
        for bad in [PathBuf::from("a"), PathBuf::from("--force"), PathBuf::new(), temp.join("..").join("x"), temp.join("a\nb"), temp.join("x".repeat(1_001))] {
            assert!(Folder::new(&bad).is_err(), "{bad:?}");
        }
        #[cfg(windows)]
        assert!(Folder::new(Path::new(r"\\?\C:\x")).is_err());
    }
}
