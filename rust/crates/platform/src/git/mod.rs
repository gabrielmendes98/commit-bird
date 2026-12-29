//! Git for the code sessions: worktrees for the repositories a ticket changes, what was done in
//! them, and the push of their branches. See `docs/CODE_PANEL.md`, "Ticket sessions and Git".
//!
//! Rules:
//! - `proc::run` is the only code here that starts a process, and it takes a [`proc::Command`]:
//!   an enum of the exact things the app does, each of validated values.
//! - Ticket sessions never change the original checkout. For a confirmed local session merge,
//!   the only update to the parent is a fast-forward to a verified commit. Diverged histories
//!   are combined in a disposable detached checkout. Cleanup only retires a generated session
//!   ref at its known merged commit. No force, reset, stash, push or fetch in this flow.
//! - Every call is an argument vector (no shell), has no window, no stdin, a timeout that ends
//!   the process and its children, an output limit, and can be cancelled.
//! - A token reaches only the environment of a fetch or a push. No error holds one, or the
//!   user and password of an address.

mod error;
mod origin;
pub use origin::GitHubOrigin;
mod parse;
mod parallel;
pub use parallel::{ParallelTree, ParallelReview};
mod proc;
mod session;
mod validate;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use crate::gh::Cancel;
pub use error::GitError;
pub use parse::{DraftLog, FileChange, LogEntry, Status, Worktree};
pub use session::{Closed, StartError, Started, TreeCheck, TreeState, TreeWork, check_close, check_plan, close_session, create_session, push_reviewed_tree, push_tree, tree_work};

use crate::gh::Token;
use proc::{Call, Command, Limits, RunError, SignIn};
use validate::{Branch, Commit, Folder, Name, Range, SessionBranch};

/// Time one read may take. The first look at a large repository can be slow.
pub const READ_TIMEOUT: Duration = Duration::from_secs(60);
/// Time a fetch may take.
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(180);
/// Time for adding or removing a worktree and for a push: a checkout can be large, and a
/// pre-push hook may run the tests of the repository.
pub const WORK_TIMEOUT: Duration = Duration::from_secs(900);
/// Most output of one call.
pub const DEFAULT_MAX_OUTPUT: usize = 4 * 1024 * 1024;
/// Most commits [`Git::log`] returns.
pub const LOG_MAX: u32 = 200;
/// The oldest git that has everything used here.
const OLDEST: (u32, u32) = (2, 30);

/// The GitHub account for a fetch or a push over https: the GitHub CLI and the token of the
/// account, as [`crate::gh::Gh::token`] gives it. SSH uses the key of the person instead.
#[derive(Debug)]
pub struct GitHubAccess {
    /// The program, see [`crate::gh::Gh::program`].
    pub gh: PathBuf,
    pub token: Token,
}

/// What a diff shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Changes {
    /// From one commit to another, by full id.
    Between { from: String, to: String },
    /// Everything git tracks that differs from the last commit, staged or not. New files that
    /// were not added yet are only in [`Git::status`].
    Uncommitted,
}

/// A diff as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patch {
    pub text: String,
    /// The diff is longer, and only its start is here.
    pub cut: bool,
}

#[derive(Clone, Debug)]
pub struct Git {
    program: PathBuf,
    timeout: Option<Duration>,
    max_output: usize,
    env: Vec<(OsString, OsString)>,
}

fn program_name() -> &'static str {
    if cfg!(windows) { "git.exe" } else { "git" }
}

fn default_dirs() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    return commit_bird_core::paths::macos_command_folders(None, std::env::var_os("HOME"));
    #[cfg(not(target_os = "macos"))]
    {
    if !cfg!(windows) {
        return ["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"].map(PathBuf::from).into();
    }
    [("ProgramFiles", "Git\\cmd"), ("ProgramFiles(x86)", "Git\\cmd"), ("LOCALAPPDATA", "Programs\\Git\\cmd")]
        .into_iter()
        .filter_map(|(variable, sub)| Some(PathBuf::from(std::env::var_os(variable)?).join(sub)))
        .collect()
    }
}

impl Git {
    pub fn new(program: PathBuf) -> Self {
        Self { program, timeout: None, max_output: DEFAULT_MAX_OUTPUT, env: Vec::new() }
    }

    /// The installed program: the first in `PATH`, else the default install folder. Nothing is
    /// started.
    pub fn find() -> Option<PathBuf> {
        Self::find_in(std::env::var_os("PATH"), default_dirs())
    }

