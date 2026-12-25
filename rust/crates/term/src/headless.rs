//! One run of a CLI without a terminal. This is the only place that starts one, for a review
//! here and for the meeting assistant in [`crate::meeting`]; the flags of both are fixed in
//! [`crate::cli`].

use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::cli::{Cli, review_args, windows_sandbox};
use crate::environment;
#[cfg(windows)]
use crate::launch::{VARIABLE, is_batch};
use commit_bird_core::capture_temp::TemporaryCapture;
#[cfg(windows)]
use crate::tree;

/// How long the end of a run waits for its processes to be gone.
#[cfg(windows)]
const END_LIMIT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(10);
/// The end of the error output that is kept for a message.
const ERRORS_KEPT: usize = 4 * 1024;

/// Asks a running review to stop. Clones share the flag.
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

/// A review by a CLI that cannot change anything: it reads `REVIEW.md` and the folder
/// `diffs` in `cwd` and answers with text.
#[derive(Clone, PartialEq, Eq)]
pub struct HeadlessRun {
    /// From [`crate::find_cli`].
    pub cli: PathBuf,
    pub kind: Cli,
    /// The folder with `REVIEW.md` and `diffs`. It should hold nothing else.
    pub cwd: PathBuf,
    pub timeout: Duration,
    /// Bytes of output after which the run is ended.
    pub output_limit: usize,
}

/// Why there is no answer, in one sentence for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    /// The program is not there or could not be started.
    NotInstalled,
    /// The folder of the review does not exist.
    NoFolder,
    TimedOut,
    Cancelled,
    TooLarge,
    NoScratch,
    SignedOut,
    Incompatible,
    RateLimited,
    Failed,
    /// The CLI ended well, but its output is not what its documentation says.
    Unreadable,
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotInstalled => "The program for the review was not found. Check that it is installed.",
            Self::NoFolder => "The folder of the review does not exist.",
            Self::TimedOut => "The review took too long and was stopped.",
            Self::Cancelled => "The review was stopped.",
            Self::TooLarge => "The review gave too much output and was stopped.",
            Self::NoScratch => "Could not create a private file for the review. Check free disk space and try again.",
            Self::SignedOut => "Sign in to the reviewing CLI and try again.",
            Self::Incompatible => "Update the reviewing CLI and try again.",
            Self::RateLimited => "The reviewing CLI reached its usage limit. Try again later.",
            Self::Failed => "The review failed. Check your CLI connection and try again.",
            Self::Unreadable => "The answer of the program could not be read.",
        })
    }
}

impl std::error::Error for RunError {}

impl HeadlessRun {
    /// Runs the CLI and returns the text of its answer. Waits for it: call it from a worker.
    /// When this returns, the CLI and everything it started have ended.
    pub fn run(&self, cancel: &Cancel) -> Result<String, RunError> {
        if cancel.is_cancelled() {
            return Err(RunError::Cancelled);
        }
        if !self.cwd.is_dir() {
            return Err(RunError::NoFolder);
        }
        if !(self.cli.is_absolute() && self.cli.is_file()) {
            return Err(RunError::NotInstalled);
        }
        match self.kind {
            Cli::ClaudeCode => {
                // Claude returns JSON on stdout and never needs an answer file.
                let output = self.execute(Path::new(""), cancel)?;
                match claude_answer(&output.stdout) {
                    Some(Ok(text)) if output.success => Ok(text),
                    Some(Err(error)) => Err(review_failure(&error)),
                    None if output.success => Err(RunError::Unreadable),
                    _ => Err(review_failure(&output.errors)),
                }
            }
            Cli::Codex => {
                let answer = TemporaryCapture::review_answer().map_err(|_| RunError::NoScratch)?;
                let output = self.execute(answer.path(), cancel)?;
                if !output.success {
                    return Err(review_failure(&output.errors));
                }
                read_answer(answer.path(), self.output_limit)
            }
        }
    }

    fn execute(&self, answer: &Path, cancel: &Cancel) -> Result<Output, RunError> {
        let args = review_args(self.kind, answer, windows_sandbox());
        Job { cli: &self.cli, args, cwd: &self.cwd, timeout: self.timeout, output_limit: self.output_limit, input: None, without: std::env::vars_os().map(|(n,_)| n).filter(|n| environment::alternate_auth(n)).collect() }.execute(cancel)
    }
}

/// One start of a CLI without a terminal.
pub(crate) struct Job<'a> {
    pub cli: &'a Path,
    pub args: Vec<std::ffi::OsString>,
    pub cwd: &'a Path,
    pub timeout: Duration,
    pub output_limit: usize,
    /// What it reads from stdin; `None` for nothing.
    pub input: Option<Vec<u8>>,
    /// Variables it is not told, besides those that no started program is told.
    pub without: Vec<std::ffi::OsString>,
}

