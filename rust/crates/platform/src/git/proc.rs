//! The one place that starts git. It accepts a [`Command`], an enum of exactly the things the
//! app does, each built from validated values. See parallel.rs for the review, merge
//! and compare-and-delete guards on isolated project sessions.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::validate::{Branch, Commit, Folder, Name, Range, SessionBranch, ProjectBranch};
use crate::gh::{CREATE_NO_WINDOW, Cancel};

/// `BELOW_NORMAL_PRIORITY_CLASS`: a large checkout must not slow the meeting down. The
/// programs git starts get it too.
const BELOW_NORMAL: u32 = 0x0000_4000;

/// The things that can be run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Command {
    /// `git --version`
    Version,
    /// `worktree list --porcelain`
    WorktreeList,
    ProjectAdd { branch: ProjectBranch, path: Folder, base: Commit },
    ProbeAdd { path: Folder, base: Commit },
    ProbeMerge { tip: Commit, preview: bool, branch: ProjectBranch },
    ProbeAbort,
    Conflicts,
    FastForward { tip: Commit },
    Retire { branch: ProjectBranch, merged: Commit },
    /// `worktree add --no-track -b <branch> <path> <base>`
    WorktreeAdd { branch: SessionBranch, path: Folder, base: Commit },
    /// `worktree remove <path>`: git refuses when the folder is not clean.
    WorktreeRemove { path: Folder },
    /// `fetch ... origin +refs/heads/<branch>:refs/remotes/origin/<branch>`
    Fetch { branch: Branch },
    /// `status --porcelain=v2 --branch -z`
    Status { ignored: bool },
    /// `rev-parse --verify --quiet <name>^{commit}`
    Resolve { name: Name },
    /// `rev-parse --verify --quiet --symbolic-full-name refs/remotes/origin/HEAD`
    OriginHead,
    /// Read the effective URLs, including URL rewrites, without connecting.
    OriginUrls { push: bool },
    /// `merge-base <a> <b>`
    MergeBase { a: Commit, b: Commit },
    /// `rev-list --count <from>..<to>`
    Count { from: Commit, to: Commit },
    /// `log` of `<from>..<to>`, newest first, in our format
    Log { from: Commit, to: Commit, max: u32 },
    /// Only for a draft. Inspect the message before dropping it.
    DraftLog { from: Commit, to: Commit, max: u32 },
    /// `diff --numstat -z`
    Numstat { range: Range },
    /// `diff` as a patch
    Patch { range: Range },
    /// Push the reviewed commit even if the branch moves while Git starts.
    Push { branch: SessionBranch, commit: Commit },
}

/// Hash, author, time and subject, each ended by a NUL (`-z` adds the last one).
const LOG_FORMAT: &str = "--format=%H%x00%an%x00%at%x00%s";

/// Options that keep the settings of the person from changing what a diff looks like, and from
/// starting another program for it.
const DIFF: [&str; 8] = [
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--find-renames",
    "--submodule=short",
    "--ignore-submodules=none",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];

impl Command {
    pub(super) fn args(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = Vec::new();
        let mut add = |list: &[&str]| args.extend(list.iter().map(OsString::from));
        if *self == Self::Version {
            add(&["--version"]);
            return args;
        }
        // The file watcher of a repository would be started as a program of its own.
        add(&["--no-pager", "-c", "core.fsmonitor=false"]);
        if self.is_read() {
            add(&["-c", "core.quotePath=false"]);
        }
        let range = |from: &Commit, to: &Commit| format!("{}..{}", from.as_str(), to.as_str());
        let of = |of: &Range| match of {
            Range::Commits { from, to } => range(from, to),
            Range::Uncommitted => "HEAD".to_string(),
        };
        match self {
            Self::Version => {}
            Self::WorktreeList => add(&["worktree", "list", "--porcelain"]),
            Self::ProjectAdd { branch, path, base } => {
                add(&["worktree", "add", "--no-track", "-b", branch.as_str()]);
                args.push(path.as_path().into());
                args.push(base.as_str().into());
            }
            Self::ProbeAdd { path, base } => {
                add(&["worktree", "add", "--detach"]);
                args.push(path.as_path().into());
                args.push(base.as_str().into());
            }
            Self::ProbeMerge { tip, preview, branch } => {
                add(&["merge", "--no-ff", "--no-edit", "--no-autostash", "--no-overwrite-ignore", "--no-stat"]);
                if *preview { add(&["--no-commit"]); }
                else { add(&["-m", &format!("Merge {}", branch.as_str())]); }
                add(&[tip.as_str()]);
            }
            Self::ProbeAbort => add(&["merge", "--abort"]),
            Self::Conflicts => add(&["diff", "--name-only", "--diff-filter=U", "-z", "--"]),
            Self::FastForward { tip } => add(&["merge", "--ff-only", "--no-edit", "--no-autostash", "--no-overwrite-ignore", "--no-stat", tip.as_str()]),
            Self::Retire { branch, merged } => add(&["update-ref", "-d", &format!("refs/heads/{}", branch.as_str()), merged.as_str()]),
            Self::WorktreeAdd { branch, path, base } => {
                add(&["worktree", "add", "--no-track", "-b", branch.as_str()]);
                args.push(path.as_path().into());
                args.push(base.as_str().into());
            }
            Self::WorktreeRemove { path } => {
                add(&["worktree", "remove"]);
                // When the folder is gone, with the one above it, git can only compare the text
                // of the path with the one it wrote down, which has `/`.
                let path = path.as_path().as_os_str();
                args.push(if cfg!(windows) { path.to_string_lossy().replace('\\', "/").into() } else { path.into() });
            }
            Self::Fetch { branch } => {
                let name = branch.as_str();
                add(&["fetch", "--no-tags", "--no-recurse-submodules", "--no-auto-maintenance", "--no-write-fetch-head", "origin"]);
                add(&[&format!("+refs/heads/{name}:refs/remotes/origin/{name}")]);
            }
            Self::Status { ignored } => {
                add(&["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=normal", "--ignore-submodules=none"]);
                add(&[if *ignored { "--ignored=traditional" } else { "--ignored=no" }]);
            }
            Self::Resolve { name } => add(&["rev-parse", "--verify", "--quiet", &format!("{}^{{commit}}", name.text())]),
            Self::OriginUrls { push } => {
                add(&["remote", "get-url"]);
                if *push { add(&["--push"]); }
                add(&["--all", "origin"]);
            }
            Self::OriginHead => add(&["rev-parse", "--verify", "--quiet", "--symbolic-full-name", "refs/remotes/origin/HEAD"]),
            Self::MergeBase { a, b } => add(&["merge-base", a.as_str(), b.as_str()]),
            // Without the `--` git looks for a file with the name `a..b` in the folder. In a long
            // folder that path is too long for Windows, and the command fails.
            Self::Count { from, to } => add(&["rev-list", "--count", &range(from, to), "--"]),
            Self::Log { from, to, max } | Self::DraftLog { from, to, max } => {
                let format = if matches!(self, Self::DraftLog { .. }) { "--format=%s%x00%B" } else { LOG_FORMAT };
                add(&["log", "-z", format, "--no-color", "--no-decorate", "--no-show-signature", "--encoding=UTF-8"]);
                add(&[&format!("--max-count={max}"), &range(from, to), "--"]);
            }
            Self::Numstat { range } => {
                add(&["diff", "--numstat", "-z"]);
                add(&DIFF);
                add(&[&of(range), "--"]);
            }
            Self::Patch { range } => {
                add(&["diff", "--patch", "--unified=3"]);
                add(&DIFF);
                add(&[&of(range), "--"]);
            }
            Self::Push { branch, commit } => {
                let name = branch.as_str();
                // The settings push.followTags and push.recurseSubmodules would send more.
                add(&["push", "--porcelain", "--no-follow-tags", "--recurse-submodules=no", "origin"]);
                add(&[&format!("{}:refs/heads/{name}", commit.as_str())]);
            }
        }
        args
    }

