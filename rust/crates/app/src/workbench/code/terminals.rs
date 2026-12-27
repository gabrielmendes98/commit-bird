//! The live terminals of the Code page. They are in the `Store` beside its state, because the
//! state is cloned for every frame.
//!
//! Events of all terminals go through one channel to one task on the UI thread:
//! - New output touches neither the state nor the store. It only calls what the view of the
//!   terminal registered with [`Store::on_terminal_output`], and only while that terminal is the
//!   one on the open page. At most one such message per terminal waits in the channel.
//! - A title, a bell and the end of a shell change the [`Tab`]. Titles are collected for half a
//!   second, because some programs animate theirs.
//! - During Meeting focus nothing is drawn and nobody is called. What ended or rang is said once
//!   after it.
//!
//! An event of a terminal that was closed or started again is dropped: every start has a number.
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use commit_bird_core::workbench::new_id;
use commit_bird_term::{Cli, Event, Run, Start, Task, service::Location};

use super::*;

/// The live terminal of the app.
pub type Live = commit_bird_term::service::Client;

/// What the view of a terminal registers: it draws itself again, usually
/// `view.update(cx, |_, cx| cx.notify())`.
pub type OutputListener = Rc<dyn Fn(&mut App)>;

/// How often it is looked whether a program is open in a terminal.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// A CLI that ends earlier did not start well and wrote nothing.
const WORKED_AFTER: Duration = Duration::from_secs(3);
/// A CLI counts as running for this long before it was seen: a shell needs a moment to start it.
const CLI_STARTS: Duration = Duration::from_secs(15);
/// Titles are written to the state this often at most.
const TITLE_EVERY: Duration = Duration::from_millis(500);
/// How long closing waits for the programs of a session to be gone.
const GONE_WITHIN: Duration = Duration::from_secs(5);
const TITLE_MAX: usize = 80;

/// What the registry needs of a terminal. The tests have one without a process.
pub trait Terminal: Send + Sync + 'static {
    /// Ends the shell and everything started in it. Returns at once.
    fn kill(&self);
    /// The shell and everything started in it. Looks through all processes: not for the UI
    /// thread.
    fn process_count(&self) -> usize;
    fn is_running(&self) -> bool;
}

impl Terminal for Live {
    fn kill(&self) {
        Live::kill(self);
    }

    fn process_count(&self) -> usize {
        self.processes().len()
    }

    fn is_running(&self) -> bool {
        Live::is_running(self)
    }
}

/// How a shell ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ended {
    pub code: u32,
    /// Ended by the app; the code says nothing then.
    pub killed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Signal {
    Output,
    Title(String),
    Bell,
    Exited(Ended),
}

/// A signal and the start it belongs to.
#[derive(Clone, Debug)]
pub(super) struct Heard {
    tab: String,
    run: u64,
    signal: Signal,
}

/// What a signal asks of the store.
#[derive(Default)]
pub(super) struct Answer {
    /// The state changed and the pages are drawn again.
    pub(super) changed: bool,
    /// The views that draw their terminal again.
    pub(super) views: Vec<OutputListener>,
    /// The shell ended.
    pub(super) ended: bool,
    /// A session whose work is read, because a program in it ended.
    pub(super) read: Option<String>,
    /// [`Terminals::write_titles`] has to be called in half a second.
    pub(super) titles: bool,
}

struct Entry<T> {
    terminal: Arc<T>,
    run: u64,
    /// The processes of the shell alone.
    own: usize,
    started: Instant,
    /// A program was seen in it.
    seen: bool,
    /// Since when one is open without a break.
    open_since: Option<Instant>,
    /// The CLI of the tab is noted as an author of the session.
    noted: bool,
}

struct Current {
    lifetime: Arc<()>,
    run: u64,
    /// An output message of this start waits in the channel.
    waiting: Arc<AtomicBool>,
}

/// What happened during Meeting focus.
#[derive(Default)]
struct Quiet {
    rang: BTreeSet<String>,
    ended: BTreeSet<String>,
    read: BTreeSet<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct FocusEnded {
    /// The one message about the terminals.
    pub(super) text: Option<String>,
    /// Sessions whose work is read now.
    pub(super) read: Vec<String>,
}

pub struct Terminals<T: Terminal = Live> {
    live: BTreeMap<String, Entry<T>>,
    /// The newest start of every tab, also while it is being made.
    current: BTreeMap<String, Current>,
    runs: u64,
    sender: async_channel::Sender<Heard>,
    /// Taken by the one task that reads the events.
    receiver: Option<async_channel::Receiver<Heard>>,
    views: BTreeMap<String, Vec<Weak<dyn Fn(&mut App)>>>,
    titles: BTreeMap<String, String>,
    titles_wait: bool,
    quiet: Quiet,
    /// The tab whose grid has the keyboard.
    cursor: Option<String>,
    looking: bool,
    /// The programs are being counted for the question before quitting.
    asking: bool,
    /// Output messages that came through, for the checks.
    outputs: u64,
}

impl<T: Terminal> Default for Terminals<T> {
    fn default() -> Self {
        let (sender, receiver) = async_channel::unbounded();
        Self {
            live: BTreeMap::new(),
            current: BTreeMap::new(),
            runs: 0,
            sender,
            receiver: Some(receiver),
            views: BTreeMap::new(),
            titles: BTreeMap::new(),
            titles_wait: false,
            quiet: Quiet::default(),
            cursor: None,
            looking: false,
            asking: false,
            outputs: 0,
        }
    }
}

impl<T: Terminal> Terminals<T> {
    pub fn get(&self, tab: &str) -> Option<Arc<T>> {
        self.live.get(tab).map(|e| Arc::clone(&e.terminal))
    }