impl Job<'_> {
    fn command(&self) -> Command {
        let mut command = batch(self.cli, &self.args).unwrap_or_else(|| {
            let mut command = Command::new(self.cli);
            command.args(&self.args);
            command
        });
        for name in environment::not_shared().into_iter().chain(self.without.iter().cloned()) {
            command.env_remove(name);
        }
        #[cfg(target_os = "macos")]
        command.env("PATH", commit_bird_core::paths::macos_command_path());
        command
            .current_dir(self.cwd)
            .stdin(if self.input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("NO_COLOR", "1")
            // An update that starts in the background would be cut off with the run
            // (https://code.claude.com/docs/en/setup#disable-auto-updates).
            .env("DISABLE_AUTOUPDATER", "1");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use windows::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};
            // Suspended until it is in its job, so nothing it starts can be outside.
            command.creation_flags(CREATE_NO_WINDOW.0 | CREATE_SUSPENDED.0);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        command
    }

    /// When this returns, the CLI and everything it started have ended.
    pub(crate) fn execute(self, cancel: &Cancel) -> Result<Output, RunError> {
        let mut running = Running::start(self.command())?;
        if let (Some(input), Some(mut stdin)) = (self.input, running.child.stdin.take()) {
            // On its own thread: the CLI can write before it has read everything. Its end closes
            // the pipe, and the end of the CLI ends the thread.
            std::thread::spawn(move || {
                let _ = std::io::Write::write_all(&mut stdin, &input);
            });
        }
        let total = Arc::new(AtomicUsize::new(0));
        let stdout = running.child.stdout.take().map(|s| Pipe::read(s, self.output_limit, Arc::clone(&total)));
        let stderr = running.child.stderr.take().map(|s| Pipe::read(s, ERRORS_KEPT, Arc::clone(&total)));
        let deadline = Instant::now() + self.timeout;
        let success = loop {
            match running.child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) => {}
                Err(_) => return Err(RunError::NotInstalled),
            }
            // Dropping `running` ends all of it.
            if cancel.is_cancelled() {
                return Err(RunError::Cancelled);
            }
            if total.load(Ordering::SeqCst) > self.output_limit {
                return Err(RunError::TooLarge);
            }
            if Instant::now() >= deadline {
                return Err(RunError::TimedOut);
            }
            std::thread::sleep(POLL);
        };
        // Whatever the CLI left running is stopped with it, so the pipes end.
        drop(running);
        let stdout = stdout.map(Pipe::finish).unwrap_or_default();
        let errors = stderr.map(Pipe::finish).unwrap_or_default();
        if total.load(Ordering::SeqCst) > self.output_limit {
            return Err(RunError::TooLarge);
        }
        Ok(Output { stdout, errors: String::from_utf8_lossy(&errors).into_owned(), success })
    }
}

/// The command for a CLI that is a batch file, as npm installs it, or `None` for any other.
/// The standard library can start one too, but a `%` in the path of the file is replaced
/// then. So the line goes through a variable, as in [`crate::launch`].
#[cfg(windows)]
fn batch(cli: &Path, args: &[std::ffi::OsString]) -> Option<Command> {
    use std::os::windows::process::CommandExt;
    if !is_batch(cli) {
        return None;
    }
    let mut line = std::ffi::OsString::new();
    // No path can have a quote in Windows, and no argument of ours has one.
    for word in std::iter::once(cli.as_os_str()).chain(args.iter().map(|a| a.as_os_str())) {
        if !line.is_empty() {
            line.push(" ");
        }
        line.push("\"");
        line.push(word);
        line.push("\"");
    }
    let system = PathBuf::from(std::env::var_os("SystemRoot")?).join("System32");
    let mut command = Command::new(system.join("cmd.exe"));
    command.env(VARIABLE, line).raw_arg(format!("/D /V:OFF /S /C \"set {VARIABLE}=&%{VARIABLE}%\""));
    Some(command)
}

#[cfg(not(windows))]
fn batch(_cli: &Path, _args: &[std::ffi::OsString]) -> Option<Command> {
    None
}

pub(crate) struct Output {
    pub stdout: Vec<u8>,
    pub errors: String,
    pub success: bool,
}

/// The process and its children. They end when this is dropped.
struct Running {
    child: Child,
    #[cfg(windows)]
    job: tree::Job,
}

impl Running {
    fn start(mut command: Command) -> Result<Self, RunError> {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            let job = tree::Job::new().ok_or(RunError::NotInstalled)?;
            let child = command.spawn().map_err(|_| RunError::NotInstalled)?;
            let running = Self { child, job };
            if !running.job.add(running.child.as_raw_handle()) || !tree::resume(running.child.id()) {
                return Err(RunError::NotInstalled);
            }
            Ok(running)
        }
        #[cfg(not(windows))]
        Ok(Self { child: command.spawn().map_err(|_| RunError::NotInstalled)? })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // The caller deletes the folder of the run next.
        #[cfg(windows)]
        self.job.kill_and_wait(END_LIMIT);
        #[cfg(unix)]
        // SAFETY: a signal to the process group the child leads.
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGKILL);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Reads a pipe on a thread and keeps the last `keep` bytes, so a CLI that writes much is
/// neither blocked nor kept in memory.
struct Pipe {
    kept: Arc<Mutex<VecDeque<u8>>>,
    thread: JoinHandle<()>,
}

