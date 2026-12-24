//! Helpers for the tests with real shells. Everything runs hidden (a pseudo console has no
//! window), in temporary folders, without the start-up files and the history of the person.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use commit_bird_term::{Event, Key, Modifiers, Session, Shell, Size, Snapshot, Start, shells};
use serde_json::Value;

/// How long a condition may take. Long, because other work runs on the PC: a test that
/// passes does not wait for it.
pub const PATIENCE: Duration = Duration::from_secs(60);

/// Waits until `condition` gives something.
pub fn wait<T>(what: &str, mut condition: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = condition() {
            return found;
        }
        assert!(Instant::now() < deadline, "waited in vain for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A session with its events and a folder of its own.
pub struct Open {
    pub session: Session,
    pub events: Receiver<Event>,
}

impl Open {
    pub fn start(start: Start) -> Self {
        let (sender, events) = channel();
        let session = Session::start(start, move |event| drop(sender.send(event))).expect("the shell starts");
        Self { session, events }
    }

    pub fn type_line(&self, line: &str) {
        assert!(self.session.write(line.as_bytes()));
        assert!(self.session.key(Key::Enter, Modifiers::NONE));
    }

    /// Waits for a snapshot that fulfils a condition, and shows the screen when none does.
    pub fn see(&self, what: &str, condition: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let snapshot = self.session.snapshot();
            if condition(&snapshot) {
                return snapshot;
            }
            if Instant::now() >= deadline {
                panic!("waited in vain for {what}, exit {:?}, on the screen:\n{}", self.session.exit(), snapshot.text());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Waits for a row that is exactly this text.
    pub fn see_row(&self, text: &str) -> Snapshot {
        self.see(&format!("the row {text:?}"), |s| s.rows.iter().any(|r| r.text() == text))
    }

    /// Starts a program of the folder.
    pub fn run(&self, shell: &Shell, name: &str) {
        self.type_line(&if shell.id == "cmd" { format!(".\\{name}.exe") } else { format!("./{name}{}", std::env::consts::EXE_SUFFIX) });
    }

    /// Waits until the shell takes input: for its prompt, and then for the answer to a sum, so
    /// the echo of the line itself cannot be taken for the answer. A shell drops what was
    /// typed before it reads, for example in the moment a pager ends. Then it is typed again,
    /// as a person would. Once, in Git Bash right after a new size, the line stood at the
    /// prompt and did not run. The cause was not found, and 200 more tries did not show it.
    /// Such a line gets its Enter. Both are printed.
    pub fn ready(&self, shell: &Shell, number: u32) {
        let line = match shell.id {
            "cmd" => format!("set /a {number}+1&echo."),
            "powershell" | "pwsh" => format!("{number}+1"),
            _ => format!("echo $(({number}+1))"),
        };
        let answer = (number + 1).to_string();
        let deadline = Instant::now() + PATIENCE;
        loop {
            let prompt = self.see("the prompt", |s| {
                // A prompt as wide as the screen leaves the cursor in the row below.
                let row = usize::from(s.cursor.row);
                let above = row.saturating_sub(usize::from(s.rows[row].runs.is_empty()));
                let text = s.rows[above].text();
                text.ends_with('>') || text.ends_with('$') || text.ends_with(&line)
            });
            if prompt.rows[usize::from(prompt.cursor.row)].text().ends_with(&line) {
                println!("note: {} did not run {line:?}, Enter pressed again", shell.id);
                self.session.key(Key::Enter, Modifiers::NONE);
            } else {
                self.type_line(&line);
            }
            let again = Instant::now() + Duration::from_secs(5);
            while Instant::now() < again {
                if self.session.snapshot().rows.iter().any(|r| r.text() == answer) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let screen = self.session.snapshot().text();
            assert!(Instant::now() < deadline, "{} takes no input, on the screen:\n{screen}", shell.id);
            println!("note: {} did not take {line:?}, typed again", shell.id);
        }
    }

    /// Waits for the end and returns the exit code and whether it was killed.
    pub fn ended(&self) -> (u32, bool) {
        loop {
            match self.events.recv_timeout(PATIENCE).expect("an event") {
                Event::Exited { code, killed } => return (code, killed),
                _ => continue,
            }
        }
    }
}

/// The shells of this PC, one after the other. Says which are missing.
pub fn installed() -> Vec<Shell> {
    let found = shells();
    let wanted: &[&str] = if cfg!(windows) { &["powershell", "pwsh", "cmd", "git-bash"] } else { &["bash"] };
    for id in wanted {
        if !found.iter().any(|s| s.id == *id) {
            println!("note: {id} is not installed, its tests are skipped");
        }
    }
    found.into_iter().filter(|s| wanted.contains(&s.id)).collect()
}

pub fn shell(id: &str) -> Option<Shell> {
    let found = installed().into_iter().find(|s| s.id == id);
    if found.is_none() {
        println!("note: {id} is not installed, skipped");
    }
    found
}

/// A shell in a folder without anything of the person in it.
pub fn clean(shell: &Shell, folder: &Path) -> Start {
    let mut start = Start::new(shell.clone(), folder);
    start.clean = true;
    // Wide, so that no prompt is exactly as wide as the screen: the line editor of Windows
    // PowerShell drops what is typed then.
    start.size = Size { columns: 160, rows: 30 };
    start.env = ["HOME", "USERPROFILE"].iter().map(|name| (name.into(), folder.as_os_str().to_owned())).collect();
    start
}

/// The tests that measure time or use much of the PC run one at a time.
pub fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The probe under another name, with its steps beside it.
pub struct Probe {
    pub program: PathBuf,
    log: PathBuf,
}

impl Probe {
    /// `claude.exe` in the folder, doing `steps`.
    pub fn put(folder: &Path, name: &str, steps: Value) -> Self {
        std::fs::create_dir_all(folder).unwrap();
        let program = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(env!("CARGO_BIN_EXE_commit-bird-term-probe"), &program).unwrap();
        std::fs::write(folder.join(format!("{name}.json")), steps.to_string()).unwrap();
        Self { program, log: folder.join(format!("{name}.log")) }
    }

    /// As npm installs a program: a batch file `claude.cmd` that starts the real one.
    #[cfg(windows)]
    pub fn put_batch(folder: &Path, name: &str, steps: Value) -> Self {
        let inner = Self::put(&folder.join("node_modules"), name, steps);
        let program = folder.join(format!("{name}.cmd"));
        let text = format!("@ECHO off\r\nSETLOCAL\r\n\"%~dp0\\node_modules\\{name}.exe\" %*\r\n");
        std::fs::write(&program, text).unwrap();
        Self { program, log: inner.log }
    }

    /// The starts so far.
    pub fn starts(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// Waits for the first start.
    pub fn started(&self) -> Value {
        wait("the program to start", || self.starts().into_iter().next())
    }
}

/// Whether a process runs, by its number.
#[cfg(windows)]
pub fn alive(id: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    // SAFETY: the handle is closed here; a process that ended cannot be opened or is signalled.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, id) else { return false };
        let running = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
        let _ = CloseHandle(process);
        running
    }
}
