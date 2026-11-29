//! The one place that starts the GitHub CLI. It accepts a [`Command`], an enum of exactly
//! the things the app does; there is no way to give it another verb, a method, or
//! `auth switch`, `auth refresh`, `auth login` or `auth logout`. The only writes that can
//! be expressed are [`Write`]: create an issue, update an issue, create a label, each of
//! one validated repository, with the JSON body on stdin.

use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::Token;
use super::validate::{ApiPath, Etag, Login, Repo};

/// `CREATE_NO_WINDOW`: the CLI never opens a console window.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The three writes that can be run. Nothing else (no delete, no comment) has a shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// `POST repos/{owner}/{name}/issues`
    CreateIssue { repo: Repo },
    /// `PATCH repos/{owner}/{name}/issues/{number}`
    UpdateIssue { repo: Repo, number: u64 },
    /// `POST repos/{owner}/{name}/labels`
    CreateLabel { repo: Repo },
}

impl Write {
    fn method(&self) -> &'static str {
        match self {
            Self::UpdateIssue { .. } => "PATCH",
            _ => "POST",
        }
    }

    fn path(&self) -> String {
        match self {
            Self::CreateIssue { repo } => format!("repos/{}/issues", repo.as_str()),
            Self::UpdateIssue { repo, number } => format!("repos/{}/issues/{number}", repo.as_str()),
            Self::CreateLabel { repo } => format!("repos/{}/labels", repo.as_str()),
        }
    }
}

/// Largest JSON body of a write.
pub(super) const BODY_MAX: usize = 128 * 1024;

/// The things that can be run.
pub(super) enum Command {
    /// `gh --version`
    Version,
    /// `gh auth status --json hosts`, or without the flag for older versions.
    AuthStatus { json: bool },
    /// `gh auth token --hostname github.com --user <login>`
    AuthToken { login: Login },
    /// `gh api --method GET -i <path>`, with the token of one account in its environment.
    Api { path: ApiPath, etag: Option<Etag> },
    /// `gh api --method POST|PATCH --input - <path>` of a [`Write`], the body on stdin.
    Write { write: Write, body: Vec<u8> },
}

impl Command {
    pub(super) fn args(&self) -> Vec<String> {
        let own = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        match self {
            Self::Version => own(&["--version"]),
            Self::AuthStatus { json: true } => own(&["auth", "status", "--json", "hosts"]),
            Self::AuthStatus { json: false } => own(&["auth", "status"]),
            Self::AuthToken { login } => {
                let mut args = own(&["auth", "token", "--hostname", "github.com", "--user"]);
                args.push(login.as_str().to_string());
                args
            }
            Self::Api { path, etag } => {
                let mut args = own(&[
                    "api",
                    "--method",
                    "GET",
                    "-i",
                    "-H",
                    "Accept: application/vnd.github+json",
                ]);
                if let Some(etag) = etag {
                    args.push("-H".into());
                    args.push(format!("If-None-Match: {}", etag.as_str()));
                }
                args.push(path.as_str().to_string());
                args
            }
            Self::Write { write, .. } => {
                let mut args = own(&["api", "--method"]);
                args.push(write.method().to_string());
                args.extend(own(&["-i", "-H", "Accept: application/vnd.github+json", "--input", "-"]));
                args.push(write.path());
                args
            }
        }
    }
}

/// Asks a running call to stop. Clones share the flag.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

pub(super) struct Limits {
    pub timeout: Duration,
    pub max_output: usize,
}

pub(super) struct Output {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub success: bool,
}

pub(super) enum RunError {
    NotInstalled,
    TimedOut,
    Cancelled,
    TooLarge,
}

const STDERR_MAX: usize = 64 * 1024;
const POLL: Duration = Duration::from_millis(10);

/// Variables that would change what the CLI does or make it print a credential.
const REMOVED_ENV: [&str; 8] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "GH_DEBUG",
    "GH_HOST",
    "GH_REPO",
    "GH_FORCE_TTY",
];

struct Pipe {
    data: Arc<Mutex<Vec<u8>>>,
    thread: JoinHandle<()>,
}

/// Reads `source` into a buffer of at most `limit` bytes. Past the limit it sets
/// `exceeded` and stops when `stop_at_limit`, else it keeps reading and drops the rest.
fn collect(
    mut source: impl Read + Send + 'static,
    limit: usize,
    stop_at_limit: bool,
    exceeded: Arc<AtomicBool>,
) -> Pipe {
    let data = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&data);
    let thread = std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        loop {
            match source.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let Ok(mut buffer) = sink.lock() else { break };
                    let room = limit.saturating_sub(buffer.len());
                    buffer.extend_from_slice(&chunk[..n.min(room)]);
                    if n > room {
                        exceeded.store(true, Ordering::SeqCst);
                        if stop_at_limit {
                            break;
                        }
                    }
                }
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

