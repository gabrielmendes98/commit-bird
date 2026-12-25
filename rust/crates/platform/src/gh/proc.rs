//! The one place that starts the GitHub CLI. It accepts a [`Command`], an enum of exactly
//! the things the app does; there is no way to give it another verb, a method, or
//! `auth switch`, `auth refresh`, `auth login` or `auth logout`. The only writes that can
//! be expressed are the nine of [`Write`]: create an issue, update an issue, create a label,
//! for people, send or cancel an invitation to an organization and to a repository, and for code,
//! open a pull request and leave a review on one. Each is built from validated values, with the
//! JSON body on stdin. A delete exists only for an invitation with a numeric id and carries no
//! body; nobody can be removed, and no role or team of an existing person can be changed. A pull
//! request cannot be merged, closed, edited, approved, marked as ready or deleted.

use std::io::Read;
use std::num::NonZeroU64;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::Token;
use super::validate::{ApiPath, Etag, Login, Org, Repo};

/// `CREATE_NO_WINDOW`: the CLI never opens a console window.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The nine writes that can be run. Nothing else has a shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// `POST repos/{owner}/{name}/issues`
    CreateIssue { repo: Repo },
    /// `PATCH repos/{owner}/{name}/issues/{number}`
    UpdateIssue { repo: Repo, number: u64 },
    /// `POST repos/{owner}/{name}/labels`
    CreateLabel { repo: Repo },
    /// `POST orgs/{org}/invitations`
    InviteToOrg { org: Org },
    /// `DELETE orgs/{org}/invitations/{id}`
    CancelOrgInvitation { org: Org, id: NonZeroU64 },
    /// `PUT repos/{owner}/{name}/collaborators/{login}`
    InviteToRepo { repo: Repo, login: Login },
    /// `DELETE repos/{owner}/{name}/invitations/{id}`
    CancelRepoInvitation { repo: Repo, id: NonZeroU64 },
    /// `POST repos/{owner}/{name}/pulls`: always a draft (see `WriteRequest::build`).
    CreatePull { repo: Repo },
    /// `POST repos/{owner}/{name}/pulls/{number}/reviews`: always a comment.
    ReviewPull { repo: Repo, number: NonZeroU64 },
}

