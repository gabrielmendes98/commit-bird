//! A shell in a pseudo console. This is the only place that starts one.
//!
//! Every session has four threads: one reads what the shell writes, one writes and resizes,
//! one waits for the end of the shell, one sends the events. None of the calls of
//! [`Session`] waits for the shell.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::TermMode;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

use crate::cli::Run;
use crate::console;
use crate::environment;
use crate::keys::{self, Key, Modifiers};
use crate::launch::launch;
use crate::screen::{CellPoint, Effects, Screen};
use crate::shells::Shell;
use crate::snapshot::{Palette, Snapshot};
#[cfg(any(windows, target_os = "macos"))]
use crate::tree;

/// Events come at most this often.
const FRAME: Duration = Duration::from_micros(16_667);
/// How many bytes are parsed before others may use the screen.
const PIECE: usize = 8 * 1024;
/// Input that waits for a program that does not read. More is refused.
const INPUT_MAX: usize = 8 * 1024 * 1024;
/// Answers of the terminal that may wait. A program that only asks does not fill the memory.
const REPLIES_MAX: usize = 64 * 1024;
/// The largest paste.
pub(crate) const PASTE_MAX: usize = 4 * 1024 * 1024;
/// After the end of the shell: its last words are there when nothing came for this long...
const QUIET: Duration = Duration::from_millis(60);
/// ...or after this long, if something it left running goes on writing.
const LAST_WORDS: Duration = Duration::from_secs(1);
/// How long the console may take to paint for the last time and to end what is left in it...
const LAST_PAINT: Duration = Duration::from_secs(1);
/// ...and, when it was ended by force, to be gone. After that the end is reported anyway.
const CLOSING: Duration = Duration::from_secs(3);
/// A new size waits for the first text of the shell, but not longer than this.
const SILENT_START: Duration = Duration::from_secs(2);
/// The steps of one turn of the wheel that are sent to a program.
const WHEEL_MAX: u32 = 50;

/// The size of a terminal in cells. Values outside of 2 to 1000 columns and 1 to 500 rows
/// are brought into that range.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub columns: u16,
    pub rows: u16,
}

impl Default for Size {
    fn default() -> Self {
        Self { columns: 80, rows: 24 }
    }
}

impl Size {
    pub(crate) fn clamped(self) -> Self {
        Self { columns: self.columns.clamp(2, 1000), rows: self.rows.clamp(1, 500) }
    }

    fn pty(self) -> PtySize {
        PtySize { rows: self.rows, cols: self.columns, pixel_width: 0, pixel_height: 0 }
    }
}

/// What to start. [`Start::new`] fills in the usual values.
#[derive(Clone, Debug)]
pub struct Start {
    pub shell: Shell,
    /// An existing folder.
    pub cwd: PathBuf,
    pub size: Size,
    /// Variables for the shell, on top of those a new terminal window gets. The app's own
    /// (names that begin with `COMMIT_BIRD_`, `AGENT_` or `STT_`) are never
    /// passed on, also not from here.
    pub env: Vec<(OsString, OsString)>,
    /// A CLI that is started in the shell. The shell stays open when it ends.
    pub run: Option<Run>,
    /// Without the start-up files of the person and without writing the history of the
    /// shell. For a broken profile, and for tests.
    pub clean: bool,
    /// The colours of the theme, for programs that ask.
    pub palette: Palette,
}

impl Start {
    /// A shell in a folder: 80 by 24, no CLI, the person's own start-up files.
    pub fn new(shell: Shell, cwd: impl Into<PathBuf>) -> Self {
        Self {
            shell,
            cwd: cwd.into(),
            size: Size::default(),
            env: Vec::new(),
            run: None,
            clean: false,
            palette: Palette::default(),
        }
    }
}

/// Why a terminal did not start, in one sentence for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartError {
    /// The folder does not exist.
    NoFolder,
    /// The shell is not there (any more), or is not one of [`crate::shells`].
    NoShell,
    /// The CLI is not there (any more), or its path cannot be used.
    NoCli,
    /// The system refused. The text is from the system, plain and bounded.
    System(String),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoFolder => f.write_str("The folder for this terminal does not exist."),
            Self::NoShell => f.write_str("This shell was not found. Choose another one in Settings."),
            Self::NoCli => f.write_str("The program was not found. Check that it is installed."),
            Self::System(reason) => write!(f, "The terminal could not start: {reason}"),
        }
    }
}