    /// Whether it only looks. Such a command takes no optional locks, so it never gets in the
    /// way of a git the person runs at the same time.
    pub(super) fn is_read(&self) -> bool {
        !matches!(self, Self::ProjectAdd { .. } | Self::ProbeAdd { .. } | Self::ProbeMerge { .. } | Self::ProbeAbort | Self::FastForward { .. } | Self::Retire { .. } | Self::WorktreeAdd { .. } | Self::WorktreeRemove { .. } | Self::Fetch { .. } | Self::Push { .. })
    }

    /// Whether it talks to the remote. Only then may the child get a token.
    fn is_remote(&self) -> bool {
        matches!(self, Self::Fetch { .. } | Self::Push { .. })
    }

    /// Whether the start of a long answer is useful on its own.
    fn may_be_cut(&self) -> bool {
        matches!(self, Self::Patch { .. })
    }
}

/// The sign-in for github.com: the GitHub CLI and the token of one account.
///
/// Git asks a credential helper for the user and password of an address. Ours is `gh auth
/// git-credential`, which answers with the token in `GH_TOKEN` when that is set, whatever
/// account is active in `gh`, so nothing is ever switched:
/// - `helperRun` takes `cfg.ActiveToken(host)` and, when its source ends in `_TOKEN`, the user
///   `x-access-token`; `store` and `erase` do nothing
///   (<https://github.com/cli/cli/blob/v2.62.0/pkg/cmd/auth/gitcredential/helper.go>);
/// - `ActiveToken` looks at the environment before the files and the keyring
///   (<https://github.com/cli/cli/blob/trunk/internal/config/config.go>), and for github.com
///   `tokenForHost` reads `GH_TOKEN` first
///   (<https://github.com/cli/go-gh/blob/trunk/pkg/auth/auth.go>);
/// - "takes precedence over previously stored credentials"
///   (<https://cli.github.com/manual/gh_help_environment>).
pub(super) struct SignIn<'a> {
    pub gh: &'a Path,
    pub token: &'a str,
}

/// The variable with the path of `gh`. The helper is a line for a shell, so the path never
/// becomes part of it.
const HELPER_PROGRAM: &str = "COMMIT_BIRD_GH";

/// Both settings are for https://github.com only: the empty one drops the helpers of the person
/// for this host and this call, the other one is ours. Other hosts and SSH keep what the person
/// has, and the token is offered to no other host.
const HELPER: [&str; 4] = [
    "-c",
    "credential.https://github.com.helper=",
    "-c",
    "credential.https://github.com.helper=!\"$COMMIT_BIRD_GH\" auth git-credential",
];

pub(super) struct Limits {
    pub timeout: Duration,
    pub max_output: usize,
}

#[derive(Debug)]
pub(super) struct Output {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub success: bool,
    /// The answer was longer than the limit, and only its start is here.
    pub cut: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum RunError {
    NotInstalled,
    NoFolder,
    NotARepository,
    TimedOut,
    Cancelled,
    TooLarge,
}

const STDERR_MAX: usize = 64 * 1024;
const POLL: Duration = Duration::from_millis(10);

/// Variables of git that belong to the setup of the person and stay. Every other `GIT_...`
/// would point git at another repository, add settings, or make it print what it sends.
const KEPT_GIT_ENV: [&str; 19] = [
    "GIT_ALLOW_PROTOCOL",
    "GIT_SSH",
    "GIT_SSH_COMMAND",
    "GIT_SSH_VARIANT",
    "GIT_EXEC_PATH",
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_SYSTEM",
    "GIT_CONFIG_NOSYSTEM",
    "GIT_PROXY_COMMAND",
    "GIT_PROXY_SSL_CAINFO",
    "GIT_SSL_CAINFO",
    "GIT_SSL_CAPATH",
    "GIT_SSL_CERT",
    "GIT_SSL_KEY",
    "GIT_SSL_NO_VERIFY",
    "GIT_AUTHOR_NAME",
    "GIT_AUTHOR_EMAIL",
    "GIT_COMMITTER_NAME",
    "GIT_COMMITTER_EMAIL",
];

/// Variables that would answer for another account, or make `gh` print a credential.
const GH_ENV: [&str; 8] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "GH_DEBUG",
    "GH_HOST",
    "GH_REPO",
    "GH_FORCE_TTY",
];

