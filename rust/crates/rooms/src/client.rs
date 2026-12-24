//! Starts `commit-bird-room` and talks to it. Whatever happens to the helper, the app only sees that the
//! connection ended: nothing here waits for it or ends with it.
use std::io::BufReader;
use std::path::Path;
use std::process::{Child, ChildStdin, Command as Program, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::protocol::{Command, End, Event, FromHelper, read_from_helper, write_command};
use crate::{Join, News, Room};

/// How long the helper may take to leave by itself.
const TO_LEAVE: Duration = Duration::from_secs(3);
/// The only variables of this process that the helper gets: where Windows is, and the proxy of the
/// network. The app's own can hold keys.
const VARIABLES: [&str; 12] = ["SystemRoot", "SystemDrive", "windir", "TEMP", "TMP", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "ProgramData", "HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY"];

/// A room through the helper program.
pub struct HelperRoom {
    commands: Sender<Command>,
    id: u32,
}

impl HelperRoom {
    /// Starts the helper and joins. `arguments` are for tests: files instead of sound devices.
    /// `news` is called on a thread of its own, and [`Event::Ended`] is the last it is told, always.
    pub fn join(program: &Path, arguments: &[String], join: Join, news: impl FnMut(News) + Send + 'static) -> Result<Self, String> {
        let mut command = Program::new(program);
        command.args(arguments).env_clear().envs(VARIABLES.iter().filter_map(|name| Some((name, std::env::var_os(name)?))));
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        if let Some(folder) = program.parent().filter(|f| !f.as_os_str().is_empty()) {
            command.current_dir(folder);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(NO_WINDOW);
        }
        let child = command.spawn().map_err(|e| format!("The program for rooms could not be started. {e}"))?;
        // It does nothing before the first command, so it has no process of its own yet.
        let (mut child, job) = tied(child)?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else { return Err("The program for rooms could not be started.".into()) };
        let (commands, waiting) = channel();
        let _ = commands.send(Command::Join { address: join.address, token: join.token, passphrase: join.passphrase });
        let id = child.id();
        let left = Arc::new(Mutex::new(false));
        let process = Arc::new(Mutex::new(child));
        std::thread::spawn({
            let (left, process) = (left.clone(), process.clone());
            move || write(stdin, &waiting, &left, &process)
        });
        std::thread::spawn(move || read(BufReader::new(stdout), news, &left, &process, job));
        Ok(Self { commands, id })
    }

    /// The process of the helper, for the tests that end it.
    pub fn process_id(&self) -> u32 {
        self.id
    }
}

/// The helper has the microphone, so one that could stay behind when the app ends does not start.
fn tied(mut child: Child) -> Result<(Child, job::Job), String> {
    if let Some(job) = job::Job::with(&child) {
        return Ok((child, job));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("The program for rooms was not started, because Windows could not make sure that it ends with this app.".into())
}

impl Room for HelperRoom {
    fn send(&self, command: Command) {
        // Without a helper there is nobody to tell, and the app knows that from the last event.
        let _ = self.commands.send(command);
    }
}

fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Gives the commands on. When the room is left or dropped, the helper has a moment to say goodbye.
fn write(mut stdin: ChildStdin, waiting: &Receiver<Command>, left: &Mutex<bool>, process: &Mutex<Child>) {
    loop {
        let command = waiting.recv().unwrap_or(Command::Leave);
        let leave = command == Command::Leave;
        if leave {
            *lock(left) = true;
        }
        if write_command(&mut stdin, &command).is_err() || leave {
            break;
        }
    }
    drop(stdin);
    let end = Instant::now() + TO_LEAVE;
    while Instant::now() < end {
        if matches!(lock(process).try_wait(), Ok(Some(_)) | Err(_)) {
            return;
        }
        // The sender is still there after a helper that does not take commands any more.
        if waiting.recv_timeout(Duration::from_millis(20)) == Err(RecvTimeoutError::Disconnected) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let _ = lock(process).kill();
}

fn read(mut stdout: impl std::io::Read, mut news: impl FnMut(News), left: &Mutex<bool>, process: &Mutex<Child>, job: job::Job) {
    let mut why = None;
    loop {
        match read_from_helper(&mut stdout) {
            Ok(Some(FromHelper::Event(Event::Ended { why: reason }))) => {
                why = Some(reason);
                break;
            }
            Ok(Some(FromHelper::Event(event))) => news(News::Event(event)),
            Ok(Some(FromHelper::Sound(sound))) => news(News::Sound(sound)),
            // It ended without a word, or says something that is none of ours.
            Ok(None) | Err(_) => break,
        }
    }
    // After its last word it has the time of `write` at most. Its job ends what is left.
    let end = Instant::now() + TO_LEAVE;
    while why.is_some() && Instant::now() < end && matches!(lock(process).try_wait(), Ok(None)) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = lock(process).kill();
    let _ = lock(process).wait();
    drop(job);
    let why = if *lock(left) { End::Left } else { why.unwrap_or(End::Lost) };
    news(News::Event(Event::Ended { why }));
}

/// Windows ends the helper with the app, also when the app crashes.
#[cfg(windows)]
mod job {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle as _;
    use std::process::Child;

    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    use windows::core::PCWSTR;

    pub(super) struct Job(HANDLE);

    // SAFETY: a job handle may be used from any thread, and it is only closed here.
    unsafe impl Send for Job {}

    impl Job {
        pub(super) fn with(child: &Child) -> Option<Self> {
            // SAFETY: the handle is owned by the value made here, the struct is zeroed with only
            // its flags set, and the process handle belongs to `child` during the call.
            unsafe {
                let job = Self(CreateJobObjectW(None, PCWSTR::null()).ok()?);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const info).cast::<c_void>(), size_of_val(&info) as u32).ok()?;
                AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle())).ok()?;
                Some(job)
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle is owned here and closed once.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

#[cfg(not(windows))]
mod job {
    pub(super) struct Job;

    impl Job {
        pub(super) fn with(_: &std::process::Child) -> Option<Self> {
            Some(Self)
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_helper_that_would_outlive_the_app_is_not_kept() {
        let program = |text: &str| Program::new("cmd").args(["/c", text]).stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap();
        // A process that is over cannot be put into a job.
        let mut over = program("exit");
        over.wait().unwrap();
        assert!(tied(over).is_err_and(|e| e.contains("ends with this app")));
        let (mut runs, job) = tied(program("ping -n 30 127.0.0.1")).unwrap();
        drop(job);
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end && matches!(runs.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(matches!(runs.try_wait(), Ok(Some(_))), "it ends with its job");
    }
}