impl Pipe {
    fn read(mut source: impl Read + Send + 'static, keep: usize, total: Arc<AtomicUsize>) -> Self {
        let kept = Arc::new(Mutex::new(VecDeque::new()));
        let sink = Arc::clone(&kept);
        let thread = std::thread::spawn(move || {
            let mut chunk = [0u8; 16 * 1024];
            while let Ok(n @ 1..) = source.read(&mut chunk) {
                total.fetch_add(n, Ordering::SeqCst);
                let mut kept = sink.lock().unwrap_or_else(PoisonError::into_inner);
                kept.extend(&chunk[..n]);
                let over = kept.len().saturating_sub(keep);
                kept.drain(..over);
            }
        });
        Self { kept, thread }
    }

    /// What was read, waiting a moment for the reader to finish.
    fn finish(self) -> Vec<u8> {
        let deadline = Instant::now() + Duration::from_millis(500);
        while !self.thread.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.kept.lock().unwrap_or_else(PoisonError::into_inner).iter().copied().collect()
    }
}

// Provider errors can quote patches, ticket text, paths and authentication
// details. Only local recovery instructions may leave the runner.
fn review_failure(details: &str) -> RunError {
    let details = details.to_ascii_lowercase();
    let has = |phrases: &[&str]| phrases.iter().any(|phrase| details.contains(phrase));
    if has(&["not signed in", "not logged in", "run /login", "codex login", "401 unauthorized", "sign in again"]) {
        RunError::SignedOut
    } else if has(&["unknown option", "unknown configuration field", "unexpected argument", "requires a newer version"]) {
        RunError::Incompatible
    } else if has(&["rate limit", "usage limit", "429 too many requests"]) {
        RunError::RateLimited
    } else {
        RunError::Failed
    }
}

/// The answer in the output of `--output-format json`: one object of the type `result`, with
/// the text in `result`. "check the `is_error` field before you use the `result` field"
/// (<https://code.claude.com/docs/en/headless>). `None` when there is no such object.
fn claude_answer(stdout: &[u8]) -> Option<Result<String, String>> {
    let text = String::from_utf8_lossy(stdout);
    let text = text.trim();
    let value: Value = serde_json::from_str(text)
        .or_else(|_| serde_json::from_str(text.lines().last().unwrap_or_default().trim()))
        .ok()?;
    if value.get("type").and_then(Value::as_str) != Some("result") {
        return None;
    }
    let result = value.get("result").and_then(Value::as_str);
    if value.get("is_error").and_then(Value::as_bool) != Some(false) {
        let subtype = value.get("subtype").and_then(Value::as_str).unwrap_or_default();
        return Some(Err(result.unwrap_or(subtype).to_string()));
    }
    result.map(|text| Ok(text.to_string()))
}

/// The last message Codex wrote to the file.
pub(crate) fn read_answer(path: &Path, limit: usize) -> Result<String, RunError> {
    let file = std::fs::File::open(path).map_err(|_| RunError::Unreadable)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes).map_err(|_| RunError::Unreadable)?;
    if bytes.len() > limit {
        return Err(RunError::TooLarge);
    }
    match String::from_utf8(bytes) {
        Ok(text) if !text.trim().is_empty() => Ok(text),
        _ => Err(RunError::Unreadable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_of_claude_code_is_read_strictly() {
        let ok = r#"{"type":"result","subtype":"success","is_error":false,"result":"{\"verdict\":\"ready\"}","session_id":"x"}"#;
        assert_eq!(claude_answer(ok.as_bytes()), Some(Ok(r#"{"verdict":"ready"}"#.into())));
        assert_eq!(claude_answer(format!("a warning\n{ok}\n").as_bytes()), Some(Ok(r#"{"verdict":"ready"}"#.into())));
        let signed_out = r#"{"type":"result","subtype":"success","is_error":true,"result":"Please run /login"}"#;
        assert_eq!(claude_answer(signed_out.as_bytes()), Some(Err("Please run /login".into())));
        let turns = r#"{"type":"result","subtype":"error_max_turns","is_error":true}"#;
        assert_eq!(claude_answer(turns.as_bytes()), Some(Err("error_max_turns".into())));
        // Without a clear "no error" it is one.
        assert!(matches!(claude_answer(br#"{"type":"result","result":"x"}"#), Some(Err(_))));
        for other in ["", "hello", "[]", "{}", r#"{"type":"assistant"}"#, r#"{"type":"result","is_error":false}"#] {
            assert_eq!(claude_answer(other.as_bytes()), None, "{other}");
        }
    }

    #[test]
    fn every_error_is_one_sentence() {
        for error in [
            RunError::NotInstalled, RunError::NoFolder, RunError::TimedOut, RunError::Cancelled, RunError::TooLarge,
            RunError::Unreadable, RunError::NoScratch, RunError::SignedOut, RunError::Incompatible, RunError::RateLimited,
            RunError::Failed,
        ] {
            assert!(error.to_string().ends_with('.'));
        }
    }
}

#[path = "subscription.rs"]
mod subscription;
pub use subscription::verify_subscription;