fn is_removed(name: &OsStr) -> bool {
    if commit_bird_core::child_env::private_for_git(name) {
        return true;
    }
    let name = name.to_string_lossy().to_uppercase();
    name.starts_with("GIT_") && !KEPT_GIT_ENV.contains(&name.as_str())
}

struct Pipe {
    data: Arc<Mutex<Vec<u8>>>,
    thread: JoinHandle<()>,
}

/// Reads `source` into a buffer of at most `limit` bytes. Past the limit it sets `exceeded`
/// and stops when `stop_at_limit`, else it keeps reading and drops the rest.
fn collect(mut source: impl Read + Send + 'static, limit: usize, stop_at_limit: bool, exceeded: Arc<AtomicBool>) -> Pipe {
    let data = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&data);
    let thread = std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        while let Ok(n) = source.read(&mut chunk) {
            let Ok(mut buffer) = sink.lock() else { break };
            let room = limit.saturating_sub(buffer.len());
            buffer.extend_from_slice(&chunk[..n.min(room)]);
            if n > room {
                exceeded.store(true, Ordering::SeqCst);
            }
            if n == 0 || (n > room && stop_at_limit) {
                break;
            }
        }
    });
    Pipe { data, thread }
}

impl Pipe {
    /// What was read, waiting a moment for the reader to finish.
    fn finish(self, wait: Duration) -> Vec<u8> {
        let deadline = Instant::now() + wait;
        while !self.thread.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.data.lock().map(|d| d.clone()).unwrap_or_default()
    }
}

/// One call of git.
pub(super) struct Call<'a> {
    pub program: &'a Path,
    pub command: &'a Command,
    /// The repository or worktree to work in. Only `Version` has none: without a folder git
    /// would use the one the app was started in.
    pub folder: Option<&'a Path>,
    pub sign_in: Option<&'a SignIn<'a>>,
    /// Set after everything else. For tests, see `Git::isolated`.
    pub extra_env: &'a [(OsString, OsString)],
    pub limits: Limits,
}

/// Starts git with the checked arguments of the command, waits for it and returns what it
/// wrote.
pub(super) fn run(call: &Call, cancel: &Cancel) -> Result<Output, RunError> {
    if cancel.is_cancelled() {
        return Err(RunError::Cancelled);
    }
    let command = call.command;
    let mut process = std::process::Command::new(call.program);
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::process::CommandExt;
        process.env("PATH", commit_bird_core::paths::macos_command_path());
        process.process_group(0);
    }
    for (name, _) in std::env::vars_os().filter(|(name, _)| is_removed(name)) {
        process.env_remove(name);
    }
    match call.folder {
        Some(folder) if !folder.is_dir() => return Err(RunError::NoFolder),
        // Without this git would look for a repository in the folders above.
        Some(folder) if std::fs::symlink_metadata(folder.join(".git")).is_err() => return Err(RunError::NotARepository),
        Some(folder) => {
            process.current_dir(folder);
            if let Some(parent) = folder.parent() {
                process.env("GIT_CEILING_DIRECTORIES", parent);
            }
        }
        None if *command == Command::Version => {}
        None => return Err(RunError::NoFolder),
    }
    process
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Nobody can answer a question: no terminal, no window of git, of SSH or of the Git
        // Credential Manager.
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_PAGER", "cat")
        // English, so that the messages can be understood (see `parse::error`).
        .env("LC_ALL", "en_US.UTF-8")
        .env("LANGUAGE", "en");
    if command.is_read() {
        process.env("GIT_OPTIONAL_LOCKS", "0");
    }
    // Local commands and hooks need no GitHub login. A remote without an
    // explicit app account can still use the person's own Git configuration.
    if !command.is_remote() || call.sign_in.is_some() {
        for name in GH_ENV {
            process.env_remove(name);
        }
    }
    if let (true, Some(sign_in)) = (command.is_remote(), call.sign_in) {
        process.env("GH_TOKEN", sign_in.token).env("GH_PROMPT_DISABLED", "1").env("GH_NO_UPDATE_NOTIFIER", "1").env(HELPER_PROGRAM, sign_in.gh);
        process.args(HELPER);
    }
    process.args(command.args());
    for (name, value) in call.extra_env {
        process.env(name, value);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        process.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL);
    }
    #[cfg(not(windows))]
    let _ = (CREATE_NO_WINDOW, BELOW_NORMAL);
    let mut child = process.spawn().map_err(|_| RunError::NotInstalled)?;
    #[cfg(windows)]
    let job = job::Job::around(&child);
    let exceeded = Arc::new(AtomicBool::new(false));
    let stdout = child.stdout.take().map(|s| collect(s, call.limits.max_output, true, Arc::clone(&exceeded)));
    let stderr = child.stderr.take().map(|s| collect(s, STDERR_MAX, false, Arc::new(AtomicBool::new(false))));
    let deadline = Instant::now() + call.limits.timeout;
    let kill = |child: &mut std::process::Child| {
        #[cfg(windows)]
        if let Some(job) = &job {
            job.kill();
        }
        #[cfg(target_os = "macos")]
        // The process was started as a separate group, so its helpers end with it.
        unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL); }
        let _ = child.kill();
        let _ = child.wait();
    };
    let wait = Duration::from_millis(500);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(_) => {
                kill(&mut child);
                return Err(RunError::TimedOut);
            }
        }
        let verdict = if cancel.is_cancelled() {
            Some(RunError::Cancelled)
        } else if exceeded.load(Ordering::SeqCst) {
            Some(RunError::TooLarge)
        } else if Instant::now() >= deadline {
            Some(RunError::TimedOut)
        } else {
            None
        };
        if let Some(error) = verdict {
            kill(&mut child);
            if error == RunError::TooLarge && command.may_be_cut() {
                let stdout = stdout.map(|p| p.finish(wait)).unwrap_or_default();
                return Ok(Output { stdout, stderr: Vec::new(), success: true, cut: true });
            }
            return Err(error);
        }
        std::thread::sleep(POLL);
    };
    // Whatever git or a hook left running is stopped with it.
    #[cfg(windows)]
    if let Some(job) = &job {
        job.kill();
    }
    #[cfg(target_os = "macos")]
    unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL); }
    let stdout = stdout.map(|p| p.finish(wait)).unwrap_or_default();
    let stderr = stderr.map(|p| p.finish(wait)).unwrap_or_default();
    let cut = exceeded.load(Ordering::SeqCst);
    if cut && !command.may_be_cut() {
        return Err(RunError::TooLarge);
    }
    Ok(Output { stdout, stderr, success: status.success() || cut, cut })
}