impl Write {
    fn method(&self) -> &'static str {
        match self {
            Self::CreateIssue { .. } | Self::CreateLabel { .. } | Self::InviteToOrg { .. } | Self::CreatePull { .. } | Self::ReviewPull { .. } => "POST",
            Self::UpdateIssue { .. } => "PATCH",
            Self::InviteToRepo { .. } => "PUT",
            Self::CancelOrgInvitation { .. } | Self::CancelRepoInvitation { .. } => "DELETE",
        }
    }

    /// Whether a JSON body goes to the child's stdin. A cancelled invitation has none.
    fn has_body(&self) -> bool {
        !matches!(self, Self::CancelOrgInvitation { .. } | Self::CancelRepoInvitation { .. })
    }

    fn path(&self) -> String {
        match self {
            Self::CreateIssue { repo } => format!("repos/{}/issues", repo.as_str()),
            Self::UpdateIssue { repo, number } => format!("repos/{}/issues/{number}", repo.as_str()),
            Self::CreateLabel { repo } => format!("repos/{}/labels", repo.as_str()),
            Self::InviteToOrg { org } => format!("orgs/{}/invitations", org.as_str()),
            Self::CancelOrgInvitation { org, id } => format!("orgs/{}/invitations/{id}", org.as_str()),
            Self::InviteToRepo { repo, login } => format!("repos/{}/collaborators/{}", repo.as_str(), login.as_str()),
            Self::CancelRepoInvitation { repo, id } => format!("repos/{}/invitations/{id}", repo.as_str()),
            Self::CreatePull { repo } => format!("repos/{}/pulls", repo.as_str()),
            Self::ReviewPull { repo, number } => format!("repos/{}/pulls/{number}/reviews", repo.as_str()),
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
    /// `gh api --method <method> [--input -] <path>` of a [`Write`], the body on stdin.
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
                args.extend(own(&["-i", "-H", "Accept: application/vnd.github+json"]));
                if write.has_body() {
                    args.extend(own(&["--input", "-"]));
                }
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
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::process::CommandExt;
        process.env("PATH", commit_bird_core::paths::macos_command_path());
        process.process_group(0);
    }
    let piped = matches!(command, Command::Write { write, .. } if write.has_body());
    process
        .args(command.args())
        .stdin(if piped { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1");
    for (name, _) in std::env::vars_os().filter(|(name, _)| commit_bird_core::child_env::private_for_git(name)) {
        process.env_remove(name);
    }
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
        #[cfg(target_os = "macos")]
        // The process was started as a separate group, so helpers end with it.
        unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL); }
        let _ = child.kill();
        let _ = child.wait();
    };
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            // It was started, so a write may have been sent: never "not installed".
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
            return Err(error);
        }
        std::thread::sleep(POLL);
    };
    // Whatever the CLI left running is stopped with it.
    #[cfg(windows)]
    if let Some(job) = &job {
        job.kill();
    }
    #[cfg(target_os = "macos")]
    unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL); }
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
        // People: an invitation is sent or cancelled, nothing else. A delete has no body at all.
        let (org, id) = (Org::new("acme-tools").unwrap(), NonZeroU64::new(7).unwrap());
        assert_eq!(write(Write::InviteToOrg { org: org.clone() }), ["api", "--method", "POST", "-i", "-H", accept, "--input", "-", "orgs/acme-tools/invitations"]);
        assert_eq!(write(Write::CancelOrgInvitation { org, id }), ["api", "--method", "DELETE", "-i", "-H", accept, "orgs/acme-tools/invitations/7"]);
        assert_eq!(write(Write::InviteToRepo { repo: repo(), login: Login::new("dave").unwrap() }), ["api", "--method", "PUT", "-i", "-H", accept, "--input", "-", "repos/acme/board/collaborators/dave"]);
        assert_eq!(write(Write::CancelRepoInvitation { repo: repo(), id }), ["api", "--method", "DELETE", "-i", "-H", accept, "repos/acme/board/invitations/7"]);
        // Pull requests: one is opened, and a review is left on one. Nothing else.
        assert_eq!(write(Write::CreatePull { repo: repo() }), ["api", "--method", "POST", "-i", "-H", accept, "--input", "-", "repos/acme/board/pulls"]);
        assert_eq!(write(Write::ReviewPull { repo: repo(), number: id }), ["api", "--method", "POST", "-i", "-H", accept, "--input", "-", "repos/acme/board/pulls/7/reviews"]);
        assert_eq!(get("users/dave", None), ["api", "--method", "GET", "-i", "-H", accept, "users/dave"]);
    }

    /// Every write with the largest values it can hold. A new variant does not compile here
    /// until it is added, and the list in the test below is what it may produce.
    fn every() -> Vec<Write> {
        let repo = || Repo::new(&format!("{}/{}", "o".repeat(39), "n".repeat(100))).unwrap();
        let (org, login) = (|| Org::new(&"g".repeat(39)).unwrap(), || Login::new(&"l".repeat(64)).unwrap());
        let id = NonZeroU64::new(u64::MAX).unwrap();
        let all = vec![
            Write::CreateIssue { repo: repo() },
            Write::UpdateIssue { repo: repo(), number: u64::MAX },
            Write::CreateLabel { repo: repo() },
            Write::InviteToOrg { org: org() },
            Write::CancelOrgInvitation { org: org(), id },
            Write::InviteToRepo { repo: repo(), login: login() },
            Write::CancelRepoInvitation { repo: repo(), id },
            Write::CreatePull { repo: repo() },
            Write::ReviewPull { repo: repo(), number: id },
        ];
        for write in &all {
            match write {
                Write::CreateIssue { .. } | Write::UpdateIssue { .. } | Write::CreateLabel { .. } => {}
                Write::InviteToOrg { .. } | Write::CancelOrgInvitation { .. } | Write::InviteToRepo { .. } | Write::CancelRepoInvitation { .. } => {}
                Write::CreatePull { .. } | Write::ReviewPull { .. } => {}
            }
        }
        all
    }

    #[test]
    fn the_only_methods_and_paths_of_a_write() {
        let generic = |write: &Write| {
            let path = write.path();
            let words: Vec<&str> = path
                .split('/')
                .map(|part| match part.as_bytes()[0] {
                    b'o' if part.len() == 39 => "{owner}",
                    b'n' if part.len() == 100 => "{name}",
                    b'g' if part.len() == 39 => "{org}",
                    b'l' if part.len() == 64 => "{login}",
                    b'0'..=b'9' => "{id}",
                    _ => part,
                })
                .collect();
            (write.method(), words.join("/"), write.has_body())
        };
        let shapes: Vec<(&str, String, bool)> = every().iter().map(generic).collect();
        let shapes: Vec<(&str, &str, bool)> = shapes.iter().map(|(m, p, b)| (*m, p.as_str(), *b)).collect();
        assert_eq!(
            shapes,
            [
                ("POST", "repos/{owner}/{name}/issues", true),
                ("PATCH", "repos/{owner}/{name}/issues/{id}", true),
                ("POST", "repos/{owner}/{name}/labels", true),
                ("POST", "orgs/{org}/invitations", true),
                ("DELETE", "orgs/{org}/invitations/{id}", false),
                ("PUT", "repos/{owner}/{name}/collaborators/{login}", true),
                ("DELETE", "repos/{owner}/{name}/invitations/{id}", false),
                ("POST", "repos/{owner}/{name}/pulls", true),
                ("POST", "repos/{owner}/{name}/pulls/{id}/reviews", true),
            ]
        );
        // Nothing can touch a membership, a member, a team, or remove a collaborator.
        for write in every() {
            let path = write.path();
            assert!(!path.contains("members") && !path.contains("teams") && !path.contains(".."), "{path}");
            if write.method() == "DELETE" {
                let last = path.rsplit('/').next().unwrap();
                assert!(path.contains("/invitations/") && !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()), "{path}");
                assert!(!Command::Write { write: write.clone(), body: b"{}".to_vec() }.args().contains(&"--input".to_string()));
            }
            if write.method() == "PUT" {
                assert!(path.starts_with("repos/") && path.contains("/collaborators/"), "{path}");
            }
            // A pull request is opened or reviewed: no other method, and nothing below either path
            // (the merge, the files, the branch update and the event of a review all are).
            if path.contains("/pulls") {
                assert_eq!(write.method(), "POST", "{path}");
                let below = path.split_once("/pulls").unwrap().1;
                let reviewed = below.strip_prefix('/').and_then(|rest| rest.strip_suffix("/reviews")).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
                assert!(below.is_empty() || reviewed, "{path}");
            }
        }
    }

    #[test]
    fn a_write_cannot_name_another_path_or_repository() {
        // The path of a write is built from a validated repository and a number only.
        for bad in ["acme", "acme/board/issues/1/comments", "a/b/../c", "-x/y", "acme/b c", "a/b?x=1", "acme/board#1"] {
            assert!(Repo::new(bad).is_err(), "{bad}");
        }
        for bad in ["", "acme/x", "a--b", "-a", "a-", "a b", "a.b", "a/../b", "acme/members", "a?x", "a#x", "\u{e4}"] {
            assert!(Org::new(bad).is_err(), "{bad}");
        }
        for write in every() {
            let path = write.path();
            let parts: Vec<&str> = path.split('/').collect();
            let whole = match parts[0] {
                "repos" => parts.len() >= 4,
                "orgs" => parts.len() >= 3 && parts[2] == "invitations",
                _ => false,
            };
            assert!(whole && !path.contains("comments") && !path.contains(".."), "{path}");
        }
    }
}