    /// A new start in `tab`: its number, and where its terminal sends what happens.
    pub(super) fn begin(&mut self, tab: &str) -> (u64, impl Fn(Signal) + Send + 'static) {
        self.runs += 1;
        let (run, waiting) = (self.runs, Arc::new(AtomicBool::new(false)));
        self.current.insert(tab.into(), Current { lifetime: Arc::new(()), run, waiting: Arc::clone(&waiting) });
        let (sender, tab) = (self.sender.clone(), tab.to_string());
        let send = move |signal: Signal| {
            // One message says that there is output; more would only fill the channel.
            if signal == Signal::Output && waiting.swap(true, Ordering::AcqRel) {
                return;
            }
            let _ = sender.try_send(Heard { tab: tab.clone(), run, signal });
        };
        (run, send)
    }

    /// Keeps a started terminal. One whose tab was closed or started again meanwhile is ended.
    pub(super) fn insert(&mut self, tab: &str, run: u64, terminal: T, own: usize) -> Result<(), Arc<T>> {
        let terminal = Arc::new(terminal);
        if self.current.get(tab).is_none_or(|c| c.run != run) {
            terminal.kill();
            return Err(terminal);
        }
        if let Some(older) = self.live.insert(tab.into(), Entry { terminal, run, own, started: Instant::now(), seen: false, open_since: None, noted: false }) {
            older.terminal.kill();
        }
        Ok(())
    }

    /// Ends a terminal and forgets it. Views may still hold it: it is killed, not only dropped.
    pub(super) fn remove(&mut self, tab: &str) -> Option<Arc<T>> {
        self.current.remove(tab);
        self.views.remove(tab);
        self.titles.remove(tab);
        if self.cursor.as_deref() == Some(tab) {
            self.cursor = None;
        }
        let entry = self.live.remove(tab)?;
        entry.terminal.kill();
        Some(entry.terminal)
    }

    /// The events of all terminals, for the one task that reads them.
    pub(super) fn take_events(&mut self) -> Option<async_channel::Receiver<Heard>> {
        self.receiver.take()
    }

    /// Ends all of them, when the app quits.
    pub(super) fn end_all(&mut self) {
        for entry in self.live.values() {
            entry.terminal.kill();
        }
        self.live.clear();
        self.current.clear();
    }

    pub(super) fn set_cursor(&mut self, tab: Option<String>) {
        self.cursor = tab;
    }

    /// The cursor is in the grid of this tab, or left it. The order in which two views say so
    /// does not matter.
    fn cursor_moved(&mut self, tab: &str, inside: bool) {
        if inside {
            self.cursor = Some(tab.into());
        } else if self.cursor.as_deref() == Some(tab) {
            self.cursor = None;
        }
    }

    /// Whether the grid on the page has the cursor. The tab has to be there still.
    pub(super) fn has_cursor(&self, code: &CodeState) -> bool {
        self.cursor.is_some() && self.cursor == code.active && self.cursor.as_deref().is_some_and(|tab| code.tab(tab).is_some())
    }

    pub(super) fn listen(&mut self, tab: &str, draw: OutputListener) -> OutputListener {
        let views = self.views.entry(tab.into()).or_default();
        views.retain(|v| v.strong_count() > 0);
        views.push(Rc::downgrade(&draw));
        draw
    }

    /// Takes in a signal. `page`: the Code page is open. During Meeting focus the state is kept
    /// right, and nothing is asked for.
    pub(super) fn hear(&mut self, code: &mut CodeState, heard: Heard, page: bool, focus: bool) -> Answer {
        let mut answer = Answer::default();
        let Heard { tab: id, run, signal } = heard;
        let Some(current) = self.current.get(&id).filter(|c| c.run == run) else { return answer };
        if signal == Signal::Output {
            // Cleared first: what is written from now on sends a new message.
            current.waiting.store(false, Ordering::Release);
            self.outputs += 1;
            if page && !focus && code.active.as_deref() == Some(id.as_str()) {
                answer.views = self.views.get(&id).into_iter().flatten().filter_map(Weak::upgrade).collect();
            }
            return answer;
        }
        let on_page = page && !focus && code.active.as_deref() == Some(id.as_str());
        let Some(tab) = code.tab_mut(&id) else { return answer };
        match signal {
            Signal::Output => {}
            Signal::Title(title) => {
                self.titles.insert(id, title);
                answer.titles = !std::mem::replace(&mut self.titles_wait, true);
            }
            Signal::Bell => {
                if focus {
                    self.quiet.rang.insert(id);
                }
                if !on_page && !tab.bell {
                    tab.bell = true;
                    answer.changed = !focus;
                }
            }
            Signal::Exited(ended) => {
                (tab.running, tab.program, tab.starting, tab.exit) = (false, false, false, Some(ended));
                let session = tab.session.clone();
                answer.ended = true;
                if focus {
                    self.quiet.ended.insert(id);
                    self.quiet.read.insert(session);
                } else {
                    (answer.changed, answer.read) = (true, Some(session));
                }
            }
        }
        answer
    }