impl std::error::Error for StartError {}

/// What a session tells. Never one per byte: changes are collected and sent at most 60 times
/// a second, and the last change is always followed by an event.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The screen changed. Take a new [`Snapshot`] when the next frame is drawn.
    Changed,
    /// The program set a title: plain text, at most 200 characters, empty when it was taken
    /// back.
    Title(String),
    /// The program rang the bell. Several in one frame are one event.
    Bell,
    /// The shell ended. This is the last event, and the last [`Snapshot`] stays available.
    Exited {
        /// The exit code of the shell.
        code: u32,
        /// The session was ended by [`Session::kill`]. The code says nothing then.
        killed: bool,
    },
}

/// How a session ended.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exit {
    pub code: u32,
    /// Ended by [`Session::kill`] and not by itself.
    pub killed: bool,
}

/// The lock of a thread that panicked is still good here: the data is replaced as a whole.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Pending {
    changed: bool,
    bell: bool,
    title: Option<String>,
    /// When an update that a program holds back is shown anyway.
    update_until: Option<Instant>,
    exit: Option<Exit>,
}

struct Core {
    screen: Screen,
    generation: u64,
}

enum Input {
    Bytes(Vec<u8>),
    Resize,
    Close,
}

struct Shared {
    core: FairMutex<Core>,
    /// A copy of `Core::generation` that can be read without the lock.
    generation: AtomicU64,
    pending: Mutex<Pending>,
    wake: Condvar,
    title: Mutex<String>,
    exit: Mutex<Option<Exit>>,
    size: Mutex<Size>,
    killed: AtomicBool,
    /// The console is closing: input that waits is dropped.
    closing: AtomicBool,
    /// The session was dropped: no more events.
    silent: AtomicBool,
    input: Mutex<Sender<Input>>,
    input_waiting: AtomicUsize,
    born: Instant,
    /// Milliseconds after `born` of the last output.
    last_output: AtomicU64,
    /// The shell has written its first text.
    spoke: AtomicBool,
    #[cfg(windows)]
    job: Mutex<Option<Arc<tree::Job>>>,
    #[cfg(target_os = "macos")]
    mac_session: Mutex<Option<tree::MacSession>>,
}

impl Shared {
    /// Changes the screen. With `true` from `change` the UI is told.
    fn change(&self, change: impl FnOnce(&mut Screen) -> bool) {
        let changed = {
            let mut core = self.core.lock();
            let changed = change(&mut core.screen);
            if changed {
                core.generation += 1;
                self.generation.store(core.generation, Ordering::Release);
            }
            changed
        };
        if changed {
            self.tell(|pending| pending.changed = true);
        }
    }

    fn tell(&self, note: impl FnOnce(&mut Pending)) {
        note(&mut lock(&self.pending));
        self.wake.notify_one();
    }

    /// Parses output, with the lock free between the pieces.
    fn output(&self, bytes: &[u8]) {
        self.last_output.store(self.born.elapsed().as_millis() as u64, Ordering::Release);
        for piece in bytes.chunks(PIECE) {
            let mut effects = Effects::default();
            let mut until = None;
            self.change(|screen| {
                effects = screen.feed(piece);
                until = screen.update_deadline();
                effects.visible
            });
            self.apply(effects, until);
        }
        if !self.spoke.load(Ordering::Acquire) && self.core.lock().screen.has_text() {
            self.spoke.store(true, Ordering::Release);
            // For a size that was asked for too early.
            let _ = lock(&self.input).send(Input::Resize);
        }
    }

    fn apply(&self, effects: Effects, update_until: Option<Instant>) {
        if !effects.replies.is_empty() && self.input_waiting.load(Ordering::Acquire) < REPLIES_MAX {
            self.send(effects.replies);
        }
        if let Some(title) = &effects.title {
            lock(&self.title).clone_from(title);
        }
        self.tell(|pending| {
            pending.update_until = update_until;
            pending.bell |= effects.bell;
            if effects.title.is_some() {
                pending.title = effects.title;
            }
        });
    }