/// Starts the CLI with the checked arguments of `command`, waits for it and returns what
/// it wrote. `token` goes into the child's environment only, and only for `Api`.
pub(super) fn run(
    program: &Path,
    command: &Command,
    token: Option<&Token>,
    limits: &Limits,
    cancel: &Cancel,
) -> Result<Output, RunError> {
    if cancel.is_cancelled() {
        return Err(RunError::Cancelled);
    }
    let mut process = std::process::Command::new(program);
    process
        .args(command.args())
        .stdin(if matches!(command, Command::Write { .. }) { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1");
    for name in REMOVED_ENV {
        process.env_remove(name);
    }
    if let (Command::Api { .. } | Command::Write { .. }, Some(token)) = (command, token) {
        process.env("GH_TOKEN", token.expose());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        process.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = process.spawn().map_err(|_| RunError::NotInstalled)?;
    #[cfg(windows)]
    let job = job::Job::around(&child);
    if let (Command::Write { body, .. }, Some(mut stdin)) = (command, child.stdin.take()) {
        // A thread writes the body, so a process that never reads cannot block the timeout.
        let body = body.clone();
        std::thread::spawn(move || {
            use std::io::Write as _;
            let _ = stdin.write_all(&body);
        });
    }
    let exceeded = Arc::new(AtomicBool::new(false));
    let stdout = child
        .stdout
        .take()
        .map(|s| collect(s, limits.max_output, true, Arc::clone(&exceeded)));
    let stderr = child
        .stderr
        .take()
        .map(|s| collect(s, STDERR_MAX, false, Arc::new(AtomicBool::new(false))));
    let deadline = Instant::now() + limits.timeout;
    let kill = |child: &mut std::process::Child| {
        #[cfg(windows)]
        if let Some(job) = &job {
            job.kill();
        }
        let _ = child.kill();
        let _ = child.wait();
    };
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(_) => {
                kill(&mut child);
                return Err(RunError::NotInstalled);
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
            return Err(error);
        }
        std::thread::sleep(POLL);
    };
    // Whatever the CLI left running is stopped with it.
    #[cfg(windows)]
    if let Some(job) = &job {
        job.kill();
    }
    let wait = Duration::from_millis(500);
    let stdout = stdout.map(|p| p.finish(wait)).unwrap_or_default();
    let stderr = stderr.map(|p| p.finish(wait)).unwrap_or_default();
    if exceeded.load(Ordering::SeqCst) {
        return Err(RunError::TooLarge);
    }
    Ok(Output { stdout, stderr, success: status.success() })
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

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> Repo {
        Repo::new("acme/board").unwrap()
    }

    fn strs(args: Vec<String>) -> Vec<String> {
        args
    }

    /// The complete list of argument vectors that can be produced. A change here is a change
    /// to what the app may do to GitHub.
    #[test]
    fn the_exact_argument_shapes() {
        let accept = "Accept: application/vnd.github+json";
        let get = |path: &str, etag: Option<&str>| Command::Api { path: ApiPath::new(path, &[]).unwrap(), etag: etag.and_then(Etag::new) }.args();
        assert_eq!(strs(Command::Version.args()), ["--version"]);
        assert_eq!(Command::AuthStatus { json: true }.args(), ["auth", "status", "--json", "hosts"]);
        assert_eq!(Command::AuthStatus { json: false }.args(), ["auth", "status"]);
        assert_eq!(Command::AuthToken { login: Login::new("alice").unwrap() }.args(), ["auth", "token", "--hostname", "github.com", "--user", "alice"]);
        assert_eq!(get("repos/acme/board/issues", None), ["api", "--method", "GET", "-i", "-H", accept, "repos/acme/board/issues"]);
        assert_eq!(
            get("repos/acme/board/issues", Some("W/\"x\"")),
            ["api", "--method", "GET", "-i", "-H", accept, "-H", "If-None-Match: W/\"x\"", "repos/acme/board/issues"]
        );
        let write = |write: Write| Command::Write { write, body: Vec::new() }.args();
        assert_eq!(write(Write::CreateIssue { repo: repo() }), ["api", "--method", "POST", "-i", "-H", accept, "--input", "-", "repos/acme/board/issues"]);
        assert_eq!(write(Write::UpdateIssue { repo: repo(), number: 12 }), ["api", "--method", "PATCH", "-i", "-H", accept, "--input", "-", "repos/acme/board/issues/12"]);
        assert_eq!(write(Write::CreateLabel { repo: repo() }), ["api", "--method", "POST", "-i", "-H", accept, "--input", "-", "repos/acme/board/labels"]);
    }

    #[test]
    fn a_write_cannot_name_another_path_or_repository() {
        // The path of a write is built from a validated repository and a number only.
        for bad in ["acme", "acme/board/issues/1/comments", "a/b/../c", "-x/y", "acme/b c", "a/b?x=1", "acme/board#1"] {
            assert!(Repo::new(bad).is_err(), "{bad}");
        }
        for write in [Write::CreateIssue { repo: repo() }, Write::UpdateIssue { repo: repo(), number: u64::MAX }, Write::CreateLabel { repo: repo() }] {
            let path = write.path();
            let parts: Vec<&str> = path.split('/').collect();
            assert!(parts[0] == "repos" && parts.len() >= 4 && !path.contains("comments") && !path.contains(".."), "{path}");
        }
    }
}