    /// Writes the collected titles to the tabs. True when one changed.
    pub(super) fn write_titles(&mut self, code: &mut CodeState) -> bool {
        self.titles_wait = false;
        let mut changed = false;
        for (id, said) in std::mem::take(&mut self.titles) {
            if let Some(tab) = code.tab_mut(&id) {
                let title = tab_title(&tab.name, &said);
                changed |= tab.title != title;
                tab.title = title;
            }
        }
        changed
    }

    /// The running terminals, to count their processes on a worker.
    pub(super) fn running(&self) -> Vec<(String, u64, Arc<T>)> {
        self.live.iter().filter(|(_, e)| e.terminal.is_running()).map(|(id, e)| (id.clone(), e.run, Arc::clone(&e.terminal))).collect()
    }

    /// Takes in what [`count`] found. Returns whether a tab changed, and the sessions in which a
    /// program ended.
    pub(super) fn counted(&mut self, code: &mut CodeState, counts: &[(String, u64, usize)], focus: bool) -> (bool, Vec<String>) {
        let (mut changed, mut read) = (false, Vec::new());
        for (id, run, count) in counts {
            let Some(entry) = self.live.get_mut(id).filter(|e| e.run == *run) else { continue };
            let Some(tab) = code.tab_mut(id).filter(|t| t.running) else { continue };
            let open = *count > entry.own;
            entry.seen |= open;
            entry.open_since = if open { entry.open_since.or_else(|| Some(Instant::now())) } else { None };
            let starts = matches!(tab.kind, TabKind::Cli(_)) && !entry.seen && entry.started.elapsed() < CLI_STARTS;
            let program = open || starts;
            if std::mem::replace(&mut tab.program, program) == program {
                continue;
            }
            changed = true;
            if !program {
                let session = tab.session.clone();
                if matches!(tab.kind, TabKind::Cli(_)) && code.folder(&session).is_some() {
                    code.finished_clis.insert(id.clone());
                }
                if focus {
                    self.quiet.ended.insert(id.clone());
                    self.quiet.read.insert(session);
                } else if !read.contains(&session) {
                    read.push(session);
                }
            }
        }
        (changed && !focus, read)
    }

    /// The CLIs that have been open for `after`, with their sessions, each once for a start. One
    /// that ended at once, as without a sign-in, is no author of the changes.
    pub(super) fn authors(&mut self, code: &CodeState, after: Duration) -> Vec<(String, CliKind)> {
        let worked = |(id, entry): (&String, &mut Entry<T>)| {
            let tab = code.tab(id)?;
            let TabKind::Cli(kind) = tab.kind else { return None };
            let new = !entry.noted && entry.open_since.is_some_and(|since| since.elapsed() >= after);
            entry.noted |= new;
            new.then(|| (tab.session.clone(), kind))
        };
        self.live.iter_mut().filter_map(worked).collect()
    }