    fn send(&self, bytes: Vec<u8>) -> bool {
        let length = bytes.len();
        if self.closing.load(Ordering::Acquire) || self.input_waiting.load(Ordering::Acquire) + length > INPUT_MAX {
            return false;
        }
        self.input_waiting.fetch_add(length, Ordering::AcqRel);
        lock(&self.input).send(Input::Bytes(bytes)).is_ok()
    }

    /// Since the last output.
    fn quiet_for(&self) -> Duration {
        let last = Duration::from_millis(self.last_output.load(Ordering::Acquire));
        self.born.elapsed().saturating_sub(last)
    }
}

/// A running terminal. Every call returns at once and may be made from any thread, the UI
/// thread included. Dropping it ends the shell and everything that was started in it.
pub struct Session {
    shared: Arc<Shared>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    process: Option<u32>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").field("process", &self.process).field("exit", &self.exit()).finish()
    }
}

impl Session {
    /// Starts a shell. This takes some tens of milliseconds: call it from a worker, not from
    /// the UI thread.
    ///
    /// `events` is called on a thread of the session, one event at a time and without a lock
    /// held. It should only pass the event on (a channel, a wake-up of the UI): while it
    /// runs, later events wait. It may call the session.
    pub fn start(start: Start, events: impl Fn(Event) + Send + 'static) -> Result<Self, StartError> {
        let system = |error: &dyn std::fmt::Display| {
            StartError::System(crate::screen::plain(&error.to_string(), 300))
        };
        if !start.shell.program.is_file() {
            return Err(StartError::NoShell);
        }
        if !start.cwd.is_dir() {
            return Err(StartError::NoFolder);
        }
        if let Some(run) = &start.run
            && !(run.cli.is_absolute() && run.cli.is_file())
        {
            return Err(StartError::NoCli);
        }
        let folder = simple(&std::path::absolute(&start.cwd).map_err(|_| StartError::NoFolder)?);
        let launch = launch(&start.shell, &folder, start.clean, start.run.as_ref())?;

        let mut command = CommandBuilder::new(&start.shell.program);
        command.args(&launch.args);
        command.cwd(&folder);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        #[cfg(target_os = "macos")]
        command.env("PATH", commit_bird_core::paths::macos_command_path());
        for (name, value) in &start.env {
            let name_ok = !name.is_empty() && !has(name, '=');
            if !name_ok || has(name, '\0') || has(value, '\0') {
                return Err(StartError::System("a variable for the terminal is not valid".into()));
            }
            command.env(name, value);
        }
        // The library starts with the variables of this process and adds those Windows
        // keeps for new programs, so both are looked through. Last, so that nothing above
        // can bring one back.
        let mut own = environment::not_shared();
        own.extend(
            command.iter_full_env_as_str().map(|(name, _)| name.into()).filter(|n: &OsString| !environment::is_shared(n)),
        );
        if start.run.is_some() {
            own.extend(command.iter_full_env_as_str().map(|(n, _)| OsString::from(n))
                .filter(|n| environment::alternate_auth(n)));
        }
        for name in own {
            command.env_remove(name);
        }
        for (name, value) in &launch.env {
            command.env(name, value);
        }
        for (name, value) in console::pager_keys() {
            if command.get_env(name).is_none() {
                command.env(name, value);
            }
        }

        let size = start.size.clamped();
        let Console { master, mut child, #[cfg(windows)] job } = open(command, size).map_err(|e| system(&e))?;
        let reader = master.try_clone_reader().map_err(|e| system(&e))?;
        let writer = master.take_writer().map_err(|e| system(&e))?;
        let killer = child.clone_killer();
        let process = child.process_id();

        let (input, inputs) = channel();
        let shared = Arc::new(Shared {
            core: FairMutex::new(Core { screen: Screen::new(size, start.palette, console::loses_wraps()), generation: 1 }),
            generation: AtomicU64::new(1),
            pending: Mutex::default(),
            wake: Condvar::new(),
            title: Mutex::default(),
            exit: Mutex::default(),
            size: Mutex::new(size),
            killed: AtomicBool::new(false),
            closing: AtomicBool::new(false),
            silent: AtomicBool::new(false),
            input: Mutex::new(input),
            input_waiting: AtomicUsize::new(0),
            born: Instant::now(),
            last_output: AtomicU64::new(0),
            spoke: AtomicBool::new(false),
            #[cfg(windows)]
            job: Mutex::new(Some(Arc::new(job))),
            #[cfg(target_os = "macos")]
            mac_session: Mutex::new(process.and_then(tree::MacSession::new)),
        });
        // From here on the session exists: if a thread cannot start, dropping it ends the shell.
        let session = Self { shared: Arc::clone(&shared), killer: Mutex::new(killer), process };
        let thread = |name: &str, body: Box<dyn FnOnce() + Send>| {
            std::thread::Builder::new().name(format!("term-{name}")).spawn(body).map_err(|e| system(&e))
        };
        let (done, all_read) = channel();
        let s = Arc::clone(&shared);
        thread("read", Box::new(move || read(&s, reader, &done)))?;
        let s = Arc::clone(&shared);
        thread("write", Box::new(move || write(&s, writer, master, size, &inputs)))?;
        let s = Arc::clone(&shared);
        thread("events", Box::new(move || notify(&s, &events)))?;
        thread(
            "wait",
            Box::new(move || {
                let code = child.wait().map_or(1, |status| status.exit_code());
                finish(&shared, code, &all_read);
            }),
        )?;
        Ok(session)
    }

    /// Sends bytes as they are: typed text (`text.as_bytes()`, UTF-8) or a sequence of the
    /// caller. Use [`Session::key`] for keys and [`Session::paste`] for the clipboard.
    ///
    /// Like every input it moves the view to the bottom and clears the selection. False when
    /// the session has ended or 8 MiB of input wait for a program that does not read.
    pub fn write(&self, bytes: &[u8]) -> bool {
        if bytes.is_empty() || !self.shared.send(bytes.to_vec()) {
            return false;
        }
        self.shared.change(|screen| screen.scroll_to_bottom() | screen.select_clear());
        true
    }

    /// Sends a key in the form the program asked for. False when the key is none of the
    /// terminal's: plain typed text (send it with [`Session::write`]), a combination without
    /// a meaning, or an ended session.
    ///
    /// On Windows, AltGr arrives as Ctrl and Alt. When the system gives a typed character
    /// for the key press (AltGr+Q is `@` or `/` on some keyboards), write that character and
    /// do not ask here.
    pub fn key(&self, key: Key, modifiers: Modifiers) -> bool {
        let application_cursor = self.mode().contains(TermMode::APP_CURSOR);
        keys::encode(key, modifiers, application_cursor).is_some_and(|bytes| self.write(&bytes))
    }

    /// Sends text from the clipboard. Control characters other than tab and new line are
    /// removed, a new line becomes Enter, and a program that asked for it is told that this
    /// is a paste ([`crate::Modes::bracketed_paste`]).
    ///
    /// Ask the person before pasting several lines, whatever the mode is: a shell runs every
    /// line but the last at once, and the console of Windows 10 takes out the marks that
    /// would tell the program it is a paste.
    ///
    /// False when there was nothing to send, the text is above 4 MiB, or the session ended.
    pub fn paste(&self, text: &str) -> bool {
        if text.is_empty() || text.len() > PASTE_MAX {
            return false;
        }
        self.write(&keys::paste(text, self.mode().contains(TermMode::BRACKETED_PASTE)))
    }

    /// Tells a program that asked for it that the terminal got or lost the focus.
    pub fn focus(&self, focused: bool) {
        if self.mode().contains(TermMode::FOCUS_IN_OUT) {
            self.shared.send(if focused { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
        }
    }

    /// Changes the size. The shell and the screen follow a moment later, with a
    /// [`Event::Changed`]. While a window is dragged, only the newest size is used. A size
    /// that comes before the first text of the shell waits for it (two seconds at most).
    pub fn resize(&self, columns: u16, rows: u16) {
        let size = Size { columns, rows }.clamped();
        let before = std::mem::replace(&mut *lock(&self.shared.size), size);
        if before != size {
            let _ = lock(&self.shared.input).send(Input::Resize);
        }
    }

    /// Moves the view over the scrollback: positive is up, to older lines. Output that comes
    /// meanwhile does not move it.
    pub fn scroll(&self, lines: i32) {
        self.shared.change(|screen| screen.scroll(lines));
    }

    /// Back to the newest line.
    pub fn scroll_to_bottom(&self) {
        self.shared.change(Screen::scroll_to_bottom);
    }

    /// The mouse wheel over a cell: positive is up. A program that reads the mouse gets the
    /// wheel, a full-screen program without it (a pager) gets arrow keys, and otherwise this
    /// is [`Session::scroll`].
    pub fn wheel(&self, lines: i32, at: CellPoint) {
        match keys::wheel(lines > 0, at.column, at.row, self.mode()) {
            Some(step) if lines != 0 => {
                self.shared.send(step.repeat(lines.unsigned_abs().min(WHEEL_MAX) as usize));
            }
            Some(_) => {}
            None => self.scroll(lines),
        }
    }

    /// Starts a selection at a cell (mouse down). Nothing is selected until it is extended.
    pub fn select_start(&self, at: CellPoint) {
        self.select(SelectionType::Simple, at);
    }

    /// Selects the word at a cell (double click). A path or an address without blanks and
    /// quotes is one word. [`Session::select_extend`] goes on word by word.
    pub fn select_word(&self, at: CellPoint) {
        self.select(SelectionType::Semantic, at);
    }

    /// Selects the line at a cell, over all rows it is wrapped to (triple click).
    /// [`Session::select_extend`] goes on line by line.
    pub fn select_line(&self, at: CellPoint) {
        self.select(SelectionType::Lines, at);
    }

    fn select(&self, kind: SelectionType, at: CellPoint) {
        self.shared.change(|screen| {
            screen.select(kind, at);
            true
        });
    }

    /// Moves the end of the selection to a cell (mouse move with the button down).
    pub fn select_extend(&self, at: CellPoint) {
        self.shared.change(|screen| screen.select_extend(at));
    }

    /// Selects everything, with the scrollback.
    pub fn select_all(&self) {
        self.shared.change(|screen| {
            screen.select_all();
            true
        });
    }

    pub fn select_clear(&self) {
        self.shared.change(Screen::select_clear);
    }

    /// The selected text, or `None` without a selection. Wrapped rows are joined to the line
    /// they are, and there is no new line at the end.
    pub fn selected_text(&self) -> Option<String> {
        self.shared.core.lock().screen.selected_text()
    }

    /// What is on the screen now.
    pub fn snapshot(&self) -> Snapshot {
        let core = self.shared.core.lock();
        core.screen.snapshot(core.generation)
    }

    /// The number the next [`Snapshot`] has. While it is the one of the last snapshot,
    /// nothing has to be drawn again. Does not wait for anything.
    pub fn generation(&self) -> u64 {
        self.shared.generation.load(Ordering::Acquire)
    }

    /// The title the program gave, plain and at most 200 characters, or an empty text. On
    /// Windows a shell starts with its own path as the title.
    pub fn title(&self) -> String {
        lock(&self.shared.title).clone()
    }

    /// The colours for programs that ask, after a change of the theme.
    pub fn set_palette(&self, palette: Palette) {
        self.shared.core.lock().screen.set_palette(palette);
    }

    /// How the shell ended, or `None` while it runs. Set before [`Event::Exited`] is sent.
    pub fn exit(&self) -> Option<Exit> {
        *lock(&self.shared.exit)
    }

    pub fn is_running(&self) -> bool {
        self.exit().is_none()
    }

    /// Process numbers of the shell and everything started in it that still runs. More than
    /// one means that a program is open in the terminal: ask before closing it. Git Bash
    /// itself is two. On macOS a pty session includes its job-control process groups.
    pub fn processes(&self) -> Vec<u32> {
        #[cfg(windows)]
        {
            let job = lock(&self.shared.job).clone();
            let hosts = tree::console_hosts();
            job.map(|job| job.ids()).unwrap_or_default().into_iter().filter(|id| !hosts.contains(id)).collect()
        }
        #[cfg(target_os = "macos")]
        return (*lock(&self.shared.mac_session)).map(tree::MacSession::ids).unwrap_or_default();
        #[cfg(not(any(windows, target_os = "macos")))]
        Vec::new()
    }

    /// Ends the shell and everything that was started in it, without asking. Returns at
    /// once; [`Event::Exited`] follows. Also a program with a window of its own ends, when
    /// it was opened from this terminal.
    pub fn kill(&self) {
        self.shared.killed.store(true, Ordering::Release);
        #[cfg(windows)]
        if let Some(job) = &*lock(&self.shared.job) {
            job.kill();
        }
        #[cfg(target_os = "macos")]
        if let Some(session) = lock(&self.shared.mac_session).take() {
            session.kill();
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(process) = self.process.filter(|_| self.is_running()) {
            // SAFETY: a signal to the process group the shell leads.
            unsafe {
                libc::kill(-(process as i32), libc::SIGKILL);
            }
        }
        if self.is_running() {
            let _ = lock(&self.killer).kill();
        }
    }

    fn mode(&self) -> TermMode {
        self.shared.core.lock().screen.mode()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shared.silent.store(true, Ordering::Release);
        self.kill();
    }
}

/// The same binary in terminal-only mode. The anonymous pipes are for
/// startup alone. Neither the key nor any terminal input appears in argv.
pub(crate) fn spawn_owner(executable: &Path, flag: &str) -> std::io::Result<std::process::Child> {
    use std::process::{Command, Stdio};
    let mut command = Command::new(executable);
    command.arg(flag).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command.spawn()
}

fn has(text: &std::ffi::OsStr, c: char) -> bool {
    text.to_string_lossy().contains(c)
}

/// `\\?\D:\x` as `D:\x`: `cmd` cannot stand in the first form.
fn simple(path: &Path) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.into(),
        _ => path.into(),
    }
}

struct Console {
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
    #[cfg(windows)]
    job: tree::Job,
}

/// Opens the pseudo console and starts the program in it, inside a job object.
#[cfg(windows)]
fn open(command: CommandBuilder, size: Size) -> Result<Console, String> {
    // One at a time: the console host of this session is the one that was not there before.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = lock(&ONE);
    let job = tree::Job::new().ok_or("Windows gave no job object.")?;
    tree::hear_ctrl_c();
    let before = tree::console_hosts();
    let pair = {
        let _search = tree::NoLibrariesFromHere::new();
        native_pty_system().openpty(size.pty()).map_err(|e| e.to_string())?
    };
    let mut hosts = tree::console_hosts();
    hosts.retain(|id| !before.contains(id));
    job.add_all(&hosts);
    let started = pair.slave.spawn_command(command).map_err(|e| e.to_string()).and_then(|mut child| {
        let inside = child.as_raw_handle().is_some_and(|handle| job.add(handle));
        if !inside {
            let _ = child.kill();
            return Err("Windows did not put it in its job object.".into());
        }
        if let Some(id) = child.process_id() {
            job.adopt(id);
        }
        Ok(child)
    });
    match started {
        Ok(child) => Ok(Console { master: pair.master, child, job }),
        Err(error) => {
            // Closing waits for the host, and the host for someone who reads. End it first.
            job.kill();
            Err(error)
        }
    }
}

#[cfg(not(windows))]
fn open(command: CommandBuilder, size: Size) -> Result<Console, String> {
    let pair = native_pty_system().openpty(size.pty()).map_err(|e| e.to_string())?;
    let child = pair.slave.spawn_command(command).map_err(|e| e.to_string())?;
    Ok(Console { master: pair.master, child })
}

/// The reading thread. It goes on until the console is closed, also when nobody looks: a
/// full pipe would stop the shell, and closing the console with it.
fn read(shared: &Shared, mut reader: Box<dyn Read + Send>, done: &Sender<()>) {
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(n) => shared.output(&buffer[..n]),
        }
    }
    let _ = done.send(());
}