    /// [`Git::find`] with the folders given.
    pub fn find_in(path: Option<OsString>, defaults: Vec<PathBuf>) -> Option<PathBuf> {
        let from_path = path.map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
        from_path.into_iter().chain(defaults).filter(|dir| dir.is_absolute()).map(|dir| dir.join(program_name())).find(|file| file.is_file())
    }

    /// One time limit for every call.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    pub fn with_max_output(mut self, bytes: usize) -> Self {
        self.max_output = bytes;
        self
    }

    /// For tests: `home` takes the place of the home folder and of all settings of git, so
    /// nothing of the person is read or used.
    pub fn isolated(mut self, home: &Path) -> Self {
        self.env = Self::isolation(home);
        self
    }

    fn isolation(home: &Path) -> Vec<(OsString, OsString)> {
        let mut env: Vec<(OsString, OsString)> = ["HOME", "USERPROFILE", "XDG_CONFIG_HOME"].map(|name| (name.into(), home.into())).into();
        env.push(("GIT_CONFIG_GLOBAL".into(), home.join("gitconfig").into()));
        env.push(("GIT_CONFIG_NOSYSTEM".into(), "1".into()));
        env
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    fn start(&self, command: &Command, folder: Option<&Path>, access: Option<&GitHubAccess>, cancel: &Cancel) -> Result<proc::Output, GitError> {
        let timeout = self.timeout.unwrap_or(match command {
            Command::Fetch { .. } => FETCH_TIMEOUT,
            command if command.is_read() => READ_TIMEOUT,
            _ => WORK_TIMEOUT,
        });
        let sign_in = access.map(|access| SignIn { gh: &access.gh, token: access.token.expose() });
        let limits = Limits { timeout, max_output: self.max_output };
        let call = Call { program: &self.program, command, folder, sign_in: sign_in.as_ref(), extra_env: &self.env, limits };
        proc::run(&call, cancel).map_err(|error| match error {
            RunError::NotInstalled => GitError::NotInstalled,
            RunError::NoFolder => GitError::NoFolder,
            RunError::NotARepository => GitError::NotARepository,
            RunError::TimedOut => GitError::TimedOut,
            RunError::Cancelled => GitError::Cancelled,
            RunError::TooLarge => GitError::TooLarge,
        })
    }

    /// Runs a command that has to succeed.
    fn call(&self, command: &Command, folder: &Path, access: Option<&GitHubAccess>, cancel: &Cancel) -> Result<proc::Output, GitError> {
        let output = self.start(command, Some(folder), access, cancel)?;
        if output.success {
            return Ok(output);
        }
        let secrets: Vec<&str> = access.iter().map(|access| access.token.expose()).collect();
        Err(match command {
            Command::Push { .. } => parse::push_error(&output.stdout, &output.stderr, &secrets),
            _ => parse::error(&output.stderr, &secrets),
        })
    }

    /// Runs a command that says "there is none" by failing without a word.
    fn look_up(&self, command: &Command, folder: &Path, cancel: &Cancel) -> Result<Option<Vec<u8>>, GitError> {
        let output = self.start(command, Some(folder), None, cancel)?;
        if output.success {
            Ok(Some(output.stdout))
        } else if output.stderr.trim_ascii().is_empty() {
            Ok(None)
        } else {
            Err(parse::error(&output.stderr, &[]))
        }
    }

    /// The version, such as `2.35.1.windows.2`. An old git is an error that says so.
    pub fn version(&self, cancel: &Cancel) -> Result<String, GitError> {
        let output = self.start(&Command::Version, None, None, cancel)?;
        let (found, major, minor) = parse::version(&output.stdout)?;
        if (major, minor) < OLDEST { Err(GitError::TooOld { found }) } else { Ok(found) }
    }

    /// The worktrees of a repository, its own checkout first.
    pub fn worktrees(&self, repository: &Path, cancel: &Cancel) -> Result<Vec<Worktree>, GitError> {
        Ok(parse::worktrees(&self.call(&Command::WorktreeList, repository, None, cancel)?.stdout))
    }

    /// Adds a worktree in `path` with the new branch `branch` (one of the form
    /// `ticket-<number>-<slug>`) at the commit `base`. The checkout of `repository` stays as it
    /// is.
    pub fn add_worktree(&self, repository: &Path, branch: &str, path: &Path, base: &str, cancel: &Cancel) -> Result<(), GitError> {
        let command = Command::WorktreeAdd { branch: SessionBranch::new(branch)?, path: Folder::new(path)?, base: Commit::new(base)? };
        self.call(&command, repository, None, cancel).map(|_| ())
    }

    /// Takes a worktree of `repository` away. Git refuses when it has changes or new files.
    /// Ignored files go with it. For a folder that is gone already this removes its entry.
    pub fn remove_worktree(&self, repository: &Path, path: &Path, cancel: &Cancel) -> Result<(), GitError> {
        self.call(&Command::WorktreeRemove { path: Folder::new(path)? }, repository, None, cancel).map(|_| ())
    }

    /// Reads one branch of `origin` into `refs/remotes/origin/<branch>`.
    pub fn fetch(&self, repository: &Path, branch: &str, access: Option<&GitHubAccess>, cancel: &Cancel) -> Result<(), GitError> {
        self.call(&Command::Fetch { branch: Branch::new(branch)? }, repository, access, cancel).map(|_| ())
    }

    /// The state of a repository or worktree. `ignored` also lists what git ignores.
    pub fn status(&self, folder: &Path, ignored: bool, cancel: &Cancel) -> Result<Status, GitError> {
        parse::status(&self.call(&Command::Status { ignored }, folder, None, cancel)?.stdout)
    }

    fn resolve(&self, folder: &Path, name: Name, cancel: &Cancel) -> Result<Option<String>, GitError> {
        self.look_up(&Command::Resolve { name }, folder, cancel)?.map(|stdout| parse::commit(&stdout)).transpose()
    }

    /// The commit that is checked out. `None` when there are no commits yet.
    pub fn head(&self, folder: &Path, cancel: &Cancel) -> Result<Option<String>, GitError> {
        self.resolve(folder, Name::Head, cancel)
    }

    /// The commit of a branch of this repository.
    pub fn local_branch(&self, folder: &Path, branch: &str, cancel: &Cancel) -> Result<Option<String>, GitError> {
        self.resolve(folder, Name::Local(Branch::new(branch)?), cancel)
    }

    /// The commit of a branch of `origin`, as last read.
    pub fn origin_branch(&self, folder: &Path, branch: &str, cancel: &Cancel) -> Result<Option<String>, GitError> {
        self.resolve(folder, Name::Origin(Branch::new(branch)?), cancel)
    }

    /// The default branch of `origin` as the clone remembers it. `None` in a repository that
    /// was not made by a clone.
    pub fn origin_default(&self, folder: &Path, cancel: &Cancel) -> Result<Option<String>, GitError> {
        let stdout = self.look_up(&Command::OriginHead, folder, cancel)?;
        let name = stdout.map(|stdout| String::from_utf8_lossy(&stdout).trim().to_string());
        Ok(name.and_then(|name| name.strip_prefix("refs/remotes/origin/").map(str::to_string)).filter(|name| Branch::new(name).is_ok()))
    }

    /// The last commit two commits have in common.
    pub fn merge_base(&self, folder: &Path, a: &str, b: &str, cancel: &Cancel) -> Result<Option<String>, GitError> {
        let command = Command::MergeBase { a: Commit::new(a)?, b: Commit::new(b)? };
        self.look_up(&command, folder, cancel)?.map(|stdout| parse::commit(&stdout)).transpose()
    }

    /// How many commits `to` has that `from` does not have.
    pub fn count(&self, folder: &Path, from: &str, to: &str, cancel: &Cancel) -> Result<u64, GitError> {
        let command = Command::Count { from: Commit::new(from)?, to: Commit::new(to)? };
        let output = self.call(&command, folder, None, cancel)?;
        String::from_utf8_lossy(&output.stdout).trim().parse().map_err(|_| GitError::Unreadable)
    }

    /// The commits `to` has and `from` does not have, newest first, at most [`LOG_MAX`].
    pub fn log(&self, folder: &Path, from: &str, to: &str, cancel: &Cancel) -> Result<Vec<LogEntry>, GitError> {
        let command = Command::Log { from: Commit::new(from)?, to: Commit::new(to)?, max: LOG_MAX };
        parse::log(&self.call(&command, folder, None, cancel)?.stdout)
    }

    /// Scan the most recent messages privately during draft preparation.
    /// Ordinary history and session reads still request only commit subjects.
    pub fn draft_log(&self, folder: &Path, from: &str, to: &str, cancel: &Cancel, inspect: impl FnMut(&str)) -> Result<DraftLog, GitError> {
        let command = Command::DraftLog { from: Commit::new(from)?, to: Commit::new(to)?, max: LOG_MAX + 1 };
        parse::draft_log(&self.call(&command, folder, None, cancel)?.stdout, LOG_MAX as usize, inspect)
    }

    /// The changed files with their line counts.
    pub fn files(&self, folder: &Path, changes: &Changes, cancel: &Cancel) -> Result<Vec<FileChange>, GitError> {
        let command = Command::Numstat { range: changes.range()? };
        parse::numstat(&self.call(&command, folder, None, cancel)?.stdout)
    }

    /// The changes as a patch. One longer than the output limit is cut, and says so.
    pub fn patch(&self, folder: &Path, changes: &Changes, cancel: &Cancel) -> Result<Patch, GitError> {
        let output = self.call(&Command::Patch { range: changes.range()? }, folder, None, cancel)?;
        Ok(Patch { text: String::from_utf8_lossy(&output.stdout).into_owned(), cut: output.cut })
    }

    /// Pushes one branch the app made to the branch of the same name on `origin`, and returns
    /// the commit that is there now. The pre-push hook of the repository runs. Nothing here
    /// tries again; see [`GitError::push_unknown`].
    pub fn push(&self, folder: &Path, branch: &str, access: Option<&GitHubAccess>, cancel: &Cancel) -> Result<String, GitError> {
        self.push_at(folder, branch, None, access, cancel)
    }

    fn push_at(&self, folder: &Path, branch: &str, expected: Option<&str>, access: Option<&GitHubAccess>, cancel: &Cancel) -> Result<String, GitError> {
        let target = SessionBranch::new(branch)?;
        let commit = self.local_branch(folder, branch, cancel)?.ok_or(GitError::NoSuchBranch)?;
        if expected.is_some_and(|head| head != commit) {
            return Err(GitError::Refused { message: "The commits changed. Reopen the draft to review them.".into() });
        }
        let command = Command::Push { branch: target, commit: Commit::new(&commit)? };
        self.call(&command, folder, access, cancel)?;
        // A clone that follows one branch only does not keep a copy of this one. It is needed to
        // know later that the work is safe on the remote. The push itself is done, so a problem
        // here is not one of the push.
        if self.origin_branch(folder, branch, cancel).ok().flatten().as_ref() != Some(&commit) {
            let _ = self.fetch(folder, branch, access, cancel);
        }
        Ok(commit)
    }
}