    /// Meeting focus ended: one message for everything that ended or rang.
    pub(super) fn focus_ended(&mut self, code: &mut CodeState) -> FocusEnded {
        let Quiet { mut rang, ended, read } = std::mem::take(&mut self.quiet);
        rang.retain(|id| !ended.contains(id) && code.tab(id).is_some());
        let name = |ids: &BTreeSet<String>| {
            let tab = code.tab(ids.first()?)?;
            if code.folder(&tab.session).is_some() { return Some(tab.name.clone()); }
            let number = code.sessions.iter().find(|s| s.id == tab.session)?.ticket_number;
            Some(format!("{} for ticket {number}", tab.name))
        };
        let text = match (ended.len(), rang.len()) {
            (0, 0) => None,
            (1, 0) => name(&ended).map(|n| format!("{n} ended.")),
            (0, 1) => name(&rang).map(|n| format!("{n} asks for you.")),
            (n, 0) => Some(format!("{n} terminals ended.")),
            (0, n) => Some(format!("{n} terminals ask for you.")),
            (a, b) => Some(format!("{} terminals ended or ask for you.", a + b)),
        };
        code.clear_bell();
        FocusEnded { text, read: read.into_iter().collect() }
    }
}

/// How many processes run in each terminal. Not for the UI thread.
pub(super) fn count<T: Terminal>(running: Vec<(String, u64, Arc<T>)>) -> Vec<(String, u64, usize)> {
    running.into_iter().map(|(id, run, terminal)| (id, run, terminal.process_count())).collect()
}

/// Waits until nothing of these terminals runs, so that their folders are free.
pub(super) fn wait_until_gone<T: Terminal>(ending: &[Arc<T>]) {
    let until = Instant::now() + GONE_WITHIN;
    while Instant::now() < until && ending.iter().any(|t| t.is_running() || t.process_count() > 0) {
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// In how many terminals a program runs.
pub(super) fn open_programs(code: &CodeState) -> usize {
    code.tabs.iter().filter(|t| t.running && t.program).count()
}

/// The title of a tab. Windows gives a shell its own path as the title, which says nothing.
fn tab_title(name: &str, said: &str) -> String {
    let said = short_line(said, TITLE_MAX);
    let program = said.to_ascii_lowercase().ends_with(".exe") && said.contains(['\\', '/']);
    if said.is_empty() || program { name.into() } else { said }
}

/// What Quit does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum QuitStep {
    /// No terminal runs: as before there were any.
    Quit,
    /// Programs may run: they are counted first.
    Count,
    /// It was asked already: the window with the question comes to the front.
    ShowAgain,
    /// They are being counted.
    Nothing,
}

pub(super) fn quit_step(asked: bool, counting: bool, terminals: bool) -> QuitStep {
    match (asked, counting, terminals) {
        (true, _, _) => QuitStep::ShowAgain,
        (_, true, _) => QuitStep::Nothing,
        (_, _, true) => QuitStep::Count,
        _ => QuitStep::Quit,
    }
}

// ---------- starting one ----------

/// The CLIs and shells of this PC, as the state keeps them. Reads the disk.
pub fn find_programs() -> Programs {
    let clis = CliKind::ALL.into_iter().map(|kind| CliInfo { kind, path: commit_bird_term::find_cli(term_cli(kind)) }).collect();
    let shells = commit_bird_term::shells().into_iter().map(|s| ShellInfo { id: s.id.into(), name: s.name }).collect();
    Programs { clis, shells }
}

fn term_cli(kind: CliKind) -> Cli {
    match kind {
        CliKind::Claude => Cli::ClaudeCode,
        CliKind::Codex => Cli::Codex,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Opening {
    New,
    Restart,
    Reconnect,
}

struct Launch {
    review: Option<String>,
    folder: PathBuf,
    /// The id of the shell the person chose; the first one when it is not there.
    shell: Option<String>,
    cli: Option<(CliKind, Task)>,
    place: Place,
}

/// Validate at dispatch time, after the account check. The tab might have
/// been closed or its branch might have advanced while waiting for the CLI.
struct LaunchCheck {
    lifetime: std::sync::Weak<()>,
    parallel: Option<ProjectFolder>,
    heads: Vec<(PathBuf, String)>,
}

impl LaunchCheck {
    fn verify(self, place: &Place) -> Result<(), String> {
        if self.parallel.is_some() || !self.heads.is_empty() {
            let git = place.git().ok_or("Install Git to verify the checkout, then retry.")?;
            let cancel = commit_bird_platform::git::Cancel::new();
            if let Some(folder) = self.parallel {
                folder.tree(&place.dir)?.verify_launch(&git, &cancel)?;
            }
            for (path, expected) in self.heads {
                if git.head(&path, &cancel).ok().flatten().as_ref() != Some(&expected) {
                    return Err("The reviewed commit changed or is unavailable. Check the branch and review again.".into());
                }
            }
        }
        self.lifetime.upgrade().ok_or("This terminal was closed.")?;
        Ok(())
    }
}

struct Launched {
    review: Option<String>,
    terminal: Live,
    /// The name of the shell.
    shell: String,
    own: usize,
}

impl Launch {
    /// Account checks and checkout validation run off the UI thread.
    fn run(self, location: Location, opening: Opening, check: LaunchCheck, send: impl Fn(Signal) + Send + 'static) -> Result<Launched, String> {
        let reconnect = opening == Opening::Reconnect || location.exists();
        let wanted = location.shell().or(self.shell);
        let mut shells = commit_bird_term::shells();
        let at = shells.iter().position(|s| Some(s.id) == wanted.as_deref()).unwrap_or(0);
        if shells.is_empty() {
            return Err("No shell was found on this PC.".into());
        }
        let shell = shells.swap_remove(at);
        // Git Bash starts a second process of itself.
        let (name, own) = (shell.name.clone(), if shell.id == "git-bash" { 2 } else { 1 });
        if !self.folder.is_dir() {
            return Err("This folder is no longer available. Check the path in Projects.".into());
        }
        let events = move |event| {
            send(match event {
                Event::Changed => Signal::Output,
                Event::Title(title) => Signal::Title(title),
                Event::Bell => Signal::Bell,
                Event::Exited { code, killed } => Signal::Exited(Ended { code, killed }),
            });
        };
        if reconnect {
            check.verify(&self.place)?;
            let terminal = Live::attach(location, events)
                .map_err(|_| "The previous terminal is unavailable. No command was repeated.".to_string())?;
            return Ok(Launched { terminal, shell: name, own, review: None });
        }
        let mut start = Start::new(shell, self.folder);
        if let Some((kind, task)) = self.cli {
            let cli = commit_bird_term::find_cli(term_cli(kind)).ok_or_else(|| format!("{} was not found. Install it, or open a terminal without it.", kind.label()))?;
            commit_bird_term::verify_subscription(&cli, term_cli(kind), &start.cwd)?;
            // A shell profile could otherwise inject different API credentials
            // between the CLI account probe and the task. Plain shells keep theirs.
            start.clean = true;
            start.run = Some(Run { cli, kind: term_cli(kind), task });
        }
        if let Some(data) = self.place.data() {
            // An automated run: no start-up files, no history and no git settings of the person.
            start.clean = true;
            start.env = vec![("HOME".into(), data.into()), ("GIT_CONFIG_GLOBAL".into(), data.join("gitconfig").into()), ("GIT_CONFIG_NOSYSTEM".into(), "1".into())];
        }
        check.verify(&self.place)?;
        let executable = std::env::current_exe().map_err(|e| e.to_string())?;
        let terminal = Live::spawn(&executable, Some(location), start, events).map_err(|e| e.to_string())?;
        Ok(Launched { terminal, shell: name, own, review: self.review })
    }
}

// ---------- the store ----------

impl Store {
    /// The live terminal of a tab, for the view that draws it and sends it keys. `None` while it
    /// is being started.
    pub fn terminal(&self, tab: &str) -> Option<Arc<Live>> {
        self.terminals.get(tab)
    }

    /// The shell can outlive the CLI. Check both the tab and the actual session before handing off instructions.
    pub(crate) fn handoff_shell_size(&self, id: &str, session: &Arc<Live>) -> Option<(usize, Cli, PathBuf)> {
        let code = &self.state.workbench.code;
        if self.state.page != Page::Code || self.state.focus_active() || self.state.stealth || code.active.as_deref() != Some(id) {
            return None;
        }
        let tab = code.tab(id)?;
        let entry = self.terminals.live.get(id)?;
        let TabKind::Cli(kind) = tab.kind else { return None };
        let (folder, _) = self.workbench.as_ref()?.terminal_folder(code, &tab.session).ok()?;
        (tab.running && tab.program && Arc::ptr_eq(&entry.terminal, session)).then_some((entry.own, term_cli(kind), folder))
    }

    /// Calls `draw` when there is new output in this tab, at most 60 times a second, and only
    /// while it is the one on the open page. The view keeps what this returns; dropping it ends
    /// the calls. `draw` must not change the store.
    pub fn on_terminal_output(&mut self, tab: &str, draw: impl Fn(&mut App) + 'static) -> OutputListener {
        self.terminals.listen(tab, Rc::new(draw))
    }

    /// The view says when its grid gets and loses the keyboard.
    pub fn terminal_cursor(&mut self, tab: &str, inside: bool) {
        self.terminals.cursor_moved(tab, inside);
    }

    /// Whether the keys of the workspace window belong to a terminal: the Code page is open, no
    /// Meeting focus, and the grid of the open tab has the cursor. Worked out anew every time, so
    /// it cannot be left over from a tab that is gone.
    pub fn terminal_has_cursor(&self) -> bool {
        self.state.page == Page::Code && !self.state.focus_active() && self.terminals.has_cursor(&self.state.workbench.code)
    }

    /// Output messages so far and how often each live screen changed, for the checks.
    pub fn terminal_counts(&self) -> (u64, BTreeMap<String, u64>) {
        (self.terminals.outputs, self.terminals.live.iter().map(|(id, e)| (id.clone(), e.terminal.generation())).collect())
    }

    pub(super) fn open_cli(&mut self, session: &str, plan_only: bool, cx: &mut Context<Self>) -> Result<(), String> {
        let code = &self.state.workbench.code;
        let author = code.session(session).and_then(|s| s.author_cli.as_deref()).and_then(|names| names.split(',').next()).and_then(CliKind::named);
        let saved = self.workbench.as_ref().and_then(|w| w.settings.code_cli.as_deref()).and_then(CliKind::named);
        let wanted = code.cli.or(author).or(saved);
        let kind = pick_cli(wanted, &code.clis).ok_or_else(|| match wanted.filter(|_| code.clis.iter().any(|c| c.path.is_some())) {
            Some(kind) => format!("{} was not found. Install it, or start the other tool from the + menu.", kind.label()),
            None => "Claude Code and Codex were not found. Install one, then check again, or open a terminal without it.".to_string(),
        })?;
        self.open_terminal(session, Some(kind), if plan_only { Task::Plan } else { Task::Work }, None, cx)
    }

    /// Opens a tab in the folder of a session and starts a shell in it, with a CLI when `cli`
    /// says so.
    pub(super) fn open_terminal(&mut self, session: &str, cli: Option<CliKind>, task: Task, review: Option<String>, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(w) = self.workbench.as_ref() else { return Ok(()) };
        let place = w.place();
        self.state.workbench.code.allow_launch(session)?;
        let (folder, shell) = w.terminal_folder(&self.state.workbench.code, session)?;
        let wanted = shell.or_else(|| w.settings.shell.clone());
        let code = &mut self.state.workbench.code;
        let shell = pick_shell(wanted.as_deref(), &code.shells).or(wanted);
        let name = match cli {
            Some(kind) => kind.label().to_string(),
            None => code.shells.iter().find(|s| Some(&s.id) == shell.as_ref()).map_or_else(|| "Terminal".into(), |s| s.name.clone()),
        };
        let tab = Tab {
            id: new_id(),
            session: session.into(),
            title: name.clone(),
            name,
            kind: cli.map_or(TabKind::Shell, TabKind::Cli),
            starting: true,
            running: true,
            program: cli.is_some(),
            exit: None,
            started_at: now_ms(),
            bell: false,
        };
        let id = tab.id.clone();
        code.tabs.push(tab);
        // A ticket may finish creating in the background while a project is in front.
        if code.direct.as_deref().is_none_or(|current| current == session) {
            code.select(&id);
        }
        let task = if code.folder(session).is_some() { Task::Open } else { task };
        self.launch(id, Launch { review, folder, shell, cli: cli.map(|kind| (kind, task)), place }, Opening::New, cx);
        Ok(())
    }

    /// Only validated tabs with a matching local service may come back to life.
    /// Legacy layouts and a cold machine boot must never run a shell or CLI here.
    pub(crate) fn reconnect_terminals(&mut self, cx: &mut Context<Self>) {
        let Some(w) = &self.workbench else { return };
        let ids: Vec<_> = self.state.workbench.code.tabs.iter()
            .filter(|t| !t.running && !t.starting && !self.terminals.current.contains_key(&t.id))
            .filter(|t| Location::new(&w.dir, &t.id, String::new()).is_ok_and(|l| l.exists()))
            .map(|t| t.id.clone()).collect();
        for id in ids {
            let _ = self.reopen(&id, Opening::Reconnect, Task::Open, cx);
        }
    }

    pub(super) fn restart_tab(&mut self, id: &str, task: Task, cx: &mut Context<Self>) -> Result<(), String> {
        self.reopen(id, Opening::Restart, task, cx)
    }

    fn reopen(&mut self, id: &str, opening: Opening, task: Task, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(w) = self.workbench.as_ref() else { return Ok(()) };
        let code = &mut self.state.workbench.code;
        let Some(tab) = code.tab(id).cloned() else { return Ok(()) };
        code.allow_launch(&tab.session)?;
        if tab.running {
            return Err("This terminal is still running.".into());
        }
        let place = w.place();
        let (folder, wanted) = w.terminal_folder(code, &tab.session)?;
        let shell = pick_shell(wanted.as_deref().or(w.settings.shell.as_deref()), &code.shells);
        code.finished_clis.remove(id);
        // The first message was sent already. The person goes on from what is there.
        let cli = match tab.kind {
            TabKind::Cli(kind) => Some((kind, task)),
            TabKind::Shell => None,
        };
        if let Some(tab) = code.tab_mut(id) {
            (tab.starting, tab.running, tab.program, tab.exit, tab.started_at) = (true, true, cli.is_some(), None, now_ms());
            tab.title.clone_from(&tab.name);
        }
        self.launch(id.into(), Launch { review: None, folder, shell, cli, place }, opening, cx);
        Ok(())
    }

    /// Starts the shell of a tab on a worker. `fresh`: the tab goes away when that fails.
    fn launch(&mut self, tab: String, launch: Launch, opening: Opening, cx: &mut Context<Self>) {
        if opening != Opening::Reconnect {
            self.save_sessions();
        }
        self.read_events(cx);
        let Some(w) = self.workbench.as_ref() else { return };
        let cli = launch.cli.is_some();
        let (run, send) = self.terminals.begin(&tab);
        let state = &self.state.workbench;
        let session = state.code.tab(&tab).map(|t| t.session.as_str()).unwrap_or_default();
        let parallel = state.code.folder(session).filter(|f| f.isolated.is_some()).cloned();
        let scope = serde_json::to_string(&(session, &launch.folder, launch.cli.map(|(kind, _)| kind)));
        let location = scope.map_err(|_| "This terminal folder cannot be saved.".to_string())
            .and_then(|scope| Location::new(&w.dir, &tab, scope).map_err(|e| e.to_string()));
        let heads = launch.review.as_ref().map(|id| super::pair::review_heads(state, session, id)).transpose();
        let lifetime = Arc::downgrade(&self.terminals.current[&tab].lifetime);
        let running = w.runtime().spawn_blocking(move || {
            launch.run(location?, opening, LaunchCheck { lifetime, parallel, heads: heads?.unwrap_or_default() }, send)
        });
        cx.spawn(async move |this, cx| {
            let result = running.await.unwrap_or_else(|_| Err("It stopped while it was starting.".into()));
            let _ = this.update(cx, |store, cx| store.launched(&tab, run, cli, opening, result, cx));
        })
        .detach();
    }

    fn launched(&mut self, id: &str, run: u64, cli: bool, opening: Opening, result: Result<Launched, String>, cx: &mut Context<Self>) {
        let code = &mut self.state.workbench.code;
        match result {
            Ok(Launched { terminal, shell, own, review }) => {
                let running = Terminal::is_running(&terminal);
                // The tab was closed meanwhile.
                if self.terminals.insert(id, run, terminal, own).is_err() {
                    return;
                }
                let Some(tab) = code.tab_mut(id) else { return drop(self.terminals.remove(id)) };
                (tab.starting, tab.running) = (false, running);
                if !cli && tab.name != shell {
                    if tab.title == tab.name {
                        tab.title.clone_from(&shell);
                    }
                    tab.name = shell;
                }
                let session = tab.session.clone();
                // A failed launch or a tab closed during startup must leave the review retryable.
                if running && let Some(review) = review && let Some(w) = self.workbench.as_mut()
                    && let Err(error) = w.mark_sent(&mut self.state.workbench, &session, &review)
                {
                    self.workbench_message(Message::error(format!("Terminal opened, but the review status could not be saved. {error}")), cx);
                }
                self.look_at_programs(cx);
                let _ = self.read_work(&session, cx);
            }
            Err(error) => {
                let current = self.terminals.current.get(id).is_some_and(|c| c.run == run);
                if !current {
                    return;
                }
                if opening == Opening::New {
                    self.terminals.remove(id);
                    code.remove_tab(id);
                    // A session switch can already have saved the starting tab.
                    self.save_sessions();
                } else if let Some(tab) = code.tab_mut(id) {
                    (tab.starting, tab.running, tab.program) = (false, false, false);
                    if opening == Opening::Reconnect { tab.started_at = 0; }
                }
                if opening != Opening::Reconnect {
                    self.workbench_message(Message::error(format!("The terminal did not open. {error}")), cx);
                }
            }
        }
        self.code_changed(cx);
    }

    /// The one task that reads the events of all terminals.
    fn read_events(&mut self, cx: &mut Context<Self>) {
        let Some(events) = self.terminals.take_events() else { return };
        cx.spawn(async move |this, cx| {
            while let Ok(heard) = events.recv().await {
                let Ok(views) = this.update(cx, |store, cx| store.terminal_event(heard, cx)) else { return };
                // Outside of the store, so that a view may read it.
                if !views.is_empty() {
                    cx.update(|cx| views.iter().for_each(|draw| draw(cx)));
                }
            }
        })
        .detach();
    }

    fn terminal_event(&mut self, heard: Heard, cx: &mut Context<Self>) -> Vec<OutputListener> {
        let (page, focus) = (self.state.page == Page::Code, self.state.focus_active());
        let alert = match heard.signal {
            Signal::Bell => self.project_alert(&heard.tab, true),
            Signal::Exited(_) => self.project_alert(&heard.tab, false),
            _ => None,
        };
        let answer = self.terminals.hear(&mut self.state.workbench.code, heard, page, focus);
        if answer.changed && let Some(text) = alert {
            self.workbench_message(Message::info(text), cx);
        }
        if answer.titles {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TITLE_EVERY).await;
                let _ = this.update(cx, |store, cx| {
                    if store.terminals.write_titles(&mut store.state.workbench.code) {
                        store.code_changed(cx);
                    }
                });
            })
            .detach();
        }
        if answer.ended {
            self.correct_quit(cx);
        }
        if let Some(session) = answer.read {
            let _ = self.read_work(&session, cx);
        }
        if answer.changed {
            self.code_changed(cx);
        }
        answer.views
    }

    /// Looks once a second whether programs are open in the terminals, while there are any.
    fn look_at_programs(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.terminals.looking, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK_EVERY).await;
                let counting = this.update(cx, |store, _| {
                    let running = store.terminals.running();
                    let handle = store.workbench.as_ref().map(|w| w.runtime().handle().clone()).filter(|_| !running.is_empty());
                    store.terminals.looking = handle.is_some();
                    handle.map(|h| h.spawn_blocking(move || count(running)))
                });
                let Ok(Some(counting)) = counting else { return };
                let Ok(counts) = counting.await else { continue };
                if this.update(cx, |store, cx| store.programs_counted(&counts, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    // The shell generally survives a CLI exit. A terminal bell is an attention
    // signal, never proof that an agent succeeded or even finished its task.
    fn project_alert(&self, id: &str, bell: bool) -> Option<String> {
        if self.state.stealth || self.state.focus_active() { return None; }
        let w = &self.state.workbench;
        let tab = w.code.tab(id)?;
        let f = w.code.folder(&tab.session).filter(|f| f.workspace == w.active_workspace)?;
        let TabKind::Cli(kind) = tab.kind else { return None };
        if !tab.program || w.code.finished_clis.contains(id) { return None; }
        let what = if bell { "needs attention" } else { "exited" };
        Some(format!("{} {what} in {}.", kind.label(), f.name))
    }

    fn programs_counted(&mut self, counts: &[(String, u64, usize)], cx: &mut Context<Self>) {
        let focus = self.state.focus_active();
        let watching: Vec<_> = counts.iter().filter_map(|(id, run, count)| {
            let entry = self.terminals.live.get(id)?;
            if *run != entry.run || *count > entry.own { return None; }
            self.project_alert(id, false).map(|text| (id, text))
        }).collect();
        let (changed, read) = self.terminals.counted(&mut self.state.workbench.code, counts, focus);
        for (id, text) in watching {
            if self.state.workbench.code.tab(id).is_some_and(|t| !t.program) {
                self.workbench_message(Message::info(text), cx);
            }
        }
        let authors = self.terminals.authors(&self.state.workbench.code, WORKED_AFTER);
        let noted = !authors.is_empty();
        for (session, kind) in authors {
            if self.state.workbench.code.folder(&session).is_some() { continue; }
            if let Some(w) = self.workbench.as_mut()
                && let Err(error) = w.remember_author(&mut self.state.workbench, &session, kind)
            {
                self.workbench_message(Message::error(format!("Which CLI worked here was not saved, so choose the reviewer yourself. {error}")), cx);
            }
        }
        for session in read {
            let _ = self.read_work(&session, cx);
        }
        self.correct_quit(cx);
        if changed || noted {
            self.code_changed(cx);
        }
    }

    /// The question before quitting stays right, also during Meeting focus.
    fn correct_quit(&mut self, cx: &mut Context<Self>) {
        let code = &mut self.state.workbench.code;
        let open = open_programs(code);
        if code.quit.is_some_and(|asked| asked != open) {
            code.quit = Some(open);
            cx.notify();
        }
    }

    pub(super) fn step_tab(&mut self, step: isize) -> Result<(), String> {
        let code = &mut self.state.workbench.code;
        if let Some(next) = code.neighbour(step) {
            code.select(&next);
        }
        Ok(())
    }

    pub(super) fn close_tab(&mut self, id: String, confirmed: bool, cx: &mut Context<Self>) -> Result<(), String> {
        let entry = self.terminals.live.get(&id).filter(|e| e.terminal.is_running()).map(|e| (id.clone(), e.run, Arc::clone(&e.terminal)));
        let (Some(entry), Some(w)) = (entry.filter(|_| !confirmed), self.workbench.as_ref()) else {
            self.tab_closed(&id, cx);
            return Ok(());
        };
        let counting = w.runtime().spawn_blocking(move || count(vec![entry]));
        cx.spawn(async move |this, cx| {
            let counts = counting.await.unwrap_or_default();
            let _ = this.update(cx, |store, cx| {
                store.programs_counted(&counts, cx);
                if store.state.workbench.code.tab(&id).is_some_and(|t| t.running && t.program) {
                    store.state.workbench.code.close_tab = Some(id);
                } else {
                    store.tab_closed(&id, cx);
                }
                store.code_changed(cx);
            });
        })
        .detach();
        Ok(())
    }

    pub(super) fn tab_closed(&mut self, id: &str, cx: &mut Context<Self>) {
        let ended = self.terminals.remove(id);
        let Some(tab) = self.state.workbench.code.remove_tab(id) else { return };
        // Project switches save the current layout. Persist removal before
        // waiting on the process, including when closing a restored tab.
        self.save_sessions();
        let (Some(ended), Some(w)) = (ended, self.workbench.as_ref()) else { return };
        let gone = w.runtime().spawn_blocking(move || wait_until_gone(&[ended]));
        cx.spawn(async move |this, cx| {
            let _ = gone.await;
            let _ = this.update(cx, |store, cx| {
                let _ = store.read_work(&tab.session, cx);
                store.code_changed(cx);
            });
        })
        .detach();
    }

    // ---------- quitting ----------

    pub(crate) fn quits_immediately(&self) -> bool {
        quit_step(self.state.workbench.code.quit.is_some(), self.terminals.asking, !self.terminals.running().is_empty()) == QuitStep::Quit
    }

    /// Quit, from wherever it comes. Asks once when programs run in terminals.
    pub fn ask_quit(&mut self, cx: &mut Context<Self>) {
        let asked = self.state.workbench.code.quit.is_some();
        let running = self.terminals.running();
        match quit_step(asked, self.terminals.asking, !running.is_empty()) {
            QuitStep::Quit => cx.emit(StoreEvent::Quit),
            QuitStep::ShowAgain => cx.emit(StoreEvent::WorkspaceRequested),
            QuitStep::Nothing => {}
            QuitStep::Count => {
                let Some(w) = self.workbench.as_ref() else { return cx.emit(StoreEvent::Quit) };
                self.terminals.asking = true;
                let counting = w.runtime().spawn_blocking(move || count(running));
                cx.spawn(async move |this, cx| {
                    // Without an answer the programs of the last look count.
                    let counts = counting.await.unwrap_or_default();
                    let _ = this.update(cx, |store, cx| {
                        store.terminals.asking = false;
                        store.programs_counted(&counts, cx);
                        match open_programs(&store.state.workbench.code) {
                            0 => {
                                store.keep_terminals = true;
                                cx.emit(StoreEvent::Quit);
                            }
                            open => {
                                store.state.workbench.code.quit = Some(open);
                                cx.emit(StoreEvent::WorkspaceRequested);
                                cx.notify();
                            }
                        }
                    });
                })
                .detach();
            }
        }
    }

    /// Dropping a view normally owns cleanup. Release it before GPUI drops its Arcs.
    pub fn detach_terminals(&mut self) {
        for entry in self.terminals.live.values() {
            entry.terminal.detach();
        }
        self.terminals.live.clear();
        self.terminals.current.clear();
    }

    /// Explicit stop, or a profile whose layout could not be saved.
    pub fn end_terminals(&mut self) {
        self.terminals.end_all();
    }
}