#[cfg(windows)]
mod job {
    //! A job object that ends the whole process tree with `kill` or when dropped.

    use std::os::windows::io::AsRawHandle;

    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows::core::PCWSTR;

    pub(super) struct Job(HANDLE);

    impl Job {
        /// `None` when the job cannot be made; the caller then only kills the child itself.
        pub(super) fn around(child: &std::process::Child) -> Option<Self> {
            // SAFETY: plain Win32 calls with handles owned here; the info struct is zeroed
            // and only its limit flag is set.
            unsafe {
                let handle = CreateJobObjectW(None, PCWSTR::null()).ok()?;
                let job = Self(handle);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const _,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
                .ok()?;
                AssignProcessToJobObject(handle, HANDLE(child.as_raw_handle())).ok()?;
                Some(job)
            }
        }

        pub(super) fn kill(&self) {
            // SAFETY: the handle is owned by `self`.
            unsafe {
                let _ = TerminateJobObject(self.0, 1);
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: closing the owned handle ends any process still in the job.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Repositories for the tests, in folders they made. Every git of a test runs in such a folder
/// with a home of its own: never the repositories, settings or credentials of the person,
/// never the network.
#[cfg(test)]
pub(super) mod testing {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU32;

    use crate::git::Git;

    /// A folder that is deleted at the end.
    pub(in crate::git) struct Lab {
        pub root: PathBuf,
    }

    static NEXT: AtomicU32 = AtomicU32::new(0);

    impl Lab {
        pub fn new() -> Self {
            let number = NEXT.fetch_add(1, Ordering::SeqCst);
            // A space and an accent in every path of every test.
            let root = std::env::temp_dir().join(format!("git lab \u{e9} {}-{number}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("home")).unwrap();
            let lab = Self { root };
            lab.config("[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n[core]\n\tautocrlf = false\n");
            lab
        }

        pub fn home(&self) -> PathBuf {
            self.root.join("home")
        }

        /// Adds to the only git settings the tests see.
        pub fn config(&self, text: &str) {
            let file = self.home().join("gitconfig");
            let old = std::fs::read_to_string(&file).unwrap_or_default();
            std::fs::write(file, old + text).unwrap();
        }

        pub fn program() -> PathBuf {
            Git::find().expect("these tests need git")
        }

        /// The code under test, with the home of this lab.
        pub fn git(&self) -> Git {
            Git::new(Self::program()).isolated(&self.home())
        }

        /// Runs any git command, to set things up and to look at them.
        pub fn try_run(&self, folder: &Path, args: &[&str]) -> (bool, String) {
            assert!(folder.starts_with(&self.root), "a test left its folder: {folder:?}");
            let mut process = std::process::Command::new(Self::program());
            for (name, _) in std::env::vars_os().filter(|(name, _)| name.to_string_lossy().to_uppercase().starts_with("GIT_")) {
                process.env_remove(name);
            }
            for (name, value) in Git::isolation(&self.home()) {
                process.env(name, value);
            }
            let output = process
                .args(args)
                .current_dir(folder)
                .env("GIT_CEILING_DIRECTORIES", &self.root)
                .env("GIT_TERMINAL_PROMPT", "0")
                .stdin(Stdio::null())
                .output()
                .unwrap();
            let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            (output.status.success(), text)
        }

        pub fn run(&self, folder: &Path, args: &[&str]) -> String {
            let (success, text) = self.try_run(folder, args);
            assert!(success, "git {args:?}: {text}");
            text.trim_end().to_string()
        }

        /// A repository with one commit on `branch` and nothing else.
        pub fn repository(&self, name: &str, branch: &str) -> PathBuf {
            let path = self.root.join(name);
            std::fs::create_dir_all(&path).unwrap();
            self.run(&path, &["init", "-q", "-b", branch]);
            self.commit(&path, "a.txt", "one\n", "First");
            path
        }

        /// A bare remote `<name>.git` whose default branch is `branch`, and a clone of it.
        pub fn cloned(&self, name: &str, branch: &str) -> PathBuf {
            let seed = self.repository(&format!("seeds/{name}"), branch);
            let remote = self.remote_of(name);
            self.run(&self.root, &["clone", "-q", "--bare", seed.to_str().unwrap(), remote.to_str().unwrap()]);
            let path = self.root.join("code").join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            self.run(&self.root, &["clone", "-q", remote.to_str().unwrap(), path.to_str().unwrap()]);
            path
        }

        pub fn remote_of(&self, name: &str) -> PathBuf {
            self.root.join("remotes").join(format!("{name}.git"))
        }

        /// A commit that someone else pushed to the remote of a clone.
        pub fn someone_pushes(&self, name: &str, branch: &str, file: &str) -> String {
            let seed = self.root.join("seeds").join(name);
            let commit = self.commit(&seed, file, "theirs\n", "Theirs");
            self.run(&seed, &["push", "-q", self.remote_of(name).to_str().unwrap(), &format!("HEAD:refs/heads/{branch}")]);
            commit
        }

        /// A commit that someone else pushed to a branch of the remote.
        pub fn someone_pushes_to_branch(&self, name: &str, branch: &str) -> String {
            let other = self.root.join(format!("other {name}"));
            self.run(&self.root, &["clone", "-q", "-b", branch, self.remote_of(name).to_str().unwrap(), other.to_str().unwrap()]);
            let commit = self.commit(&other, "other.txt", "theirs\n", "Theirs");
            self.run(&other, &["push", "-q", "origin", branch]);
            commit
        }

        pub fn commit(&self, folder: &Path, file: &str, text: &str, message: &str) -> String {
            std::fs::create_dir_all(folder.join(file).parent().unwrap()).unwrap();
            std::fs::write(folder.join(file), text).unwrap();
            self.run(folder, &["add", "--", file]);
            self.run(folder, &["commit", "-q", "-m", message]);
            self.run(folder, &["rev-parse", "HEAD"])
        }

        /// A hook of a repository, as a shell script.
        pub fn hook(&self, repository: &Path, name: &str, script: &str) {
            let file = repository.join(".git").join("hooks").join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            self.script(&file, script);
        }

        pub fn script(&self, file: &Path, script: &str) {
            std::fs::write(file, format!("#!/bin/sh\n{script}\n")).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }

        /// Everything about a checkout that must not change: HEAD, the branch, the index, the
        /// state of every file and the settings. How far the remote is ahead may change.
        pub fn snapshot(&self, folder: &Path) -> Vec<String> {
            let status = self.run(folder, &["--no-optional-locks", "status", "--porcelain=v2", "--branch", "--ignored"]);
            let status: Vec<&str> = status.lines().filter(|line| !line.starts_with("# branch.ab")).collect();
            let git = folder.join(".git");
            let read = |name: &str| format!("{:?}", std::fs::read(git.join(name)).unwrap_or_default());
            let files = std::fs::read_dir(folder).unwrap().flatten().filter(|e| e.path().is_file());
            let mut files: Vec<String> = files.map(|e| format!("{:?} {:?}", e.file_name(), std::fs::read(e.path()).unwrap())).collect();
            files.sort();
            vec![status.join("\n"), read("HEAD"), read("config"), read("index"), self.run(folder, &["stash", "list"]), files.join("\n")]
        }
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::Lab;
    use super::*;

    const A: &str = "3d621fe024b43b6eea1590248dd374be434b77d8";
    const B: &str = "066bb6e024b43b6eea1590248dd374be434b77d8";

    fn text(args: Vec<OsString>) -> Vec<String> {
        args.into_iter().map(|a| a.into_string().unwrap()).collect()
    }

    fn commit(id: &str) -> Commit {
        Commit::new(id).unwrap()
    }

    fn path() -> Folder {
        Folder::new(&std::env::temp_dir().join("s").join("api")).unwrap()
    }

    /// Every command. A new variant does not compile here until it is added, and the test
    /// below lists what it may run.
    fn every() -> Vec<Command> {
        let branch = || SessionBranch::new("ticket-12-speed-up").unwrap();
        let commits = || Range::Commits { from: commit(A), to: commit(B) };
        let project = || ProjectBranch::new("11111111-2222-4333-8444-555555555555").unwrap();
        let all = vec![
            Command::Version,
            Command::ProjectAdd { branch: project(), path: path(), base: commit(A) },
            Command::ProbeAdd { path: path(), base: commit(A) },
            Command::ProbeMerge { tip: commit(B), preview: true, branch: project() },
            Command::ProbeMerge { tip: commit(B), preview: false, branch: project() },
            Command::ProbeAbort, Command::Conflicts, Command::FastForward { tip: commit(B) },
            Command::Retire { branch: project(), merged: commit(B) },
            Command::WorktreeList,
            Command::WorktreeAdd { branch: branch(), path: path(), base: commit(A) },
            Command::WorktreeRemove { path: path() },
            Command::Fetch { branch: Branch::new("main").unwrap() },
            Command::Status { ignored: false },
            Command::Status { ignored: true },
            Command::Resolve { name: Name::Head },
            Command::Resolve { name: Name::Local(Branch::new("main").unwrap()) },
            Command::Resolve { name: Name::Origin(Branch::new("main").unwrap()) },
            Command::OriginHead,
            Command::OriginUrls { push: false },
            Command::OriginUrls { push: true },
            Command::MergeBase { a: commit(A), b: commit(B) },
            Command::Count { from: commit(A), to: commit(B) },
            Command::Log { from: commit(A), to: commit(B), max: 50 },
            Command::DraftLog { from: commit(A), to: commit(B), max: 51 },
            Command::Numstat { range: commits() },
            Command::Numstat { range: Range::Uncommitted },
            Command::Patch { range: commits() },
            Command::Patch { range: Range::Uncommitted },
            Command::Push { branch: branch(), commit: commit(A) },
        ];
        for command in &all {
            match command {
                Command::ProjectAdd { .. } | Command::ProbeAdd { .. } | Command::ProbeMerge { .. } | Command::ProbeAbort |
                Command::Conflicts | Command::FastForward { .. } | Command::Retire { .. } => {}
                Command::Version | Command::WorktreeList | Command::WorktreeAdd { .. } | Command::WorktreeRemove { .. } | Command::Fetch { .. } => {}
                Command::Status { .. } | Command::Resolve { .. } | Command::OriginHead | Command::OriginUrls { .. } | Command::MergeBase { .. } | Command::Count { .. } => {}
                Command::Log { .. } | Command::DraftLog { .. } | Command::Numstat { .. } | Command::Patch { .. } | Command::Push { .. } => {}
            }
        }
        all
    }

    /// The complete list of argument vectors that can be produced. A change here is a change
    /// to what the app may do with a repository.
    #[test]
    fn the_exact_argument_shapes() {
        let change = "--no-pager -c core.fsmonitor=false";
        let read = "--no-pager -c core.fsmonitor=false -c core.quotePath=false";
        let diff = "--no-ext-diff --no-textconv --no-color --find-renames --submodule=short --ignore-submodules=none --src-prefix=a/ --dst-prefix=b/";
        let folder = path().as_path().to_string_lossy().into_owned();
        let expected = [
            "--version".to_string(),
            format!("{change} worktree add --no-track -b commit-bird/session-11111111-2222-4333-8444-555555555555 {folder} {A}"),
            format!("{change} worktree add --detach {folder} {A}"),
            format!("{change} merge --no-ff --no-edit --no-autostash --no-overwrite-ignore --no-stat --no-commit {B}"),
            format!("{change} merge --no-ff --no-edit --no-autostash --no-overwrite-ignore --no-stat -m Merge commit-bird/session-11111111-2222-4333-8444-555555555555 {B}"),
            format!("{change} merge --abort"),
            format!("{read} diff --name-only --diff-filter=U -z --"),
            format!("{change} merge --ff-only --no-edit --no-autostash --no-overwrite-ignore --no-stat {B}"),
            format!("{change} update-ref -d refs/heads/commit-bird/session-11111111-2222-4333-8444-555555555555 {B}"),
            format!("{read} worktree list --porcelain"),
            format!("{change} worktree add --no-track -b ticket-12-speed-up {folder} {A}"),
            format!("{change} worktree remove {}", if cfg!(windows) { folder.replace('\\', "/") } else { folder.clone() }),
            format!("{change} fetch --no-tags --no-recurse-submodules --no-auto-maintenance --no-write-fetch-head origin +refs/heads/main:refs/remotes/origin/main"),
            format!("{read} status --porcelain=v2 --branch -z --untracked-files=normal --ignore-submodules=none --ignored=no"),
            format!("{read} status --porcelain=v2 --branch -z --untracked-files=normal --ignore-submodules=none --ignored=traditional"),
            format!("{read} rev-parse --verify --quiet HEAD^{{commit}}"),
            format!("{read} rev-parse --verify --quiet refs/heads/main^{{commit}}"),
            format!("{read} rev-parse --verify --quiet refs/remotes/origin/main^{{commit}}"),
            format!("{read} rev-parse --verify --quiet --symbolic-full-name refs/remotes/origin/HEAD"),
            format!("{read} remote get-url --all origin"),
            format!("{read} remote get-url --push --all origin"),
            format!("{read} merge-base {A} {B}"),
            format!("{read} rev-list --count {A}..{B} --"),
            format!("{read} log -z --format=%H%x00%an%x00%at%x00%s --no-color --no-decorate --no-show-signature --encoding=UTF-8 --max-count=50 {A}..{B} --"),
            format!("{read} log -z --format=%s%x00%B --no-color --no-decorate --no-show-signature --encoding=UTF-8 --max-count=51 {A}..{B} --"),
            format!("{read} diff --numstat -z {diff} {A}..{B} --"),
            format!("{read} diff --numstat -z {diff} HEAD --"),
            format!("{read} diff --patch --unified=3 {diff} {A}..{B} --"),
            format!("{read} diff --patch --unified=3 {diff} HEAD --"),
            format!("{change} push --porcelain --no-follow-tags --recurse-submodules=no origin {A}:refs/heads/ticket-12-speed-up"),
        ];
        let shapes: Vec<String> = every().iter().map(|c| text(c.args()).join(" ")).collect();
        assert_eq!(shapes, expected);
        assert_eq!(
            HELPER,
            ["-c", "credential.https://github.com.helper=", "-c", "credential.https://github.com.helper=!\"$COMMIT_BIRD_GH\" auth git-credential"]
        );
        assert!(HELPER[3].contains(HELPER_PROGRAM));
    }

    #[test]
    fn nothing_that_loses_work_can_be_run() {
        let verbs: Vec<String> = every()
            .iter()
            .filter_map(|c| {
                let args = text(c.args());
                let mut rest = args.iter().peekable();
                while let Some(arg) = rest.next() {
                    match arg.as_str() {
                        "-c" => drop(rest.next()),
                        "--no-pager" | "--version" => {}
                        verb => return Some(verb.to_string()),
                    }
                }
                None
            })
            .collect();
        let allowed = ["worktree", "merge", "update-ref", "fetch", "status", "rev-parse", "merge-base", "rev-list", "log", "diff", "push", "remote"];
        assert!(verbs.iter().all(|verb| allowed.contains(&verb.as_str())), "{verbs:?}");
        for command in every() {
            for arg in text(command.args()) {
                for bad in ["--force", "-f", "-B", "-D", "-d", "--no-verify", "--mirror", "--all", "--delete", "--prune", "--tags", "--set-upstream", "-u", "--hard", "--detach", "--follow-tags"] {
                    if arg == "--detach" && matches!(command, Command::ProbeAdd { .. }) { continue; }
                    if arg == "--all" && matches!(command, Command::OriginUrls { .. }) { continue; }
                    if arg == "-d" && matches!(command, Command::Retire { .. }) { continue; }
                    assert_ne!(arg, bad);
                }
                // A `+` (force) is only in the copy of a remote branch that a fetch updates.
                assert!(!arg.starts_with('+') || matches!(command, Command::Fetch { .. }), "{arg}");
                assert!(!arg.starts_with(':'), "{arg}");
            }
        }
        let remote: Vec<Command> = every().into_iter().filter(Command::is_remote).collect();
        assert!(matches!(remote.as_slice(), [Command::Fetch { .. }, Command::Push { .. }]));
        let code = include_str!("proc.rs").split("#[cfg(test)]").next().unwrap();
        assert_eq!((code.matches("process::Command::new(").count(), code.matches(".spawn()").count()), (1, 1));
        assert_eq!(code.matches("\"remote\"").count(), 1);
        assert_eq!(code.matches("[\"remote\", \"get-url\"]").count(), 1);
        for word in ["\"checkout\"", "\"switch\"", "\"reset\"", "\"clean\"", "\"stash\"", "\"commit\"", "\"rebase\"", "\"branch\"", "\"config\"", "\"gc\"", "\"prune\"", "\"pull\"", "\"restore\"", "\"rm\"", "\"tag\"", "\"symbolic-ref\"", "--force", "--no-verify"] {
            assert!(!code.contains(word), "proc.rs spells {word}");
        }
    }

    #[test]
    fn the_environment_of_another_git_does_not_reach_ours() {
        for name in ["BIRD_DATABASE_URL", "COMMIT_BIRD_GH", "OPENAI_API_KEY", "STT_PROVIDER_API_KEY", "AGENT_API_KEY", "CSC_KEY_PASSWORD"] {
            assert!(is_removed(OsStr::new(name)), "{name}");
        }
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_CONFIG_COUNT", "GIT_CONFIG_PARAMETERS", "GIT_TRACE", "GIT_TRACE_CURL", "GIT_CURL_VERBOSE", "GIT_NAMESPACE", "git_dir", "GIT_ASKPASS"] {
            assert!(is_removed(OsStr::new(name)), "{name}");
        }
        for name in ["GIT_SSH_COMMAND", "GIT_CONFIG_GLOBAL", "PATH", "HOME", "GITHUB_TOKEN", "SSH_AUTH_SOCK"] {
            assert!(!is_removed(OsStr::new(name)), "{name}");
        }
    }

    fn limits(seconds: u64) -> Limits {
        Limits { timeout: Duration::from_secs(seconds), max_output: 1024 * 1024 }
    }

    #[test]
    fn a_call_needs_its_own_folder() {
        let lab = Lab::new();
        let program = Lab::program();
        let env = crate::git::Git::isolation(&lab.home());
        let call = |command: &Command, folder: Option<&Path>| {
            run(&Call { program: &program, command, folder, sign_in: None, extra_env: &env, limits: limits(30) }, &Cancel::new())
        };
        let status = Command::Status { ignored: false };
        assert_eq!(call(&status, None).unwrap_err(), RunError::NoFolder);
        assert_eq!(call(&status, Some(&lab.root.join("gone"))).unwrap_err(), RunError::NoFolder);
        assert!(call(&Command::Version, None).unwrap().success);
        // A folder inside a repository is not a repository: git must not walk up.
        let outer = lab.repository("outer", "main");
        std::fs::create_dir_all(outer.join("inner")).unwrap();
        assert_eq!(call(&status, Some(&outer.join("inner"))).unwrap_err(), RunError::NotARepository);
        // Not even when there is something called .git that git cannot use.
        std::fs::create_dir_all(outer.join("inner").join(".git")).unwrap();
        let output = call(&status, Some(&outer.join("inner"))).unwrap();
        assert!(!output.success && String::from_utf8_lossy(&output.stderr).contains("not a git repository"), "{output:?}");
        let missing = lab.root.join("no-git.exe");
        let call = Call { program: &missing, command: &status, folder: Some(&outer), sign_in: None, extra_env: &env, limits: limits(30) };
        assert_eq!(run(&call, &Cancel::new()).unwrap_err(), RunError::NotInstalled);
    }

    /// The fake `gh` writes down what it was asked and whether `GH_TOKEN` was set (never its
    /// value), and answers like `gh auth git-credential`. Its folder has a space, an accent
    /// and a quote. Git itself says which password it would use.
    #[test]
    fn the_helper_is_gh_with_the_token_of_the_account_and_only_for_github() {
        let lab = Lab::new();
        let folder = lab.root.join("it's gh \u{e9} $HOME");
        std::fs::create_dir_all(&folder).unwrap();
        let gh = folder.join("gh");
        lab.script(
            &gh,
            "echo \"$* token=${GH_TOKEN:+set}\" >> \"$(dirname \"$0\")/log\"\n[ \"$3\" = get ] && printf 'username=x-access-token\\npassword=%s\\n' \"$GH_TOKEN\"",
        );
        lab.config("[credential]\n\thelper = \"!f() { echo username=person; echo password=from-the-person; }; f\"\n");
        let fill = |host: &str, sign_in: bool| {
            use std::io::Write as _;
            let mut process = std::process::Command::new(Lab::program());
            for (name, value) in crate::git::Git::isolation(&lab.home()) {
                process.env(name, value);
            }
            if sign_in {
                process.args(HELPER).env("GH_TOKEN", "gho_chosen").env(HELPER_PROGRAM, &gh);
            }
            let mut child = process
                .args(["credential", "fill"])
                .current_dir(&lab.root)
                .env("GIT_CEILING_DIRECTORIES", &lab.root)
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("GIT_ASKPASS", "")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(format!("protocol=https\nhost={host}\n\n").as_bytes()).unwrap();
            let output = child.wait_with_output().unwrap();
            String::from_utf8_lossy(&output.stdout).into_owned()
        };
        let github = fill("github.com", true);
        assert!(github.contains("username=x-access-token") && github.contains("password=gho_chosen") && !github.contains("from-the-person"), "{github}");
        assert_eq!(std::fs::read_to_string(folder.join("log")).unwrap(), "auth git-credential get token=set\n");
        // Another host, and github.com without an account, keep the helper of the person.
        for (host, sign_in) in [("git.example.com", true), ("github.com.example.com", true), ("github.com", false)] {
            let other = fill(host, sign_in);
            assert!(other.contains("password=from-the-person") && !other.contains("gho_chosen"), "{host}: {other}");
        }
        assert_eq!(std::fs::read_to_string(folder.join("log")).unwrap().lines().count(), 1);
    }

    /// The token is in the environment of a fetch or a push, and of nothing else.
    #[test]
    fn the_token_reaches_only_calls_to_the_remote() {
        // Seed only this test's process. Parallel tests keep their own environment.
        const SEED: &str = "CB_TEST_GIT_PRIVATE_SETTINGS";
        if std::env::var_os(SEED).is_none() {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                child.creation_flags(CREATE_NO_WINDOW);
            }
            for key in [
                "GH_TOKEN", "GITHUB_TOKEN", "COMMIT_BIRD_GH", "BIRD_DATABASE_URL", "AGENT_API_KEY",
                "STT_PROVIDER_API_KEY", "OPENAI_API_KEY", "PGPASSWORD", "CSC_KEY_PASSWORD", "RAILWAY_TOKEN",
            ] {
                child.env(key, "synthetic");
            }
            let output = child
                .args(["--exact", "git::proc::tests::the_token_reaches_only_calls_to_the_remote", "--test-threads=1"])
                .env(SEED, "1")
                .output()
                .unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
            return;
        }
        let lab = Lab::new();
        let work = lab.cloned("api", "main");
        let log = lab.root.join("seen");
        // Record only which synthetic login was selected. Even when this fails,
        // no actual inherited credential value should end up on disk.
        let seen = |text: &str| format!(
            r#"case "$GH_TOKEN" in
  "") login=none ;;
  gho_chosen) login=chosen ;;
  *) login=unexpected ;;
esac
if [ -n "${{BIRD_DATABASE_URL}}${{AGENT_API_KEY}}${{STT_PROVIDER_API_KEY}}${{GITHUB_TOKEN}}" ] ||
   [ -n "${{OPENAI_API_KEY}}${{PGPASSWORD}}${{CSC_KEY_PASSWORD}}${{RAILWAY_TOKEN}}" ]; then exit 1; fi
echo "{text} token=$login gh=${{COMMIT_BIRD_GH:+set}}" >> '{}'"#,
            log.to_string_lossy().replace('\\', "/")
        );
        lab.hook(&work, "post-checkout", &seen("add"));
        lab.hook(&work, "pre-push", &seen("push"));
        let base = lab.run(&work, &["rev-parse", "HEAD"]);
        let branch = SessionBranch::new("ticket-1-x").unwrap();
        let tree = lab.root.join("tree");
        let (program, env) = (Lab::program(), crate::git::Git::isolation(&lab.home()));
        let gh = lab.root.join("gh");
        let sign_in = SignIn { gh: &gh, token: "gho_chosen" };
        let call = |command: Command, folder: &Path| {
            run(&Call { program: &program, command: &command, folder: Some(folder), sign_in: Some(&sign_in), extra_env: &env, limits: limits(60) }, &Cancel::new()).unwrap()
        };
        assert!(call(Command::WorktreeAdd { branch: branch.clone(), path: Folder::new(&tree).unwrap(), base: commit(&base) }, &work).success);
        assert!(call(Command::Push { branch, commit: commit(&base) }, &tree).success);
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "add token=none gh=\npush token=chosen gh=set\n");
    }