/// The writing thread. It owns the console, so a resize or a close that takes long holds
/// nobody else up.
fn write(
    shared: &Shared,
    mut writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    mut size: Size,
    inputs: &Receiver<Input>,
) {
    let closing = || shared.closing.load(Ordering::Acquire);
    // A console that changes its size while it starts can keep the old height for its
    // programs: a pager then draws too few rows and drops the first keys.
    let early = || !shared.spoke.load(Ordering::Acquire) && shared.born.elapsed() < SILENT_START;
    let mut held = false;
    loop {
        let input = if held {
            match inputs.recv_timeout(SILENT_START.saturating_sub(shared.born.elapsed())) {
                Err(RecvTimeoutError::Timeout) => Ok(Input::Resize),
                other => other.map_err(|_| ()),
            }
        } else {
            inputs.recv().map_err(|_| ())
        };
        let Ok(input) = input else { break };
        match input {
            Input::Bytes(bytes) => {
                for piece in bytes.chunks(4096) {
                    if closing() || writer.write_all(piece).and_then(|()| writer.flush()).is_err() {
                        break;
                    }
                }
                shared.input_waiting.fetch_sub(bytes.len(), Ordering::AcqRel);
            }
            Input::Resize => {
                held = early();
                let wanted = *lock(&shared.size);
                if wanted != size && !held && !closing() {
                    size = wanted;
                    shared.change(|screen| {
                        screen.resize(size);
                        true
                    });
                    let _ = master.resize(size.pty());
                }
            }
            Input::Close => break,
        }
    }
    drop(writer);
    drop(master);
}