impl Changes {
    fn range(&self) -> Result<Range, GitError> {
        Ok(match self {
            Self::Between { from, to } => Range::Commits { from: Commit::new(from)?, to: Commit::new(to)? },
            Self::Uncommitted => Range::Uncommitted,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::proc::testing::Lab;
    use super::*;

    fn go() -> Cancel {
        Cancel::new()
    }

    const BRANCH: &str = "ticket-12-speed-up";

    #[test]
    fn find_looks_in_the_folders_without_starting_anything() {
        let lab = Lab::new();
        let (first, second) = (lab.root.join("a"), lab.root.join("b"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let path = std::env::join_paths([&first, &second]).unwrap();
        assert_eq!(Git::find_in(Some(path.clone()), vec![]), None);
        std::fs::write(second.join(program_name()), "not run").unwrap();
        assert_eq!(Git::find_in(Some(path), vec![]), Some(second.join(program_name())));
        assert_eq!(Git::find_in(None, vec![second.clone()]), Some(second.join(program_name())));
        assert_eq!(Git::find_in(Some(OsString::from(".")), vec![first]), None);
    }

    #[test]
    fn the_version_is_read_and_a_missing_git_is_said() {
        let lab = Lab::new();
        assert!(lab.git().version(&go()).unwrap().starts_with("2."));
        let missing = Git::new(lab.root.join("nothing.exe"));
        assert_eq!(missing.version(&go()), Err(GitError::NotInstalled));
        let cancel = Cancel::new();
        cancel.cancel();
        assert_eq!(lab.git().version(&cancel), Err(GitError::Cancelled));
    }

    #[test]
    fn a_worktree_is_added_listed_and_removed_without_touching_the_checkout() {
        let lab = Lab::new();
        let (git, work) = (lab.git(), lab.cloned("api", "main"));
        // A checkout in the middle of something: staged, changed, new and ignored files.
        lab.commit(&work, ".gitignore", ".env\n", "Ignore");
        std::fs::write(work.join("a.txt"), "changed\n").unwrap();
        std::fs::write(work.join("staged.txt"), "staged\n").unwrap();
        lab.run(&work, &["add", "staged.txt"]);
        std::fs::write(work.join("new \u{e9}.txt"), "new\n").unwrap();
        std::fs::write(work.join(".env"), "SECRET=1\n").unwrap();
        let before = lab.snapshot(&work);
        let base = git.origin_branch(&work, "main", &go()).unwrap().unwrap();
        let tree = lab.root.join("my sessions \u{e7}\u{e3}o").join("ticket-12-speed-up").join("api");
        git.add_worktree(&work, BRANCH, &tree, &base, &go()).unwrap();
        assert_eq!(lab.snapshot(&work), before);
        // The worktree starts at the base: nothing of the dirty checkout, no `.env`, no upstream.
        assert_eq!(std::fs::read_to_string(tree.join("a.txt")).unwrap(), "one\n");
        assert!(!tree.join(".env").exists() && !tree.join("staged.txt").exists());
        assert_eq!(lab.run(&tree, &["rev-parse", "--abbrev-ref", "HEAD"]), BRANCH);
        assert!(!lab.try_run(&tree, &["rev-parse", "--abbrev-ref", "@{upstream}"]).0);
        let status = git.status(&tree, true, &go()).unwrap();
        assert_eq!((status.branch.as_deref(), status.commit.as_deref(), status.is_clean()), (Some(BRANCH), Some(base.as_str()), true));
        let list = git.worktrees(&work, &go()).unwrap();
        assert_eq!(list.len(), 2);
        assert!(commit_bird_core::workbench::sessions::same_path(&list[1].path, &tree), "{:?}", list[1].path);
        assert_eq!(list[1].branch.as_deref(), Some(BRANCH));
        // The same branch or folder a second time.
        assert_eq!(git.add_worktree(&work, BRANCH, &lab.root.join("other"), &base, &go()), Err(GitError::BranchExists));
        assert_eq!(git.add_worktree(&work, "ticket-12-speed-up-2", &tree, &base, &go()), Err(GitError::FolderExists));
        // Git refuses to remove a folder with a new file in it.
        std::fs::write(tree.join("notes.txt"), "mine").unwrap();
        assert_eq!(git.remove_worktree(&work, &tree, &go()), Err(GitError::NotClean));
        assert!(tree.join("notes.txt").exists());
        std::fs::remove_file(tree.join("notes.txt")).unwrap();
        git.remove_worktree(&work, &tree, &go()).unwrap();
        assert!(!tree.exists());
        assert_eq!(git.worktrees(&work, &go()).unwrap().len(), 1);
        assert_eq!(lab.snapshot(&work), before);
        // The branch and its commits stay.
        assert_eq!(git.local_branch(&work, BRANCH, &go()).unwrap(), Some(base));
    }

    /// Windows allows 260 characters in a path. Git must not take `a..b` for a file there.
    #[test]
    fn commits_are_counted_in_a_long_folder() {
        let lab = Lab::new();
        let name = "w".repeat(195 - lab.root.to_string_lossy().chars().count());
        let (git, work) = (lab.git(), lab.repository(&name, "main"));
        let base = lab.run(&work, &["rev-parse", "HEAD"]);
        let head = lab.commit(&work, "b.txt", "two\n", "Second");
        assert!(work.to_string_lossy().chars().count() + format!("/{base}..{head}").len() > 260);
        assert_eq!(git.count(&work, &base, &head, &go()), Ok(1));
        assert_eq!(git.log(&work, &base, &head, &go()).unwrap().len(), 1);
    }

    #[test]
    fn only_the_draft_inspector_sees_a_commit_body() {
        let lab = Lab::new();
        let (git, work) = (lab.git(), lab.repository("draft", "main"));
        let base = lab.run(&work, &["rev-parse", "HEAD"]);
        let head = lab.commit(&work, "change.txt", "two\n", "Repair\n\nFixes #8\nPrivate detail");
        let mut found = false;
        let log = git.draft_log(&work, &base, &head, &go(), |message| found |= message.contains("Fixes #8")).unwrap();
        assert!(found && !log.truncated);
        assert_eq!(log.subjects, ["Repair"]);
        assert_eq!(git.log(&work, &base, &head, &go()).unwrap()[0].subject, "Repair");
    }

    #[test]
    fn names_and_heads_are_looked_up() {
        let lab = Lab::new();
        let (git, work) = (lab.git(), lab.cloned("api", "trunk"));
        let commit = lab.run(&work, &["rev-parse", "HEAD"]);
        assert_eq!(git.origin_default(&work, &go()).unwrap().as_deref(), Some("trunk"));
        assert_eq!(git.head(&work, &go()).unwrap(), Some(commit.clone()));
        assert_eq!(git.local_branch(&work, "trunk", &go()).unwrap(), Some(commit.clone()));
        assert_eq!(git.origin_branch(&work, "trunk", &go()).unwrap(), Some(commit));
        assert_eq!(git.local_branch(&work, "main", &go()), Ok(None));
        lab.run(&work, &["update-ref", "--no-deref", "-d", "refs/remotes/origin/HEAD"]);
        assert_eq!(git.origin_default(&work, &go()), Ok(None));
        let empty = lab.root.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        lab.run(&empty, &["init", "-q"]);
        assert_eq!(git.head(&empty, &go()), Ok(None));
        let status = git.status(&empty, false, &go()).unwrap();
        assert_eq!((status.commit, status.branch.as_deref()), (None, Some("main")));
        // A name that is not one never reaches git.
        for bad in ["--all", "a b", "main:x", "HEAD"] {
            assert_eq!(git.local_branch(&work, bad, &go()), Err(GitError::BadName), "{bad}");
            assert_eq!(git.fetch(&work, bad, None, &go()), Err(GitError::BadName), "{bad}");
        }
        assert_eq!(git.count(&work, "HEAD", "HEAD", &go()), Err(GitError::BadName));
        assert_eq!(git.head(&lab.root.join("gone"), &go()), Err(GitError::NoFolder));
        assert_eq!(git.head(&lab.root, &go()), Err(GitError::NotARepository));
    }

    #[test]
    fn a_fetch_reads_one_branch_and_nothing_else() {
        let lab = Lab::new();
        let (git, work) = (lab.git(), lab.cloned("api", "main"));
        let theirs = lab.someone_pushes("api", "main", "b.txt");
        lab.run(&lab.root.join("seeds").join("api"), &["tag", "v1"]);
        lab.run(&lab.root.join("seeds").join("api"), &["push", "-q", lab.remote_of("api").to_str().unwrap(), "v1", "HEAD:refs/heads/other"]);
        // Settings that would fetch more.
        lab.run(&work, &["config", "remote.origin.tagOpt", "--tags"]);
        lab.run(&work, &["config", "fetch.prune", "true"]);
        let before = lab.snapshot(&work);
        let local = git.local_branch(&work, "main", &go()).unwrap();
        git.fetch(&work, "main", None, &go()).unwrap();
        assert_eq!(git.origin_branch(&work, "main", &go()).unwrap(), Some(theirs));
        assert_eq!(git.local_branch(&work, "main", &go()).unwrap(), local);
        assert_eq!(git.origin_branch(&work, "other", &go()), Ok(None));
        assert_eq!((lab.run(&work, &["tag"]), lab.snapshot(&work)), (String::new(), before));
        assert!(!work.join(".git").join("FETCH_HEAD").exists());
        assert_eq!(git.fetch(&work, "nope", None, &go()), Err(GitError::NoSuchBranch));
        let alone = lab.repository("alone", "main");
        assert_eq!(git.fetch(&alone, "main", None, &go()), Err(GitError::NoRemote));
        std::fs::rename(lab.remote_of("api"), lab.root.join("moved.git")).unwrap();
        assert_eq!(git.fetch(&work, "main", None, &go()), Err(GitError::Unreachable));
    }

    /// A server on this PC that asks for a password: no window, no question, and no credentials
    /// of the address in the message.
    #[test]
    fn a_remote_that_wants_a_password_is_an_error_and_not_a_question() {
        use std::io::{Read as _, Write as _};
        let lab = Lab::new();
        let work = lab.repository("api", "main");
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in server.incoming() {
                let Ok(mut stream) = stream else { break };
                let _ = stream.read(&mut [0; 4096]);
                let _ = stream.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"x\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        lab.run(&work, &["remote", "add", "origin", &format!("http://octo:hunter2@{address}/api.git")]);
        let git = lab.git().with_timeout(Duration::from_secs(60));
        let error = git.fetch(&work, "main", None, &go()).unwrap_err();
        assert_eq!(error, GitError::NoAccess);
        lab.run(&work, &["remote", "set-url", "origin", &format!("http://{address}/api.git")]);
        assert_eq!(git.fetch(&work, "main", None, &go()).unwrap_err(), GitError::NoAccess);
    }

    #[test]
    fn what_was_done_is_counted_listed_and_shown() {
        let lab = Lab::new();
        // Settings of a person that change what git prints.
        lab.config("[diff]\n\tnoprefix = true\n\tmnemonicPrefix = true\n\texternal = false\n[color]\n\tui = always\n[log]\n\tshowSignature = true\n[status]\n\tshowUntrackedFiles = no\n\tshort = true\n[core]\n\tpager = nothing-like-this\n");
        let (git, work) = (lab.git(), lab.repository("api", "main"));
        let base = lab.run(&work, &["rev-parse", "HEAD"]);
        lab.commit(&work, "src/\u{e9} b.rs", "one\ntwo\n", "Add \"b\" \u{e9}");
        std::fs::write(work.join("logo.bin"), [0, 1, 2, 0]).unwrap();
        lab.run(&work, &["add", "logo.bin"]);
        lab.run(&work, &["mv", "a.txt", "moved.txt"]);
        lab.run(&work, &["commit", "-q", "-m", "Move"]);
        let head = git.head(&work, &go()).unwrap().unwrap();
        assert_eq!(git.count(&work, &base, &head, &go()), Ok(2));
        assert_eq!(git.merge_base(&work, &base, &head, &go()), Ok(Some(base.clone())));
        let log = git.log(&work, &base, &head, &go()).unwrap();
        let subjects: Vec<_> = log.iter().map(|e| (e.subject.as_str(), e.author.as_str(), e.time > 0)).collect();
        assert_eq!(subjects, [("Move", "Test", true), ("Add \"b\" \u{e9}", "Test", true)]);
        let between = Changes::Between { from: base.clone(), to: head.clone() };
        let files = git.files(&work, &between, &go()).unwrap();
        let shown: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.old_path.as_deref(), f.added, f.removed)).collect();
        assert_eq!(shown, [("logo.bin", None, None, None), ("moved.txt", Some("a.txt"), Some(0), Some(0)), ("src/\u{e9} b.rs", None, Some(2), Some(0))]);
        let patch = git.patch(&work, &between, &go()).unwrap();
        assert!(!patch.cut && patch.text.contains("+++ b/src/\u{e9} b.rs") && patch.text.contains("@@ -0,0 +1,2 @@") && !patch.text.contains('\u{1b}'), "{}", patch.text);
        // Not committed yet: staged and changed files are in the diff, a new one in the status.
        std::fs::write(work.join("moved.txt"), "two\n").unwrap();
        std::fs::write(work.join("staged.txt"), "s\n").unwrap();
        lab.run(&work, &["add", "staged.txt"]);
        std::fs::write(work.join("new.txt"), "n\n").unwrap();
        let files: Vec<_> = git.files(&work, &Changes::Uncommitted, &go()).unwrap().into_iter().map(|f| f.path).collect();
        assert_eq!(files, ["moved.txt", "staged.txt"]);
        let status = git.status(&work, false, &go()).unwrap();
        assert_eq!((status.changed, status.untracked), (vec!["moved.txt".to_string(), "staged.txt".into()], vec!["new.txt".to_string()]));
        // A long diff is cut and says so; a long answer that is useless when cut is an error.
        lab.commit(&work, "big.txt", &"line of text\n".repeat(50_000), "Big");
        let big = git.head(&work, &go()).unwrap().unwrap();
        let small = lab.git().with_max_output(10_000);
        let patch = small.patch(&work, &Changes::Between { from: head, to: big }, &go()).unwrap();
        assert!(patch.cut && patch.text.len() <= 10_000 && patch.text.starts_with("diff --git a/big.txt b/big.txt"));
        assert_eq!(lab.git().with_max_output(10).status(&work, false, &go()), Err(GitError::TooLarge));
        assert_eq!(git.count(&work, &"0".repeat(40), &base, &go()).unwrap_err().to_string().matches("Git refused this").count(), 1);
    }

    #[test]
    fn a_push_sends_one_branch_without_force_and_runs_the_hook() {
        let lab = Lab::new();
        let (git, work) = (lab.git(), lab.cloned("api", "main"));
        // Settings that would send more than the one branch.
        lab.config("[push]\n\tfollowTags = true\n\tdefault = matching\n\trecurseSubmodules = on-demand\n");
        let base = git.origin_branch(&work, "main", &go()).unwrap().unwrap();
        let tree = lab.root.join("s").join("api");
        git.add_worktree(&work, BRANCH, &tree, &base, &go()).unwrap();
        let first = lab.commit(&tree, "b.txt", "b\n", "B");
        lab.run(&tree, &["tag", "-a", "v1", "-m", "v1"]);
        lab.commit(&work, "local.txt", "x\n", "Only here");
        let log = lab.root.join("hook");
        lab.hook(&work, "pre-push", &format!("cat > '{}'", log.to_string_lossy().replace('\\', "/")));
        // A stale preview stops before the hook. The successful push gives
        // the hook the exact source commit and the destination branch.
        assert!(matches!(git.push_at(&tree, BRANCH, Some(&base), None, &go()), Err(GitError::Refused { .. })));
        assert!(!log.exists());
        assert_eq!(git.push_at(&tree, BRANCH, Some(&first), None, &go()), Ok(first.clone()));
        let remote = lab.remote_of("api");
        let refs = || lab.run(&remote, &["for-each-ref", "--format=%(refname) %(objectname)"]);
        assert_eq!(refs(), format!("refs/heads/main {base}\nrefs/heads/{BRANCH} {first}"));
        assert!(std::fs::read_to_string(&log).unwrap().starts_with(&format!("{first} {first} refs/heads/{BRANCH}")));
        assert_eq!(git.origin_branch(&work, BRANCH, &go()).unwrap(), Some(first.clone()));
        assert!(!lab.try_run(&tree, &["rev-parse", "--abbrev-ref", "@{upstream}"]).0, "the push wrote settings");
        // Again with nothing new is fine.
        assert_eq!(git.push(&tree, BRANCH, None, &go()), Ok(first.clone()));
        // Someone else pushed to the branch: refused, and the remote keeps their commit.
        let theirs = lab.someone_pushes_to_branch("api", BRANCH);
        lab.commit(&tree, "c.txt", "c\n", "C");
        assert_eq!(git.push(&tree, BRANCH, None, &go()), Err(GitError::Behind));
        assert!(refs().contains(&format!("refs/heads/{BRANCH} {theirs}")));
        // A rewritten branch is not forced either.
        lab.run(&tree, &["commit", "-q", "--amend", "-m", "Rewritten"]);
        assert_eq!(git.push(&tree, BRANCH, None, &go()), Err(GitError::Behind));
        // The hook can say no, and its words are shown without secrets.
        lab.hook(&work, "pre-push", "echo 'tests failed for https://u:hunter2@ci.example.com ghp_abc123' >&2\nexit 1");
        let GitError::HookStopped { message } = git.push(&tree, BRANCH, None, &go()).unwrap_err() else { panic!() };
        assert!(message.starts_with("tests failed") && !message.contains("hunter2") && !message.contains("ghp_abc123"), "{message}");
        // Only a branch of the app has a push.
        for bad in ["main", "refs/heads/main", "ticket-1-x:main", "+ticket-1-x"] {
            assert_eq!(git.push(&work, bad, None, &go()), Err(GitError::BadName), "{bad}");
        }
        assert_eq!(git.push(&work, "ticket-99-none", None, &go()), Err(GitError::NoSuchBranch));
    }

    #[test]
    fn a_push_from_a_clone_of_one_branch_is_remembered() {
        let lab = Lab::new();
        lab.cloned("api", "main");
        let remote = lab.remote_of("api");
        lab.run(&lab.root, &["clone", "-q", "--single-branch", remote.to_str().unwrap(), "single"]);
        let (git, work) = (lab.git(), lab.root.join("single"));
        let base = git.head(&work, &go()).unwrap().unwrap();
        let tree = lab.root.join("s").join("api");
        git.add_worktree(&work, BRANCH, &tree, &base, &go()).unwrap();
        let commit = lab.commit(&tree, "b.txt", "b\n", "B");
        git.push(&tree, BRANCH, None, &go()).unwrap();
        assert_eq!(git.origin_branch(&tree, BRANCH, &go()).unwrap(), Some(commit));
    }

    #[test]
    fn a_remote_that_refuses_is_told_in_its_words() {
        let lab = Lab::new();
        let (git, work) = (lab.git(), lab.cloned("api", "main"));
        let hook = lab.remote_of("api").join("hooks").join("pre-receive");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        lab.script(&hook, "echo 'error: GH013: Repository rule violations found.' >&2\nexit 1");
        let base = git.head(&work, &go()).unwrap().unwrap();
        let tree = lab.root.join("s").join("api");
        git.add_worktree(&work, BRANCH, &tree, &base, &go()).unwrap();
        let GitError::Refused { message } = git.push(&tree, BRANCH, None, &go()).unwrap_err() else { panic!() };
        assert!(message.starts_with("GH013: Repository rule violations found."), "{message}");
    }
}