    #[test]
    fn a_hook_that_hangs_ends_with_its_children_at_the_timeout_or_a_cancel() {
        let lab = Lab::new();
        let work = lab.cloned("api", "main");
        let base = lab.run(&work, &["rev-parse", "HEAD"]);
        lab.run(&work, &["branch", "ticket-1-x", &base]);
        let mark = lab.root.join("late");
        // A grandchild that would write a file after three seconds.
        lab.hook(&work, "pre-push", &format!("(sleep 3; echo late > '{}') &\nsleep 60", mark.to_string_lossy().replace('\\', "/")));
        let (program, env) = (Lab::program(), crate::git::Git::isolation(&lab.home()));
        let command = Command::Push { branch: SessionBranch::new("ticket-1-x").unwrap(), commit: commit(&base) };
        let push = |timeout: Duration, cancel: &Cancel| {
            let limits = Limits { timeout, max_output: 1024 };
            run(&Call { program: &program, command: &command, folder: Some(&work), sign_in: None, extra_env: &env, limits }, cancel)
        };
        let started = Instant::now();
        assert_eq!(push(Duration::from_millis(1_500), &Cancel::new()).unwrap_err(), RunError::TimedOut);
        let cancel = Cancel::new();
        let other = cancel.clone();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            other.cancel();
        });
        assert_eq!(push(Duration::from_secs(60), &cancel).unwrap_err(), RunError::Cancelled);
        thread.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(20));
        assert_eq!(push(Duration::from_secs(60), &cancel).unwrap_err(), RunError::Cancelled);
        if cfg!(windows) {
            std::thread::sleep(Duration::from_secs(3));
            assert!(!mark.exists(), "a process of the hook went on");
        }
        assert!(!lab.run(&lab.remote_of("api"), &["branch", "--list"]).contains("ticket-1-x"));
    }
}