/// The end: waits for the last words of the shell, closes the console, reports.
fn finish(shared: &Shared, code: u32, all_read: &Receiver<()>) {
    let ended = Instant::now();
    let killed = || shared.killed.load(Ordering::Acquire);
    while !killed() && ended.elapsed() < LAST_WORDS && (ended.elapsed() < QUIET || shared.quiet_for() < QUIET) {
        std::thread::sleep(Duration::from_millis(5));
    }
    shared.closing.store(true, Ordering::Release);
    let _ = lock(&shared.input).send(Input::Close);
    // A console that closes paints once more and tells the programs that are left to end.
    let closed = !killed() && all_read.recv_timeout(LAST_PAINT).is_ok();
    // What is still there has no more time: the programs, and the console host with them, so
    // that closing the console does not wait for it.
    #[cfg(windows)]
    if let Some(job) = lock(&shared.job).take() {
        job.kill();
    }
    #[cfg(target_os = "macos")]
    if let Some(session) = lock(&shared.mac_session).take() {
        session.kill();
    }
    if !closed {
        let _: Result<(), RecvTimeoutError> = all_read.recv_timeout(CLOSING);
    }
    let exit = Exit { code, killed: killed() };
    *lock(&shared.exit) = Some(exit);
    shared.tell(|pending| pending.exit = Some(exit));
}

/// The thread of the events.
fn notify(shared: &Shared, events: &dyn Fn(Event)) {
    let emit = |event| {
        if !shared.silent.load(Ordering::Acquire) {
            events(event);
        }
    };
    loop {
        let mut pending = lock(&shared.pending);
        let now = loop {
            if pending.changed || pending.bell || pending.title.is_some() || pending.exit.is_some() {
                break std::mem::take(&mut *pending);
            }
            let left = pending.update_until.map(|until| until.saturating_duration_since(Instant::now()));
            pending = match left {
                Some(Duration::ZERO) => {
                    pending.update_until = None;
                    drop(pending);
                    let mut effects = Effects::default();
                    shared.change(|screen| {
                        // It may have ended, and the next one begun, since the lock was free.
                        let late = screen.update_deadline().is_some_and(|until| until <= Instant::now());
                        if late {
                            effects = screen.end_update();
                        }
                        late
                    });
                    let until = shared.core.lock().screen.update_deadline();
                    shared.apply(effects, until);
                    lock(&shared.pending)
                }
                Some(left) => shared.wake.wait_timeout(pending, left).map_or_else(|e| e.into_inner().0, |r| r.0),
                None => shared.wake.wait(pending).unwrap_or_else(PoisonError::into_inner),
            };
        };
        if now.exit.is_none() && now.update_until.is_some() {
            let until = now.update_until;
            pending.update_until = until;
        }
        drop(pending);
        if let Some(title) = now.title {
            emit(Event::Title(title));
        }
        if now.bell {
            emit(Event::Bell);
        }
        if now.changed {
            emit(Event::Changed);
        }
        if let Some(exit) = now.exit {
            emit(Event::Exited { code: exit.code, killed: exit.killed });
            return;
        }
        // Whatever comes now is in the next event.
        std::thread::sleep(FRAME);
    }
}
