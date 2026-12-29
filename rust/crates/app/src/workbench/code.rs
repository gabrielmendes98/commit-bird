//! Code sessions: the worktrees of a ticket and the terminals in them (`docs/CODE_PANEL.md`,
//! "Ticket sessions and Git"). The state and the steps are here, the live terminals in [`terminals`].
//!
//! Every step has three parts, so that all of it but the glue is tested without a window:
//! `begin_*` looks at the state and gives a job or says why not, the job blocks on a worker of
//! the workbench runtime, and `finish_*` writes down what happened. A worker never changes the
//! session store of the app: it gets a clone, and this side loads the files again after it.
use std::collections::BTreeSet;
use std::path::Path;

use commit_bird_core::workbench::reviews::{cli_id, cli_label};
use commit_bird_core::workbench::sessions::{CodeSession, Problem, SessionPlan, plan_session, sessions_root};
use commit_bird_platform::git::{self, FileChange, Git, GitHubAccess, StartError, Started, TreeCheck, TreeState};

use commit_bird_term::Task;

use super::*;

mod destinations;
pub mod pair;
pub mod terminals;
#[cfg(test)]
mod tests;

pub use terminals::{Ended, Live, Terminals};

const FOCUS_WAITS: &str = "Meeting focus is on. Code sessions wait until it ends.";
const LOCKED: &str = "The folders of this ticket are being made or closed. Try again when that is done.";
const TICKET_GONE: &str = "This ticket is not on this PC any more.";
const SESSION_GONE: &str = "This code session is closed.";
const TICKET_CHANGED: &str = "The ticket changed, so the plan was checked again. Look at it, then start.";
const STOPPED: &str = "The check was stopped. Check again before you start.";
const STOPPED_BY_FOCUS: &str = "Meeting focus stopped the check. Check again before you start.";
const NO_GIT: &str = "Git was not found. Install Git for Windows, then check again.";
const NOTHING_TO_CLOSE: &str = "Nothing of this session can be removed yet. Look at the reasons, then try again.";
const MOVE_STOPPED: &str = "Meeting focus started before the ticket could move.";
/// Most files that are kept of one read, per repository and list.
const FILES_MAX: usize = 500;

// ---------- actions ----------

#[derive(Clone, Debug)]
pub enum CodeAction {
    /// Opens the Code page with this ticket: its open session, or the plan of one. Nothing is
    /// made.
    Choose(String),
    /// Reopen the project's preferred session or create a shared Main session.
    OpenProject { project: String, repository: String },
    Implement { project:String, repository:String, folder:PathBuf, session:Option<String>, kind:CliKind },
    ProjectSession(ProjectSession),
    RenameTicketSession { id: String, name: String },
    /// Approves the ticket and then does what `Choose` does.
    ApproveAndOpen(String),
    /// The shell for new terminals, by id. With a plan on the page it is the one of the new
    /// session, else the one of the session on the page.
    SetShell(String),
    SetCli(CliKind),
    /// Whether the text of the meeting goes into `TICKET.md`.
    SetExcerpt(bool),
    /// Looks at the repositories again.
    Recheck,
    /// Looks for the CLIs and shells of this PC again.
    FindPrograms,
    /// Makes the folders, opens the CLI in them and moves the ticket to IN PROGRESS.
    Start { plan_only: bool },
    /// Stops a check or a start.
    CancelStart,
    /// One more terminal in the folder of a session, without a CLI.
    OpenShell(String),
    OpenCli { session: String, plan_only: bool },
    SelectTab(String),
    NextTab,
    PreviousTab,
    /// `confirmed`: the person agreed that the program in it ends.
    CloseTab { id: String, confirmed: bool },
    /// A new shell in a tab; the CLI is opened again without a first message.
    RestartTab(String),
    ResumeChat(String),
    SetNoChange { session: String, repository: String, on: bool },
    /// Reads branches, commits and files of a session.
    RefreshWork(String),
    /// Looks at what closing a session would remove.
    AskClose(String),
    /// The person agreed to what `AskClose` showed.
    CloseSession(String),
    /// Closes the question about a session or a tab. Nothing happened.
    DismissClose,
    /// The answer to the question before quitting.
    AnswerQuit(bool),
    QuitKeepingTerminals,
    CopySessionPath(String),
    CopyBranch { session: String, repository: String },
    /// Tries again to move a ticket whose session is open.
    RetryMove(String),
    /// Pair programming: the findings of the newest review go to the CLI that wrote the code, in a
    /// new terminal. `close`: the person agreed that the one that is open ends.
    PairSend { session: String, close: bool },
    /// The same for a CLI that stays open: copies the message for it.
    PairCopy(String),
    /// More rounds, after the last one.
    PairGoOn(String),
}

mod resume;
mod project_sessions;
mod isolation;
pub use isolation::Isolation;
pub use project_sessions::ProjectSession;
// ---------- state ----------

/// A CLI that writes code. Its id is the one in the settings and in the reviews.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[derive(serde::Serialize,serde::Deserialize)]
pub enum CliKind {
    Claude,
    Codex,
}

impl CliKind {
    pub const ALL: [Self; 2] = [Self::Claude, Self::Codex];

    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    /// For people: "Claude Code".
    pub fn label(self) -> &'static str {
        cli_label(self.id())
    }

    pub fn named(name: &str) -> Option<Self> {
        let id = cli_id(name)?;
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }
}

/// A CLI and where it is; `None` when it is not installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliInfo {
    pub kind: CliKind,
    pub path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellInfo {
    pub id: String,
    /// For people: "Windows PowerShell".
    pub name: String,
}

/// What is installed on this PC.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Programs {
    pub clis: Vec<CliInfo>,
    pub shells: Vec<ShellInfo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Git looks at the repositories.
    Checking,
    /// The plan can be started.
    Ready,
    /// The folders are being made.
    Creating,
    /// `problems` or `error` say why. With a plan it can be started again.
    Failed,
}

/// The way to fix a problem, as a button beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fix {
    /// `WorkbenchAction::ChooseRepositoryFolder`; the check runs again by itself after it.
    ChooseFolder { project: String, repository: String },
    /// `WorkbenchAction::ApproveTicket`; the check runs again by itself after it.
    ApproveTicket,
    /// The project and the repositories of the ticket are chosen on the ticket.
    AddRepository,
    /// The text says what to do.
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupProblem {
    pub text: String,
    pub fix: Fix,
}

/// The ticket that is about to be started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub ticket: String,
    pub phase: Phase,
    /// The checked plan with its notes.
    pub plan: Option<Arc<SessionPlan>>,
    pub problems: Vec<SetupProblem>,
    /// Why a check or a start ended, with every folder that is still there.
    pub error: Option<String>,
    /// The folders a failed start could not take away again.
    pub left: Vec<PathBuf>,
    /// The shell and the CLI that will be used; the defaults until the person chose others.
    pub shell: Option<String>,
    pub cli: Option<CliKind>,
    /// The chosen CLI when it was not found. No other one takes its place by itself.
    pub cli_missing: Option<CliKind>,
    pub include_excerpt: bool,
    /// While creating: how many of the planned folders were begun.
    pub made: usize,
    /// The person pressed Cancel, and the running step is being finished.
    pub cancelling: bool,
}

impl Setup {
    fn new(ticket: &str) -> Self {
        Self {
            ticket: ticket.into(),
            phase: Phase::Checking,
            plan: None,
            problems: Vec::new(),
            error: None,
            left: Vec::new(),
            shell: None,
            cli: None,
            cli_missing: None,
            include_excerpt: false,
            made: 0,
            cancelling: false,
        }
    }

    /// Whether the two start buttons work.
    pub fn can_start(&self) -> bool {
        self.plan.is_some() && matches!(self.phase, Phase::Ready | Phase::Failed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize,serde::Deserialize)]
pub enum TabKind {
    Cli(CliKind),
    Shell,
}

/// A terminal on the page. The live one is `Store::terminal(id)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    pub id: String,
    pub session: String,
    /// "Claude Code", or the name of the shell.
    pub name: String,
    /// What the program calls itself now, else `name`.
    pub title: String,
    pub kind: TabKind,
    /// The terminal is being made; there is nothing to draw yet.
    pub starting: bool,
    /// The shell runs.
    pub running: bool,
    /// A program is open in the shell: closing asks first.
    pub program: bool,
    /// How the shell ended.
    pub exit: Option<Ended>,
    /// Milliseconds since 1970.
    pub started_at: u64,
    /// It rang while it was not the one on the page.
    pub bell: bool,
}

/// A file with its line counts; both are `None` for a binary file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkFile {
    pub path: String,
    pub added: Option<u64>,
    pub removed: Option<u64>,
}

/// What was read of one worktree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeRead {
    pub repository: String,
    pub name: String,
    pub branch: String,
    /// The last commit in the folder. Empty when it could not be read.
    pub head: String,
    /// Commits on the branch.
    pub ahead: usize,
    /// The files these commits change, at most 500.
    pub files: Vec<WorkFile>,
    /// Files that are not in `files` because there are too many.
    pub more_files: usize,
    /// Changed and new files that are not committed, at most 500.
    pub open_files: Vec<String>,
    pub more_open_files: usize,
    pub no_change: bool,
    pub error: Option<String>,
}

/// The last read of a session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkRead {
    /// Milliseconds since 1970; 0 before the first read is done.
    pub at: u64,
    pub loading: bool,
    /// Why nothing could be read; `trees` is the read before.
    pub error: Option<String>,
    pub trees: Arc<Vec<TreeRead>>,
}

/// The question before a session is closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseQuestion {
    pub session: String,
    /// What happens with every folder. Empty while `checking`.
    pub trees: Vec<TreeCheck>,
    /// Terminals of the session in which a program runs. All of them end.
    pub running: usize,
    pub checking: bool,
    /// The person agreed, and the folders are being removed.
    pub closing: bool,
}

impl CloseQuestion {
    /// Whether the button works: something can be removed.
    pub fn can_close(&self) -> bool {
        !self.checking && !self.closing && (self.trees.is_empty() || self.trees.iter().any(|t| !matches!(t.state, TreeState::Stays { .. })))
    }
}

/// The move of a ticket to IN PROGRESS after its session was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TicketMove {
    /// Another GitHub call runs. The move follows by itself.
    Waiting,
    Running,
    /// The session is open and the ticket is where it was. The text says why; the button is
    /// `CodeAction::RetryMove`.
    Failed(String),
}

/// This folder belongs to the user. Keep it separate from managed worktrees:
/// it must never enter ticket cleanup, branch management or push operations.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ProjectFolder {
    pub id: String,
    #[serde(default = "project_sessions::main_name")]
    pub name: String,
    /// Only new unnamed project sessions opt in. Older layouts and explicit names stay intact.
    #[serde(default)]
    pub auto_name: bool,
    #[serde(default)]
    pub preferred: bool,
    #[serde(default)]
    pub isolated: Option<Isolation>,
    pub workspace: String,
    pub project: String,
    pub repository: String,
    pub folder: PathBuf,
    pub shell: Option<String>,
}

/// Stable Code destinations for Back and Forward. A folder can be open
/// before its first terminal exists. A plan is distinct from a running session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodeLocation {
    Overview,
    Folder(String),
    Session(String),
    Plan(String),
}

impl CodeLocation {
    pub fn available(&self, w: &WorkbenchState, owner: &str) -> bool {
        let code = &w.code;
        let ticket = |id: &str| w.visible_ticket(owner, id);
        match self {
            Self::Overview => true,
            Self::Folder(id) => code.folder(id).is_some_and(|f| {
                f.workspace == owner && f.linked_project(&w.all_projects).is_some()
            }),
            Self::Session(id) => code.session(id).is_some_and(|s| {
                s.workspace == owner && w.session_ticket(s).is_some()
            }),
            Self::Plan(id) => owner == w.active_workspace && ticket(id) && code.session_of(id).is_none()
                && code.setup.as_ref().is_some_and(|s| s.ticket == *id),
        }
    }
}

/// What the Code page shows. Live terminals are not in here: the state is cloned.
#[derive(Clone, Debug, Default)]
pub struct CodeState {
    /// Every session on disk, of every workspace, closed ones too. Oldest first.
    pub sessions: Arc<Vec<CodeSession>>,
    /// Local project sessions can also be empty between terminal launches.
    pub folders: Vec<ProjectFolder>,
    pub direct: Option<String>,
    /// Only short Git operations are serialized. Terminal processes run concurrently.
    pub project_job: Option<(String, &'static str)>,
    // Once the original CLI returns to its shell, later shell commands are not that agent.
    finished_clis: BTreeSet<String>,
    /// The ticket the page is about.
    pub ticket: Option<String>,
    pub setup: Option<Setup>,
    /// Every terminal of every session, oldest first.
    pub tabs: Vec<Tab>,
    /// The tab on the page; it belongs to the session of `ticket`.
    pub active: Option<String>,
    /// Session id to its last read.
    pub work: BTreeMap<String, WorkRead>,
    pub close: Option<CloseQuestion>,
    /// Asked because a program runs in this tab.
    pub close_tab: Option<String>,
    /// Asked because the CLI that gets the findings is still open in this session.
    pub pair_ask: Option<(String, CliKind)>,
    /// Asked before quitting: in how many terminals a program runs.
    pub quit: Option<usize>,
    pub clis: Vec<CliInfo>,
    pub shells: Vec<ShellInfo>,
    /// Ticket id to its move to IN PROGRESS, until it is there.
    pub moves: BTreeMap<String, TicketMove>,
    /// The CLI chosen last, for the next one that is opened.
    pub cli: Option<CliKind>,
    /// The workspace the page was opened in.
    workspace: String,
    /// The tab that was open last, per session.
    last_tab: BTreeMap<String, String>,
}

impl CodeState {
    pub fn location(&self) -> CodeLocation {
        if let Some(folder) = self.current_folder() {
            CodeLocation::Folder(folder.id.clone())
        } else if let Some(session) = self.current() {
            CodeLocation::Session(session.id.clone())
        } else if let Some(id) = &self.ticket {
            CodeLocation::Plan(id.clone())
        } else {
            CodeLocation::Overview
        }
    }

    /// Select only existing records. Do not run a setup, create folders,
    /// launch a terminal or restart a CLI while revisiting a session.
    pub(crate) fn restore_location(&mut self, location: &CodeLocation, tab: Option<&str>) {
        match location {
            CodeLocation::Overview => {
                self.direct = None;
                self.ticket = None;
                self.active = None;
                return;
            }
            CodeLocation::Plan(id) => {
                self.direct = None;
                self.ticket = Some(id.clone());
                self.active = None;
                return;
            }
            CodeLocation::Folder(id) => self.activate_folder(id),
            CodeLocation::Session(id) => {
                self.ticket = self.session(id).map(|s| s.ticket_id.clone());
                self.direct = None;
                self.show_session(id);
            }
        }
        // A closed tab falls back to another tab of this session, if any.
        if let Some(tab) = tab.and_then(|id| self.tab(id))
            && matches!(location, CodeLocation::Folder(id) | CodeLocation::Session(id) if *id == tab.session) {
            let id = tab.id.clone();
            self.select(&id);
        }
    }

    pub fn folder(&self, id: &str) -> Option<&ProjectFolder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn current_folder(&self) -> Option<&ProjectFolder> {
        self.folder(self.direct.as_deref()?)
    }

    /// A session that is not closed.
    pub fn session(&self, id: &str) -> Option<&CodeSession> {
        self.sessions.iter().find(|s| s.id == id && !s.closed)
    }

    /// The open session of a ticket.
    pub fn session_of(&self, ticket: &str) -> Option<&CodeSession> {
        self.sessions.iter().rfind(|s| s.ticket_id == ticket && !s.closed)
    }

    /// The session on the page.
    pub fn current(&self) -> Option<&CodeSession> {
        self.session_of(self.ticket.as_deref()?)
    }

    pub fn tab(&self, id: &str) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn tabs_of(&self, session: &str) -> Vec<&Tab> {
        self.tabs.iter().filter(|t| t.session == session).collect()
    }

    fn tab_mut(&mut self, id: &str) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// Opens the tab that was open last in a session, or its first.
    fn show_session(&mut self, session: &str) {
        let last = self.last_tab.get(session).filter(|id| self.tab(id).is_some_and(|t| t.session == session)).cloned();
        self.active = last.or_else(|| self.tabs_of(session).first().map(|t| t.id.clone()));
        self.clear_bell();
    }

    fn select(&mut self, id: &str) -> bool {
        let Some(session) = self.tab(id).map(|t| t.session.clone()) else { return false };
        if let Some(ticket) = self.session(&session).map(|s| s.ticket_id.clone()) {
            self.ticket = Some(ticket);
            self.direct = None;
        } else if self.folder(&session).is_some() {
            self.mark_current(&session);
        }
        self.last_tab.insert(session, id.to_string());
        self.active = Some(id.to_string());
        self.clear_bell();
        true
    }

    fn clear_bell(&mut self) {
        if let Some(id) = self.active.clone()
            && let Some(tab) = self.tab_mut(&id)
        {
            tab.bell = false;
        }
    }

    /// The tab `step` places after the active one, among those of its session.
    fn neighbour(&self, step: isize) -> Option<String> {
        let active = self.tab(self.active.as_deref()?)?;
        let tabs = self.tabs_of(&active.session);
        let at = tabs.iter().position(|t| t.id == active.id)? as isize;
        Some(tabs[(at + step).rem_euclid(tabs.len() as isize) as usize].id.clone())
    }

    /// Takes a tab away. The one beside it comes to the front when it was open.
    fn remove_tab(&mut self, id: &str) -> Option<Tab> {
        let next = (self.active.as_deref() == Some(id)).then(|| self.neighbour(1).filter(|n| n != id));
        let at = self.tabs.iter().position(|t| t.id == id)?;
        let tab = self.tabs.remove(at);
        self.last_tab.retain(|_, last| last != id);
        self.finished_clis.remove(id);
        if self.close_tab.as_deref() == Some(id) {
            self.close_tab = None;
        }
        if let Some(next) = next {
            self.active = None;
            if let Some(next) = next {
                self.select(&next);
            }
        }
        Some(tab)
    }

    fn set_programs(&mut self, programs: &Programs) {
        if !programs.shells.is_empty() || !programs.clis.is_empty() {
            self.clis.clone_from(&programs.clis);
            self.shells.clone_from(&programs.shells);
        }
    }
}

// ---------- choices and texts ----------

/// The shell that is used for `wanted`: that one, or the first when it is not installed.
fn pick_shell(wanted: Option<&str>, shells: &[ShellInfo]) -> Option<String> {
    shells.iter().find(|s| Some(s.id.as_str()) == wanted).or(shells.first()).map(|s| s.id.clone())
}

/// The CLI that is used: the wanted one and no other, or without a wish the first that is
/// installed. `None`: it is not there.
fn pick_cli(wanted: Option<CliKind>, clis: &[CliInfo]) -> Option<CliKind> {
    clis.iter().filter(|c| c.path.is_some()).map(|c| c.kind).find(|kind| wanted.is_none_or(|wanted| *kind == wanted))
}

/// The authors of a session after `kind` was started in it; `None` when nothing changes. With
/// both in it, no CLI may review the work (`reviews::reviewer_for`).
fn author_after(current: Option<&str>, kind: CliKind) -> Option<String> {
    match current.filter(|names| !names.trim().is_empty()) {
        None => Some(kind.label().into()),
        Some(names) if names.to_ascii_lowercase().contains(kind.id()) => None,
        Some(names) => Some(format!("{names}, {}", kind.label())),
    }
}

/// Plain text of a program on one line.
fn short_line(text: &str, max: usize) -> String {
    let line = one_line(text);
    if line.chars().count() <= max { line } else { format!("{}…", line.chars().take(max.saturating_sub(1)).collect::<String>().trim_end()) }
}

/// "2 terminals are still running."
pub fn running_text(count: usize) -> String {
    match count {
        0 => "Nothing runs in the terminals any more.".into(),
        1 => "1 terminal is still running.".into(),
        n => format!("{n} terminals are still running."),
    }
}

/// The lines of the question before quitting. `meeting`: a session of the meeting assistant is
/// open.
pub fn quit_lines(count: usize, meeting: bool) -> Vec<String> {
    let mut lines = vec![running_text(count)];
    if count > 0 {
        lines.push("Keep terminals running to reconnect when you reopen Commit Bird. Stop and quit ends all terminals and their programs.".into());
    }
    if meeting {
        lines.push("The meeting ends too. What was said so far is saved.".into());
    }
    lines
}

fn it_or_them(terminals: usize) -> &'static str {
    if terminals == 1 { "it" } else { "them" }
}

/// The question before a tab with a running program is closed.
pub fn close_tab_text(tab: &Tab) -> String {
    format!("{} is still running. Closing the terminal ends it, also windows that were opened from it. The files stay.", tab.title)
}

/// What the question before a session is closed says about its terminals; `None` when no program
/// runs in them.
pub fn close_running_text(question: &CloseQuestion) -> Option<String> {
    let them = it_or_them(question.running);
    (question.running > 0).then(|| format!("{} Closing the session ends what runs in {them}, also windows that were opened from {them}.", running_text(question.running)))
}

/// The problems of a ticket, each with its fix.
fn with_fixes(problems: &[Problem], ticket: &Ticket, project: Option<&Project>) -> Vec<SetupProblem> {
    let mut used = BTreeSet::new();
    let mut folder_of = |name: &str| {
        let project = project?;
        let wanted = |id: &str| ticket.repositories.iter().any(|r| r.repository_id == id);
        // Two repositories of a project can have one name: each problem gets its own. A folder is
        // compared by the GitHub address, so a repository without one cannot be chosen this way.
        let found = project.repositories.iter().find(|r| r.name == name && wanted(&r.id) && r.readiness() != Readiness::Ready && r.github.is_some() && !used.contains(&r.id))?;
        used.insert(found.id.clone());
        Some(Fix::ChooseFolder { project: project.id.clone(), repository: found.id.clone() })
    };
    problems
        .iter()
        .map(|problem| SetupProblem {
            text: problem.to_string(),
            fix: match problem {
                Problem::NotApproved => Fix::ApproveTicket,
                Problem::NoProject | Problem::NoChangeRepository | Problem::UnknownRepository => Fix::AddRepository,
                Problem::NotOnThisPc { name } | Problem::NotARepository { name } => folder_of(name).unwrap_or(Fix::None),
                _ => Fix::None,
            },
        })
        .collect()
}

/// What closing a session did, for people.
fn closed_text(number: u64, kept: &[(String, String)], trees: &[(String, PathBuf)]) -> String {
    if kept.is_empty() {
        return format!("The code session of ticket {number} is closed. Its branches stay.");
    }
    let stays = kept.iter().map(|(name, reason)| {
        let folder = trees.iter().find(|(tree, _)| tree == name).map(|(_, path)| format!(" in {}", path.display())).unwrap_or_default();
        format!("{name} stays{folder}: {reason}")
    });
    format!("The code session of ticket {number} stays open. {}", stays.collect::<Vec<_>>().join(" "))
}

// ---------- what the services keep ----------

/// The running work of the Code page, beside its state.
pub(super) struct CodeWork {
    /// Git runs with the data folder as its home, and the sessions are made in it. Only
    /// `Store::start_workbench` switches it off, so a test can never reach the settings and
    /// credentials of the person.
    pub(super) isolated: bool,
    /// Looks for the CLIs and shells of this PC. Finds nothing until the app sets it.
    pub(super) find: fn() -> Programs,
    check: Option<Cancel>,
    /// Counts the checks: the answer of an older one is dropped.
    checks: u64,
    /// What the last check looked at.
    checked: Option<(Ticket, Option<Project>)>,
    create: Option<Cancel>,
    close: Option<Cancel>,
    reads: BTreeMap<String, Cancel>,
    /// Sessions to read once more when the running read is done.
    again: BTreeSet<String>,
    /// Tickets whose session is being made or closed by a worker.
    locked: BTreeSet<String>,
}

impl Default for CodeWork {
    fn default() -> Self {
        Self {
            isolated: true,
            find: Programs::default,
            check: None,
            checks: 0,
            checked: None,
            create: None,
            close: None,
            reads: BTreeMap::new(),
            again: BTreeSet::new(),
            locked: BTreeSet::new(),
        }
    }
}

impl CodeWork {
    /// Stops what only reads.
    fn cancel_reads(&mut self) {
        self.again.clear();
        self.check.iter().chain(self.reads.values()).for_each(Cancel::cancel);
    }
}

impl Drop for CodeWork {
    fn drop(&mut self) {
        self.cancel_reads();
        self.create.iter().chain(self.close.iter()).for_each(Cancel::cancel);
    }
}

/// Which git is used, and the folder of an isolated run.
#[derive(Clone, Debug)]
pub(super) struct Place {
    dir: PathBuf,
    isolated: bool,
}

impl Place {
    /// Reads the disk.
    fn git(&self) -> Option<Git> {
        let git = Git::new(Git::find()?);
        Some(if self.isolated { git.isolated(&self.dir) } else { git })
    }

    fn data(&self) -> Option<&Path> {
        self.isolated.then_some(self.dir.as_path())
    }
}

/// Looks at a ticket before anything is made.
pub(super) struct CheckJob {
    run: u64,
    ticket: Ticket,
    project: Option<Project>,
    settings: WorkbenchSettings,
    place: Place,
    find: fn() -> Programs,
    /// The GitHub CLI and the account of the workspace, for a fetch over https.
    github: Option<(PathBuf, String)>,
    cancel: Cancel,
}

pub(super) struct Checked {
    run: u64,
    plan: Result<SessionPlan, Vec<Problem>>,
    programs: Programs,
    cancelled: bool,
}

impl CheckJob {
    pub(super) fn run(self) -> Checked {
        let said = |message: String| vec![Problem::Git { name: None, message }];
        let plan = sessions_root(&self.settings, self.place.data())
            .map_err(said)
            .and_then(|root| plan_session(&self.ticket, self.project.as_ref(), &root))
            .and_then(|plan| {
                let git = self.place.git().ok_or_else(|| said(NO_GIT.into()))?;
                // Without a token the fetch can fail, and the plan then says what it uses instead.
                let access = self.github.as_ref().filter(|_| plan.trees.iter().any(|t| t.github.is_some())).and_then(|(program, account)| {
                    let token = github::gh(program).token(account, &self.cancel).ok()?;
                    Some(GitHubAccess { gh: program.clone(), token })
                });
                git::check_plan(&git, plan, access.as_ref(), &self.cancel)
            });
        Checked { run: self.run, plan, programs: (self.find)(), cancelled: self.cancel.is_cancelled() }
    }
}

/// Makes a session.
pub(super) struct StartJob {
    plan: SessionPlan,
    store: SessionStore,
    place: Place,
    cancel: Cancel,
}

impl StartJob {
    pub(super) fn run(mut self) -> Result<Started, StartError> {
        let git = self.place.git().ok_or_else(|| StartError::from(NO_GIT.to_string()))?;
        git::create_session(&git, &self.plan, &mut self.store, &self.cancel)
    }
}

/// What a finished start asks for.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct StartDone {
    message: Message,
    /// The session that is there now.
    session: Option<CodeSession>,
    /// The CLI the person chose, when it is installed.
    cli: Option<CliKind>,
}

/// Reads the work of a session.
pub(super) struct ReadJob {
    session: CodeSession,
    place: Place,
    cancel: Cancel,
}

impl ReadJob {
    /// `Err` when nothing could be read. `None`: stopped.
    pub(super) fn run(self) -> Option<Result<Vec<TreeRead>, String>> {
        let Some(git) = self.place.git() else { return Some(Err(NO_GIT.into())) };
        let mut trees = Vec::new();
        for tree in &self.session.worktrees {
            let read = if tree.is_on_disk() { git::tree_work(&git, tree, &self.cancel).map_err(|e| e.to_string()) } else { Err(format!("The folder {} is not there any more.", tree.path.display())) };
            if self.cancel.is_cancelled() {
                return None;
            }
            let mut row = TreeRead { repository: tree.repository_id.clone(), name: one_line(&tree.name), branch: tree.branch.clone(), no_change: tree.no_change, ..Default::default() };
            match read {
                Err(error) => row.error = Some(error),
                Ok(work) => {
                    row.ahead = work.commits.len();
                    row.head = work.head;
                    if let Some(branch) = work.status.branch.filter(|b| *b != tree.branch) {
                        row.error = Some(format!("The branch {} is checked out in the folder, not {}.", one_line(&branch), tree.branch));
                    }
                    row.more_files = work.files.len().saturating_sub(FILES_MAX);
                    row.files = work.files.into_iter().take(FILES_MAX).map(|FileChange { path, added, removed, .. }| WorkFile { path: one_line(&path), added, removed }).collect();
                    let open = work.status.changed.len() + work.status.untracked.len();
                    row.more_open_files = open.saturating_sub(FILES_MAX);
                    row.open_files = work.status.changed.iter().chain(&work.status.untracked).take(FILES_MAX).map(|path| one_line(path)).collect();
                }
            }
            trees.push(row);
        }
        Some(Ok(trees))
    }
}

/// Looks at what closing would remove.
pub(super) struct AskCloseJob {
    session: CodeSession,
    place: Place,
    cancel: Cancel,
}

impl AskCloseJob {
    /// `None`: stopped.
    pub(super) fn run(self) -> Option<Result<Vec<TreeCheck>, String>> {
        let Some(git) = self.place.git() else { return Some(Err(NO_GIT.into())) };
        let trees = git::check_close(&git, &self.session, &self.cancel);
        (!self.cancel.is_cancelled()).then_some(Ok(trees))
    }
}

/// Removes what the person agreed to.
pub(super) struct CloseJob {
    session: CodeSession,
    seen: Vec<TreeCheck>,
    store: SessionStore,
    place: Place,
    cancel: Cancel,
}

impl CloseJob {
    pub(super) fn run(mut self) -> Result<git::Closed, String> {
        let git = self.place.git().ok_or(NO_GIT)?;
        git::close_session(&git, &mut self.store, &self.session.id, &self.seen, &self.cancel)
    }
}

/// What the state of a ticket asks for after its session was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MoveStep {
    Nothing,
    /// `WorkbenchAction::MoveTicket` now.
    Go,
    /// After the GitHub call that runs.
    Wait,
}

impl WorkbenchServices {
    fn place(&self) -> Place {
        Place { dir: self.dir.clone(), isolated: self.code.isolated }
    }

    /// Whether a worker is making or closing the session of this ticket. Its record must not be
    /// changed then.
    pub(super) fn session_locked(&self, ticket: &str) -> bool {
        self.code.locked.contains(ticket)
    }

    fn open_session(&self, id: &str) -> Result<CodeSession, String> {
        let session = self.sessions.get(id).ok().filter(|s| !s.closed).ok_or(SESSION_GONE)?;
        if self.session_locked(&session.ticket_id) { Err(LOCKED.into()) } else { Ok(session) }
    }

    /// Changes the record of a session that no worker is changing.
    fn change_session(&mut self, state: &mut WorkbenchState, id: &str, change: impl FnOnce(&mut CodeSession)) -> Result<(), String> {
        self.open_session(id)?;
        self.sessions.update(id, change)?;
        self.publish(state);
        Ok(())
    }

    fn rename_ticket_session(&mut self, state: &mut WorkbenchState, id: &str, name: &str) -> Result<(), String> {
        let session = state.code.session(id).filter(|s| s.workspace == state.active_workspace).ok_or(SESSION_GONE)?;
        let ticket = state.session_ticket(session).ok_or(SESSION_GONE)?;
        let name = name.trim();
        let alias = if name.is_empty() || name == ticket.title {
            None
        } else {
            if let Some(error) = CodeState::name_error(name) { return Err(error.into()); }
            Some(name.to_owned())
        };
        self.change_session(state, id, |s| s.display_name = alias)
    }

    /// The ticket and its project as they are stored now.
    fn ticket_now(&self, id: &str) -> Option<(Ticket, Option<Project>)> {
        let ticket = self.tickets.get(id).ok()?;
        let project = ticket.project_id.as_deref().and_then(|p| self.projects.get(p).ok());
        Some((ticket, project))
    }

    /// A project folder is a terminal target even when it has no Git metadata.
    fn choose_project(&mut self, state: &mut WorkbenchState, project: &str, repository: &str) -> Result<(), String> {
        let p = self.projects.get(project)?;
        if p.workspace != self.active_id() { return Err("This project changed. Reopen it from Projects.".into()); }
        let folder = p.repositories.iter().find(|r| r.id == repository).and_then(|r| r.path.clone())
            .filter(|path| path.is_absolute()).ok_or("Choose a local folder in Projects first.")?;
        if let Some(saved) = state.code.preferred_folder(&p.workspace, project, repository)
            && saved.linked_project(std::slice::from_ref(&p)).is_none() {
            return Err("This project folder changed. Reopen it from Projects.".into());
        }
        if !state.code.setup.as_ref().is_some_and(|s| s.phase == Phase::Creating) {
            self.drop_check(state);
        }
        let code = &mut state.code;
        let id = match code.preferred_folder(&p.workspace, project, repository) {
            Some(f) => f.id.clone(),
            None => {
                let id = commit_bird_core::workbench::new_id();
                code.folders.push(ProjectFolder {
                    id: id.clone(), name: "New session".into(), auto_name: true, preferred: true, isolated: None,
                    workspace: p.workspace, project: p.id, repository: repository.into(),
                    folder, shell: self.settings.shell.clone(),
                });
                id
            }
        };
        code.activate_folder(&id);
        Ok(())
    }

    /// Recheck the target for every new tab and restart, including after a workspace switch.
    fn terminal_folder(&self, code: &CodeState, id: &str) -> Result<(PathBuf, Option<String>), String> {
        if let Some(f) = code.folder(id) {
            let project = self.projects.get(&f.project)?;
            if project.workspace != self.active_id() || f.linked_project(std::slice::from_ref(&project)).is_none() {
                return Err("This project folder changed. Reopen it from Projects.".into());
            }
            return Ok((f.path().to_owned(), f.shell.clone()));
        }
        let session = self.open_session(id)?;
        let ticket = self.tickets.get(&session.ticket_id).map_err(|_| TICKET_GONE)?;
        if session.workspace != self.active_id()
            || ticket.workspace != session.workspace || ticket.number != session.ticket_number
            || ticket.remote.as_ref().is_some_and(|r| r.hidden)
            || code.session_of(&ticket.id).is_none_or(|s| s.id != id || s.folder != session.folder) {
            return Err("This ticket or session changed. Reopen it from the board.".into());
        }
        Ok((session.folder, session.shell))
    }

    /// Puts a ticket on the page. `Some`: it has no session, so its plan is checked.
    pub(super) fn begin_choose(&mut self, state: &mut WorkbenchState, id: &str) -> Result<Option<CheckJob>, String> {
        let (ticket, _) = self.ticket_now(id).ok_or(TICKET_GONE)?;
        if ticket.workspace != self.active_id() || ticket.remote.as_ref().is_some_and(|r| r.hidden)
            || state.code.session_of(id).is_some_and(|s| state.session_ticket(s).is_none()) {
            return Err("This ticket or session changed. Reopen it from the board.".into());
        }
        let creating = state.code.setup.as_ref().filter(|s| s.phase == Phase::Creating).map(|s| s.ticket.clone());
        let session = state.code.session_of(id).map(|s| s.id.clone());
        if let Some(other) = creating.as_ref().filter(|other| *other != id && session.is_none()) {
            let number = self.tickets.get(other).map(|t| t.number).unwrap_or_default();
            return Err(format!("The folders of ticket {number} are being made. Start ticket {} after that, or cancel it.", ticket.number));
        }
        state.code.direct = None;
        state.code.ticket = Some(id.to_string());
        state.code.active = None;
        if let Some(session) = session {
            if creating.is_none() {
                self.drop_check(state);
            }
            state.code.show_session(&session);
            return Ok(None);
        }
        if creating.is_some() {
            return Ok(None);
        }
        // The choices of the plan that is on the page already are kept.
        if state.code.setup.as_ref().is_none_or(|s| s.ticket != id) {
            state.code.setup = Some(Setup::new(id));
        }
        self.begin_check(state).map(Some)
    }

    fn drop_check(&mut self, state: &mut WorkbenchState) {
        if let Some(cancel) = self.code.check.take() {
            cancel.cancel();
        }
        self.code.checks += 1;
        state.code.setup = None;
    }

    /// Looks at the ticket of the plan again.
    pub(super) fn begin_check(&mut self, state: &mut WorkbenchState) -> Result<CheckJob, String> {
        let Some(setup) = state.code.setup.as_mut() else { return Err("Choose a ticket first.".into()) };
        if setup.phase == Phase::Creating {
            return Err(LOCKED.into());
        }
        let Some((ticket, project)) = self.ticket_now(&setup.ticket) else {
            state.code.setup = None;
            return Err(TICKET_GONE.into());
        };
        if let Some(older) = self.code.check.take() {
            older.cancel();
        }
        let kept = (setup.shell.take(), setup.cli, setup.include_excerpt);
        *setup = Setup::new(&ticket.id);
        (setup.shell, setup.cli, setup.include_excerpt) = kept;
        let cancel = Cancel::new();
        self.code.check = Some(cancel.clone());
        self.code.checks += 1;
        self.code.checked = Some((ticket.clone(), project.clone()));
        let account = state.workspace(&ticket.workspace).account;
        Ok(CheckJob { run: self.code.checks, ticket, project, settings: self.settings.clone(), place: self.place(), find: self.code.find, github: self.gh_program.clone().zip(account), cancel })
    }

    /// Writes down what a check found. False when it was not the last one.
    pub(super) fn finish_check(&mut self, state: &mut WorkbenchState, checked: Checked) -> bool {
        state.code.set_programs(&checked.programs);
        if checked.run != self.code.checks {
            return false;
        }
        self.code.check = None;
        let (shells, clis) = (state.code.shells.clone(), state.code.clis.clone());
        let Some(setup) = state.code.setup.as_mut().filter(|s| s.phase == Phase::Checking) else { return false };
        setup.shell = pick_shell(setup.shell.as_deref().or(self.settings.shell.as_deref()), &shells);
        let wanted = setup.cli.or(state.code.cli).or(self.settings.code_cli.as_deref().and_then(CliKind::named));
        setup.cli = pick_cli(wanted, &clis);
        setup.cli_missing = wanted.filter(|_| setup.cli.is_none());
        setup.phase = Phase::Failed;
        setup.cancelling = false;
        if checked.cancelled {
            setup.error = Some(STOPPED.into());
            return true;
        }
        match checked.plan {
            Ok(plan) => {
                setup.plan = Some(Arc::new(plan));
                setup.phase = Phase::Ready;
            }
            Err(problems) => {
                let (ticket, project) = self.code.checked.as_ref().expect("a check keeps what it looked at");
                setup.problems = with_fixes(&problems, ticket, project.as_ref());
            }
        }
        true
    }

    /// Whether the ticket or its project is not what the last check looked at.
    fn plan_is_old(&self, state: &WorkbenchState) -> bool {
        let Some(setup) = state.code.setup.as_ref().filter(|s| s.phase != Phase::Creating) else { return false };
        let now = self.ticket_now(&setup.ticket);
        // Only what the plan is made of counts, not the access that was read or a new position.
        let parts = |(ticket, project): &(Ticket, Option<Project>)| {
            let repositories = project.as_ref().map(|p| p.repositories.iter().map(|r| (r.id.clone(), r.name.clone(), r.path.clone(), r.github.clone())).collect::<Vec<_>>());
            (ticket.revision, ticket.approved(), ticket.title.clone(), ticket.repositories.clone(), ticket.project_id.clone(), repositories)
        };
        now.as_ref().map(parts) != self.code.checked.as_ref().map(parts)
    }

    /// Takes the plan on the page to a worker that makes it.
    pub(super) fn begin_start(&mut self, state: &mut WorkbenchState) -> Result<StartJob, String> {
        let old = self.plan_is_old(state);
        let Some(setup) = state.code.setup.as_mut() else { return Err("Choose a ticket first.".into()) };
        let plan = match (setup.phase, &setup.plan) {
            (Phase::Creating, _) => return Err(LOCKED.into()),
            (Phase::Checking, _) => return Err("The repositories are still being looked at. Start when the plan is there.".into()),
            (_, None) => return Err("Fix what is missing first, then check again.".into()),
            (_, Some(plan)) => SessionPlan { include_excerpt: setup.include_excerpt, ..(**plan).clone() },
        };
        if old {
            return Err(TICKET_CHANGED.into());
        }
        if self.session_locked(&setup.ticket) {
            return Err(LOCKED.into());
        }
        (setup.phase, setup.made, setup.cancelling) = (Phase::Creating, 0, false);
        (setup.error, setup.left) = (None, Vec::new());
        self.code.locked.insert(setup.ticket.clone());
        let cancel = Cancel::new();
        self.code.create = Some(cancel.clone());
        Ok(StartJob { plan, store: self.sessions.clone(), place: self.place(), cancel })
    }

    /// Stops a check at once, or a start after the repository it is at.
    pub(super) fn cancel_start(&mut self, state: &mut WorkbenchState) {
        let Some(setup) = state.code.setup.as_mut() else { return };
        let running = match setup.phase {
            Phase::Checking => &self.code.check,
            Phase::Creating => &self.code.create,
            _ => return,
        };
        if let Some(cancel) = running {
            cancel.cancel();
            setup.cancelling = true;
        }
    }

    /// Writes down what a start did. The session is loaded from its file, so it is there
    /// whatever happens after this.
    pub(super) fn finish_start(&mut self, state: &mut WorkbenchState, ticket: &str, result: Result<Started, StartError>) -> StartDone {
        self.code.create = None;
        self.code.locked.remove(ticket);
        let loaded = self.sessions.load();
        self.publish(state);
        let number = self.tickets.get(ticket).map(|t| t.number).ok();
        let name = number.map_or("the ticket".to_string(), |n| format!("ticket {n}"));
        let setup = state.code.setup.as_mut().filter(|s| s.ticket == ticket);
        let (shell, cli) = setup.as_ref().map(|s| (s.shell.clone(), s.cli)).unwrap_or_default();
        match result {
            Ok(started) => {
                let (new, id) = (matches!(started, Started::New(_)), started.session().id.clone());
                state.code.setup = state.code.setup.take().filter(|s| s.ticket != ticket);
                let mut message = Message::info(if new { format!("The folders of {name} are ready.") } else { format!("This ticket had a code session already, so nothing was made. It is open now.") });
                if let Err(error) = loaded {
                    message = Message::error(format!("The folders of {name} are ready, but the code sessions could not be read. {error}"));
                }
                if new && let Err(error) = self.change_session(state, &id, |s| s.shell = shell) {
                    message = Message::error(format!("The folders of {name} are ready, but the shell was not saved. {error}"));
                }
                let session = state.code.session(&id).cloned().unwrap_or_else(|| started.session().clone());
                if state.code.ticket.as_deref() == Some(ticket) {
                    state.code.show_session(&id);
                }
                message.link = Some(Page::Code);
                StartDone { message, session: Some(session), cli }
            }
            Err(error) => {
                let stopped = setup.as_ref().is_some_and(|s| s.cancelling) && error.left.is_empty();
                let text = error.to_string();
                if let Some(setup) = setup {
                    (setup.phase, setup.cancelling, setup.made) = (Phase::Failed, false, 0);
                    (setup.error, setup.left) = (Some(text.clone()), error.left);
                }
                let message = if stopped { Message::info(text) } else { Message::error(text) };
                StartDone { message, session: None, cli: None }
            }
        }
    }

    /// Starts a read of a session. `None`: one runs already, and another follows it.
    pub(super) fn begin_read(&mut self, state: &mut WorkbenchState, id: &str) -> Result<Option<ReadJob>, String> {
        let session = self.open_session(id)?;
        if self.code.reads.contains_key(id) {
            self.code.again.insert(id.to_string());
            return Ok(None);
        }
        let cancel = Cancel::new();
        self.code.reads.insert(id.to_string(), cancel.clone());
        state.code.work.entry(id.to_string()).or_default().loading = true;
        Ok(Some(ReadJob { session, place: self.place(), cancel }))
    }

    /// Writes down a read. True when the session has to be read once more.
    pub(super) fn finish_read(&mut self, state: &mut WorkbenchState, id: &str, result: Option<Result<Vec<TreeRead>, String>>) -> bool {
        self.code.reads.remove(id);
        let again = self.code.again.remove(id);
        let Some(session) = state.code.session(id).cloned() else {
            state.code.work.remove(id);
            return false;
        };
        let read = state.code.work.entry(id.to_string()).or_default();
        read.loading = false;
        match result {
            None => {}
            Some(Err(error)) => read.error = Some(error),
            Some(Ok(mut trees)) => {
                // The switch may have been moved during the read.
                for tree in &mut trees {
                    tree.no_change = session.worktrees.iter().any(|t| t.repository_id == tree.repository && t.no_change);
                }
                *read = WorkRead { at: now_ms(), loading: false, error: None, trees: Arc::new(trees) };
            }
        }
        again
    }

    pub(super) fn set_no_change(&mut self, state: &mut WorkbenchState, id: &str, repository: &str, on: bool) -> Result<(), String> {
        self.change_session(state, id, |s| s.worktrees.iter_mut().filter(|t| t.repository_id == repository).for_each(|t| t.no_change = on))?;
        if let Some(read) = state.code.work.get_mut(id) {
            Arc::make_mut(&mut read.trees).iter_mut().filter(|t| t.repository == repository).for_each(|t| t.no_change = on);
        }
        Ok(())
    }

    /// Opens the question before a session is closed.
    pub(super) fn begin_ask_close(&mut self, state: &mut WorkbenchState, id: &str) -> Result<AskCloseJob, String> {
        let session = self.open_session(id)?;
        if state.code.close.as_ref().is_some_and(|c| c.closing) {
            return Err(LOCKED.into());
        }
        if let Some(older) = self.code.close.take() {
            older.cancel();
        }
        let running = state.code.tabs_of(id).iter().filter(|t| t.program).count();
        state.code.close = Some(CloseQuestion { session: id.to_string(), trees: Vec::new(), running, checking: true, closing: false });
        let cancel = Cancel::new();
        self.code.close = Some(cancel.clone());
        Ok(AskCloseJob { session, place: self.place(), cancel })
    }

    pub(super) fn finish_ask_close(&mut self, state: &mut WorkbenchState, id: &str, result: Option<Result<Vec<TreeCheck>, String>>) -> Option<Message> {
        // Dismissed, or asked about another session meanwhile.
        let question = state.code.close.as_mut().filter(|c| c.session == id && c.checking)?;
        self.code.close = None;
        match result? {
            Ok(trees) => {
                (question.trees, question.checking) = (trees, false);
                None
            }
            Err(error) => {
                state.code.close = None;
                Some(Message::error(error))
            }
        }
    }

    /// Closes the questions. A session that is being closed goes on.
    pub(super) fn dismiss_close(&mut self, state: &mut WorkbenchState) {
        state.code.close_tab = None;
        state.code.pair_ask = None;
        if state.code.close.as_ref().is_some_and(|c| !c.closing) {
            state.code.close = None;
            if let Some(cancel) = self.code.close.take() {
                cancel.cancel();
            }
        }
    }

    /// The person agreed to the question. The terminals of the session have to end before the
    /// job runs.
    pub(super) fn begin_close(&mut self, state: &mut WorkbenchState, id: &str) -> Result<CloseJob, String> {
        let session = self.open_session(id)?;
        let Some(question) = state.code.close.as_mut().filter(|c| c.session == id && !c.checking) else {
            return Err("Look at what closing removes first.".into());
        };
        if !question.can_close() {
            return Err(NOTHING_TO_CLOSE.into());
        }
        question.closing = true;
        self.code.locked.insert(session.ticket_id.clone());
        if let Some(read) = self.code.reads.get(id) {
            read.cancel();
        }
        self.code.again.remove(id);
        Ok(CloseJob { session, seen: question.trees.clone(), store: self.sessions.clone(), place: self.place(), cancel: Cancel::new() })
    }

    pub(super) fn finish_close(&mut self, state: &mut WorkbenchState, session: &CodeSession, result: Result<git::Closed, String>) -> Message {
        self.code.locked.remove(&session.ticket_id);
        state.code.close = None;
        let loaded = self.sessions.load();
        self.publish(state);
        let message = match result {
            Ok(closed) => {
                let trees: Vec<(String, PathBuf)> = session.worktrees.iter().map(|t| (t.name.clone(), t.path.clone())).collect();
                if closed.kept.is_empty() && state.code.ticket.as_deref() == Some(session.ticket_id.as_str()) {
                    state.code.ticket = None;
                }
                let text = closed_text(session.ticket_number, &closed.kept, &trees);
                if closed.kept.is_empty() { Message::info(text) } else { Message::error(text) }
            }
            Err(error) => Message::error(format!("The code session of ticket {} was not closed. {error}", session.ticket_number)),
        };
        match loaded {
            Ok(_) => message,
            Err(error) => Message::error(format!("{} The code sessions could not be read. {error}", message.text)),
        }
    }

    /// Remembers which CLI worked in a session.
    pub(super) fn remember_author(&mut self, state: &mut WorkbenchState, id: &str, kind: CliKind) -> Result<(), String> {
        let current = self.sessions.get(id)?.author_cli;
        match author_after(current.as_deref(), kind) {
            Some(names) => self.change_session(state, id, |s| s.author_cli = Some(names)),
            None => Ok(()),
        }
    }
}

// ---------- the move of the ticket ----------

/// Whether a ticket is where the work on it belongs: IN PROGRESS, and for a shared one with the
/// account of its workspace as the owner.
fn is_started(state: &WorkbenchState, ticket: &Ticket) -> bool {
    let account = state.workspace(&ticket.workspace).account;
    let mine = ticket.remote.as_ref().is_none_or(|r| r.owner.as_deref().is_none_or(|o| account.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(o))));
    ticket.status == TicketStatus::InProgress && mine
}

fn ticket_in<'a>(state: &'a WorkbenchState, id: &str) -> Option<&'a Ticket> {
    state.all_tickets.iter().find(|t| t.id == id)
}

/// The next step of the move of a ticket with an open session. Never without a session.
pub(super) fn move_step(state: &mut WorkbenchState, id: &str, focus: bool) -> MoveStep {
    let Some(ticket) = ticket_in(state, id).cloned() else { return MoveStep::Nothing };
    if state.code.session_of(id).is_none() || is_started(state, &ticket) {
        state.code.moves.remove(id);
        return MoveStep::Nothing;
    }
    if !ticket.is_shared() {
        return MoveStep::Go;
    }
    if ticket.status == TicketStatus::InProgress {
        // Someone else works on it. Only Take over changes that, and it has its own question.
        let owner = ticket.remote.as_ref().and_then(|r| r.owner.clone()).unwrap_or_default();
        state.code.moves.insert(id.into(), TicketMove::Failed(format!("{owner} has this ticket now. Use Take over to start it anyway.")));
        state.shared.assigned_to.insert(id.into(), owner);
        return MoveStep::Nothing;
    }
    if focus {
        state.code.moves.insert(id.into(), TicketMove::Failed(MOVE_STOPPED.into()));
        return MoveStep::Nothing;
    }
    if state.github.work.is_some() {
        state.code.moves.insert(id.into(), TicketMove::Waiting);
        return MoveStep::Wait;
    }
    MoveStep::Go
}

/// Writes down how a move ended, with `why` when the ticket is not there. Returns the message.
pub(super) fn settle_move(state: &mut WorkbenchState, id: &str, why: &str) -> Option<Message> {
    let ticket = ticket_in(state, id)?.clone();
    if is_started(state, &ticket) {
        state.code.moves.remove(id);
        return None;
    }
    let why = if why.trim().is_empty() { "The move did not happen." } else { why.trim() };
    state.code.moves.insert(id.into(), TicketMove::Failed(why.into()));
    Some(move_message(&ticket, why))
}

fn move_message(ticket: &Ticket, why: &str) -> Message {
    let now = match (ticket.is_shared(), ticket.status) {
        (false, _) => "",
        // Someone else has it: the state on GitHub is theirs.
        (true, TicketStatus::InProgress) => "",
        (true, _) if why.contains("may have reached GitHub") => "",
        (true, _) => " GitHub has the old state.",
    };
    Message { link: Some(Page::Code), ..Message::error(format!("The code session of ticket {} is open, but the ticket did not move.{now} {why}", ticket.number)) }
}

/// The ticket that waited for a GitHub call that is done now.
pub(super) fn waiting_move(state: &WorkbenchState) -> Option<String> {
    state.code.moves.iter().find(|(_, m)| **m == TicketMove::Waiting).map(|(id, _)| id.clone())
}

/// The ticket whose move was the GitHub call that is done now.
pub(super) fn running_move(state: &WorkbenchState) -> Option<String> {
    state.code.moves.iter().find(|(_, m)| **m == TicketMove::Running).map(|(id, _)| id.clone())
}

/// Moves that were waiting when Meeting focus started: a write follows only an action of the
/// person, so they are offered again instead.
fn stop_waiting_moves(state: &mut WorkbenchState) -> Vec<Message> {
    let waiting: Vec<String> = state.code.moves.iter().filter(|(_, m)| **m == TicketMove::Waiting).map(|(id, _)| id.clone()).collect();
    waiting.iter().filter_map(|id| settle_move(state, id, MOVE_STOPPED)).collect()
}

/// Forgets what belongs to tickets and sessions that are gone. Part of `publish`.
pub(super) fn prune(state: &mut WorkbenchState) {
    let tickets = Arc::clone(&state.all_tickets);
    let known = |id: &str| tickets.iter().find(|t| t.id == id);
    let started: Vec<String> = state
        .code
        .moves
        .keys()
        .filter(|id| known(id).is_none_or(|t| is_started(state, t)) || state.code.session_of(id).is_none())
        .cloned()
        .collect();
    let workspace = state.active_workspace.clone();
    let unavailable = state.code.ticket.as_ref().is_some_and(|id| {
        !state.visible_ticket(&workspace, id)
            || state.code.session_of(id).is_some_and(|s| state.session_ticket(s).is_none())
    });
    let code = &mut state.code;
    code.moves.retain(|id, _| !started.contains(id));
    let sessions = Arc::clone(&code.sessions);
    let open = |id: &str| sessions.iter().any(|s| s.id == id && !s.closed);
    code.work.retain(|id, _| open(id));
    code.folders.retain(|f| f.linked_project(&state.all_projects).is_some());
    code.last_tab.retain(|id, _| open(id) || code.folders.iter().any(|f| &f.id == id));
    let creating = code.setup.as_ref().is_some_and(|s| s.phase == Phase::Creating);
    let moved = std::mem::replace(&mut code.workspace, workspace.clone()) != workspace;
    if code.direct.is_some() && (moved || code.current_folder().is_none()) {
        code.direct = None;
        code.active = None;
    }
    if unavailable || (moved && code.ticket.is_some()) {
        code.ticket = None;
        code.active = None;
    }
    if !creating && code.setup.as_ref().is_some_and(|s| Some(&s.ticket) != code.ticket.as_ref()) {
        code.setup = None;
    }
}

// ---------- the store: actions of the person ----------

impl Store {
    pub(super) fn code_action(&mut self, action: CodeAction, cx: &mut Context<Self>) {
        let waits = matches!(
            action,
            CodeAction::Choose(_)
                | CodeAction::OpenProject { .. }
                | CodeAction::ProjectSession(_)
                | CodeAction::RenameTicketSession { .. }
                | CodeAction::Implement { .. }
                | CodeAction::ApproveAndOpen(_)
                | CodeAction::Recheck
                | CodeAction::FindPrograms
                | CodeAction::Start { .. }
                | CodeAction::OpenShell(_)
                | CodeAction::OpenCli { .. }
                | CodeAction::RestartTab(_)
                | CodeAction::ResumeChat(_)
                | CodeAction::RefreshWork(_)
                | CodeAction::AskClose(_)
                | CodeAction::CloseSession(_)
                | CodeAction::RetryMove(_)
                | CodeAction::PairSend { .. }
                | CodeAction::PairCopy(_)
                | CodeAction::PairGoOn(_)
        );
        if waits && self.state.focus_active() {
            // Held once: more of the same would push out of the summary what happened.
            if !self.state.workbench.held.iter().any(|m| m.text == FOCUS_WAITS) {
                self.workbench_message(Message::info(FOCUS_WAITS), cx);
            }
            return;
        }
        let save_shell = matches!(action, CodeAction::SetShell(_));
        let before = self.state.workbench.code.active.clone();
        let direct = self.state.workbench.code.direct.clone();
        let result = match action {
            CodeAction::Choose(ticket) => self.choose_ticket(&ticket, cx),
            CodeAction::ProjectSession(action) => self.project_session(action, cx),
            CodeAction::RenameTicketSession { id, name } => {
                if self.state.stealth { return; }
                let Some(w) = self.workbench.as_mut() else { return };
                w.rename_ticket_session(&mut self.state.workbench, &id, &name)
            }
            CodeAction::Implement {
                project,
                repository,
                folder,
                session,
                kind,
            } => {
                if self.state.stealth {
                    return;
                }
                let Some(w) = self.workbench.as_mut() else { return };
                w.choose_project(&mut self.state.workbench, &project, &repository).and_then(|()| {
                    let code = &mut self.state.workbench.code;
                    if let Some(id) = session {
                        code.folder(&id).filter(|f| f.project == project && f.repository == repository && f.path() == folder)
                            .ok_or("The selected session changed. Review the destination again.")?;
                        code.activate_folder(&id);
                    }
                    let f = code.current_folder()
                        .filter(|f| f.path() == folder)
                        .ok_or("The project folder changed. Review the destination again.")?;
                    let session = f.id.clone();
                    self.state.page = Page::Code;
                    cx.emit(StoreEvent::OpenPage(Page::Code));
                    self.find_programs(cx);
                    self.open_terminal(&session, Some(kind), Task::Open, None, cx)
                })
            }
            CodeAction::OpenProject { project, repository } => {
                if self.state.stealth { return; }
                let Some(w) = self.workbench.as_mut() else { return };
                w.choose_project(&mut self.state.workbench, &project, &repository).map(|()| {
                    self.state.page = Page::Code;
                    cx.emit(StoreEvent::OpenPage(Page::Code));
                    self.find_programs(cx);
                })
            }
            CodeAction::ApproveAndOpen(ticket) => {
                if self.state.workbench.all_tickets.iter().any(|t| t.id == ticket && !t.approved()) {
                    self.run_change(WorkbenchAction::ApproveTicket(ticket.clone()), cx);
                }
                // A ticket that could not be approved still opens, with that as its problem.
                self.choose_ticket(&ticket, cx)
            }
            CodeAction::SetShell(id) => self.set_shell(id),
            CodeAction::SetCli(kind) => {
                let code = &mut self.state.workbench.code;
                code.cli = Some(kind);
                if let Some(setup) = code.setup.as_mut().filter(|s| s.phase != Phase::Creating) {
                    (setup.cli, setup.cli_missing) = (Some(kind), None);
                }
                Ok(())
            }
            CodeAction::SetExcerpt(on) => {
                if let Some(setup) = self.state.workbench.code.setup.as_mut().filter(|s| s.phase != Phase::Creating) {
                    setup.include_excerpt = on;
                }
                Ok(())
            }
            CodeAction::Recheck => self.check_plan(cx),
            CodeAction::FindPrograms => {
                // The page says that it looks, until it knows.
                let code = &mut self.state.workbench.code;
                (code.clis, code.shells) = (Vec::new(), Vec::new());
                self.find_programs(cx);
                Ok(())
            }
            CodeAction::Start { plan_only } => self.start_session(plan_only, cx),
            CodeAction::CancelStart => {
                if let Some(w) = self.workbench.as_mut() {
                    w.cancel_start(&mut self.state.workbench);
                }
                Ok(())
            }
            CodeAction::OpenShell(session) => self.open_terminal(&session, None, Task::Open, None, cx),
            CodeAction::OpenCli { session, plan_only } => self.open_cli(&session, plan_only, cx),
            CodeAction::SelectTab(id) => {
                let w = &mut self.state.workbench;
                if w.code.tab(&id).is_some_and(|tab| w.tab_available(tab)) {
                    w.code.select(&id);
                }
                Ok(())
            }
            CodeAction::NextTab => self.step_tab(1),
            CodeAction::PreviousTab => self.step_tab(-1),
            CodeAction::CloseTab { id, confirmed } => self.close_tab(id, confirmed, cx),
            CodeAction::RestartTab(id) => self.restart_tab(&id, Task::Open, cx),
            CodeAction::ResumeChat(id) => self.restart_tab(&id, Task::Resume, cx),
            CodeAction::SetNoChange { session, repository, on } => match self.workbench.as_mut() {
                Some(w) => w.set_no_change(&mut self.state.workbench, &session, &repository, on),
                None => Ok(()),
            },
            CodeAction::RefreshWork(session) => self.read_work(&session, cx),
            CodeAction::AskClose(session) => self.ask_close(session, cx),
            CodeAction::CloseSession(session) => self.close_session(&session, cx),
            CodeAction::DismissClose => {
                if let Some(w) = self.workbench.as_mut() {
                    w.dismiss_close(&mut self.state.workbench);
                }
                Ok(())
            }
            CodeAction::QuitKeepingTerminals => {
                if self.state.workbench.code.quit.take().is_some() {
                    self.keep_terminals = true;
                    cx.emit(StoreEvent::Quit);
                }
                Ok(())
            }
            CodeAction::AnswerQuit(yes) => {
                if self.state.workbench.code.quit.take().is_some() && yes {
                    self.keep_terminals = false;
                    cx.emit(StoreEvent::Quit);
                }
                // The question can be on the page during Meeting focus too.
                cx.notify();
                Ok(())
            }
            CodeAction::CopySessionPath(session) => self.copy_text(session_path(&self.state.workbench.code, &session), "Folder copied.", cx),
            CodeAction::CopyBranch { session, repository } => self.copy_text(branch_name(&self.state.workbench.code, &session, &repository), "Branch name copied.", cx),
            CodeAction::RetryMove(ticket) => {
                self.retry_move(&ticket, cx);
                Ok(())
            }
            CodeAction::PairSend { session, close } => self.pair_send(&session, close, cx),
            CodeAction::PairCopy(session) => self.pair_copy(&session, cx),
            CodeAction::PairGoOn(session) => self.pair_go_on(&session),
        };
        if let Err(error) = result {
            self.workbench_message(Message::error(error), cx);
        }
        let code = &self.state.workbench.code;
        if save_shell || code.active != before || code.direct != direct {
            self.save_sessions();
            self.reconnect_terminals(cx);
        }
        self.code_changed(cx);
    }

    /// Draws the pages again. During Meeting focus nothing of the Code page is on them.
    fn code_changed(&mut self, cx: &mut Context<Self>) {
        if !self.state.focus_active() {
            cx.emit(StoreEvent::WorkbenchChanged);
            cx.notify();
        }
    }

    fn choose_ticket(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.state.stealth {
            return Ok(());
        }
        let Some(w) = self.workbench.as_mut() else { return Ok(()) };
        let job = w.begin_choose(&mut self.state.workbench, id)?;
        self.state.page = Page::Code;
        cx.emit(StoreEvent::OpenPage(Page::Code));
        match job {
            Some(job) => self.run_check(job, cx),
            None => {
                self.find_programs(cx);
                let code = &self.state.workbench.code;
                if let Some(session) = code.current().map(|s| s.id.clone()).filter(|id| !code.work.contains_key(id)) {
                    return self.read_work(&session, cx);
                }
            }
        }
        Ok(())
    }

    /// The Code page was opened from the sidebar.
    pub fn code_opened(&mut self, cx: &mut Context<Self>) {
        self.find_programs(cx);
        self.look_for_clis(cx);
        self.recheck_old_plan(cx);
    }

    /// Looks for the CLIs and shells of this PC when they are not known yet; every check of a plan
    /// looks again.
    fn find_programs(&mut self, cx: &mut Context<Self>) {
        let Some(w) = self.workbench.as_ref().filter(|_| self.state.workbench.code.shells.is_empty() && !self.state.focus_active()) else { return };
        let search = w.runtime().spawn_blocking(w.code.find);
        cx.spawn(async move |this, cx| {
            let Ok(programs) = search.await else { return };
            let _ = this.update(cx, |store, cx| {
                store.state.workbench.code.set_programs(&programs);
                store.code_changed(cx);
            });
        })
        .detach();
    }

    fn set_shell(&mut self, id: String) -> Result<(), String> {
        let code = &mut self.state.workbench.code;
        if !code.shells.iter().any(|s| s.id == id) {
            return Err("This shell was not found on this PC.".into());
        }
        if let Some(folder) = code.folders.iter_mut().find(|f| Some(&f.id) == code.direct.as_ref()) {
            folder.shell = Some(id);
            return Ok(());
        }
        if let Some(setup) = code.setup.as_mut() {
            if setup.phase != Phase::Creating {
                setup.shell = Some(id);
            }
            return Ok(());
        }
        let Some(session) = code.current().map(|s| s.id.clone()) else { return Ok(()) };
        match self.workbench.as_mut() {
            Some(w) => w.change_session(&mut self.state.workbench, &session, |s| s.shell = Some(id)),
            None => Ok(()),
        }
    }

    fn check_plan(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(w) = self.workbench.as_mut() else { return Ok(()) };
        let job = w.begin_check(&mut self.state.workbench)?;
        self.run_check(job, cx);
        Ok(())
    }

    fn run_check(&mut self, job: CheckJob, cx: &mut Context<Self>) {
        let Some(w) = self.workbench.as_ref() else { return };
        let running = w.runtime().spawn_blocking(move || job.run());
        cx.spawn(async move |this, cx| {
            let checked = running.await;
            let _ = this.update(cx, |store, cx| {
                let Some(w) = store.workbench.as_mut() else { return };
                match checked {
                    Ok(checked) => drop(w.finish_check(&mut store.state.workbench, checked)),
                    Err(_) => {
                        if let Some(setup) = store.state.workbench.code.setup.as_mut().filter(|s| s.phase == Phase::Checking) {
                            (setup.phase, setup.error) = (Phase::Failed, Some(STOPPED.into()));
                        }
                    }
                }
                store.code_changed(cx);
            });
        })
        .detach();
    }

    /// Checks the plan on the open page again when the ticket or its project changed, so that a
    /// fixed problem goes away by itself. Called after changes of stored data.
    pub(super) fn recheck_old_plan(&mut self, cx: &mut Context<Self>) {
        if self.state.page != Page::Code || self.state.focus_active() {
            return;
        }
        let old = self.workbench.as_ref().is_some_and(|w| w.plan_is_old(&self.state.workbench));
        let stopped = self.state.workbench.code.setup.as_ref().is_some_and(|s| s.error.as_deref() == Some(STOPPED_BY_FOCUS));
        if old || stopped {
            let _ = self.check_plan(cx);
            self.code_changed(cx);
        }
    }

    fn start_session(&mut self, plan_only: bool, cx: &mut Context<Self>) -> Result<(), String> {
        // A second press, or a press on both buttons: the first one counts.
        if self.state.workbench.code.setup.as_ref().is_some_and(|s| s.phase == Phase::Creating) {
            return Ok(());
        }
        let Some(w) = self.workbench.as_mut() else { return Ok(()) };
        let job = match w.begin_start(&mut self.state.workbench) {
            Ok(job) => job,
            Err(error) => {
                if error == TICKET_CHANGED {
                    let _ = self.check_plan(cx);
                }
                return Err(error);
            }
        };
        let ticket = job.plan.ticket.id.clone();
        let folders: Vec<PathBuf> = job.plan.trees.iter().map(|t| t.path.clone()).collect();
        let running = w.runtime().spawn_blocking(move || job.run());
        self.watch_folders(ticket.clone(), folders, cx);
        cx.spawn(async move |this, cx| {
            let result = running.await.unwrap_or_else(|_| Err(StartError::from("The start ended in the middle. Look at the folder of the ticket before you start again.".to_string())));
            let _ = this.update(cx, |store, cx| store.session_started(&ticket, plan_only, result, cx));
        })
        .detach();
        Ok(())
    }

    /// Counts the folders a start has begun, twice a second.
    fn watch_folders(&mut self, ticket: String, folders: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(handle) = self.workbench.as_ref().map(|w| w.runtime().handle().clone()) else { return };
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                let folders = folders.clone();
                let Ok(made) = handle.spawn_blocking(move || folders.iter().filter(|f| f.join(".git").exists()).count()).await else { return };
                let goes_on = this.update(cx, |store, cx| {
                    let Some(setup) = store.state.workbench.code.setup.as_mut().filter(|s| s.ticket == ticket && s.phase == Phase::Creating) else { return false };
                    if std::mem::replace(&mut setup.made, made) != made {
                        store.code_changed(cx);
                    }
                    true
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn session_started(&mut self, ticket: &str, plan_only: bool, result: Result<Started, StartError>, cx: &mut Context<Self>) {
        let Some(w) = self.workbench.as_mut() else { return };
        let done = w.finish_start(&mut self.state.workbench, ticket, result);
        self.workbench_message(done.message, cx);
        if let Some(session) = done.session {
            // During Meeting focus the folders are there and nothing opens.
            if !self.state.focus_active()
                && let Err(error) = self.open_terminal(&session.id, done.cli, if plan_only { Task::Plan } else { Task::Work }, None, cx)
            {
                self.workbench_message(Message::error(error), cx);
            }
            if done.cli.is_none() && !self.state.focus_active() {
                self.workbench_message(Message::info("Claude Code and Codex were not found, so the terminal opened without one."), cx);
            }
            self.move_to_progress(ticket, cx);
        }
        self.code_changed(cx);
    }

    // ---------- the move of the ticket ----------

    /// Moves a ticket whose session is open: now, or after the GitHub call that runs.
    fn move_to_progress(&mut self, ticket: &str, cx: &mut Context<Self>) {
        let focus = self.state.focus_active();
        match move_step(&mut self.state.workbench, ticket, focus) {
            MoveStep::Nothing => {
                if let Some(TicketMove::Failed(why)) = self.state.workbench.code.moves.get(ticket).cloned()
                    && let Some(message) = settle_move(&mut self.state.workbench, ticket, &why)
                {
                    self.workbench_message(message, cx);
                }
            }
            MoveStep::Wait => {}
            MoveStep::Go => {
                let before = self.state.notice.as_ref().map(|n| n.at);
                self.workbench_action(WorkbenchAction::MoveTicket { id: ticket.into(), status: TicketStatus::InProgress }, cx);
                if self.state.workbench.github.work.is_some() {
                    self.state.workbench.code.moves.insert(ticket.into(), TicketMove::Running);
                    return;
                }
                if ticket_in(&self.state.workbench, ticket).is_some_and(|t| is_started(&self.state.workbench, t)) {
                    self.state.workbench.code.moves.remove(ticket);
                    return;
                }
                // Refused before anything was sent: the message that was shown or held says why.
                let shown = self.state.notice.as_ref().filter(|n| n.error && Some(n.at) != before).map(|n| n.text.clone());
                let why = if self.state.focus_active() { self.state.workbench.held.pop().map(|m| m.text) } else { shown }.unwrap_or_default();
                if let Some(message) = settle_move(&mut self.state.workbench, ticket, &why) {
                    self.workbench_message(message, cx);
                }
            }
        }
    }

    /// A GitHub call is done: the move that ran is written down, and one that waited goes on.
    pub(super) fn code_after_github(&mut self, cx: &mut Context<Self>) {
        // The answer of a call can start the next one.
        if self.state.workbench.github.work.is_some() {
            return;
        }
        if let Some(ticket) = running_move(&self.state.workbench) {
            let why = self.state.workbench.github.errors.get(&github::Spot::Board).cloned().unwrap_or_default();
            if let Some(message) = settle_move(&mut self.state.workbench, &ticket, &why) {
                // It says what the message of the move said, and that the session is open.
                self.state.workbench.held.retain(|m| m.text != why);
                self.workbench_message(message, cx);
            }
        }
        if let Some(ticket) = waiting_move(&self.state.workbench) {
            self.move_to_progress(&ticket, cx);
        }
        self.recheck_old_plan(cx);
    }

    fn retry_move(&mut self, ticket: &str, cx: &mut Context<Self>) {
        if !matches!(self.state.workbench.code.moves.get(ticket), Some(TicketMove::Waiting | TicketMove::Running)) {
            self.move_to_progress(ticket, cx);
        }
    }

    // ---------- the work of a session ----------

    pub(super) fn read_work(&mut self, session: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.state.focus_active() || self.state.workbench.code.folder(session).is_some() {
            return Ok(());
        }
        let Some(w) = self.workbench.as_mut() else { return Ok(()) };
        let Some(job) = w.begin_read(&mut self.state.workbench, session)? else { return Ok(()) };
        let running = w.runtime().spawn_blocking(move || job.run());
        let id = session.to_string();
        cx.spawn(async move |this, cx| {
            let result = running.await.unwrap_or(None);
            let _ = this.update(cx, |store, cx| {
                let Some(w) = store.workbench.as_mut() else { return };
                if w.finish_read(&mut store.state.workbench, &id, result) {
                    let _ = store.read_work(&id, cx);
                }
                store.code_changed(cx);
            });
        })
        .detach();
        Ok(())
    }

    fn ask_close(&mut self, session: String, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(w) = self.workbench.as_mut() else { return Ok(()) };
        let job = w.begin_ask_close(&mut self.state.workbench, &session)?;
        let running = w.runtime().spawn_blocking(move || job.run());
        cx.spawn(async move |this, cx| {
            let result = running.await.unwrap_or_else(|_| Some(Err("The folders could not be looked at.".into())));
            let _ = this.update(cx, |store, cx| {
                let Some(w) = store.workbench.as_mut() else { return };
                if let Some(message) = w.finish_ask_close(&mut store.state.workbench, &session, result) {
                    store.workbench_message(message, cx);
                }
                store.code_changed(cx);
            });
        })
        .detach();
        Ok(())
    }

    fn close_session(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(w) = self.workbench.as_mut() else { return Ok(()) };
        let job = w.begin_close(&mut self.state.workbench, id)?;
        // A program that works in a folder keeps it in use, so the terminals end first.
        let tabs: Vec<String> = self.state.workbench.code.tabs_of(id).iter().map(|t| t.id.clone()).collect();
        let ending: Vec<Arc<Live>> = tabs.iter().filter_map(|tab| self.terminals.remove(tab)).collect();
        for tab in &tabs {
            self.state.workbench.code.remove_tab(tab);
        }
        if !tabs.is_empty() {
            self.save_sessions();
        }
        let Some(w) = self.workbench.as_ref() else { return Ok(()) };
        let session = job.session.clone();
        let running = w.runtime().spawn_blocking(move || {
            terminals::wait_until_gone(&ending);
            job.run()
        });
        cx.spawn(async move |this, cx| {
            let result = running.await.unwrap_or_else(|_| Err("It stopped in the middle. Look again before closing.".into()));
            let _ = this.update(cx, |store, cx| {
                let Some(w) = store.workbench.as_mut() else { return };
                let message = w.finish_close(&mut store.state.workbench, &session, result);
                store.workbench_message(message, cx);
                if store.state.workbench.code.session(&session.id).is_some() {
                    let _ = store.read_work(&session.id, cx);
                }
                store.code_changed(cx);
            });
        })
        .detach();
        Ok(())
    }

    fn copy_text(&mut self, text: Option<String>, said: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let text = text.ok_or(SESSION_GONE)?;
        crate::clipboard::copy(text, cx);
        self.workbench_message(Message::info(said), cx);
        Ok(())
    }

    // ---------- Meeting focus ----------

    /// Meeting focus is about to start or end (`Store::sync_focus`).
    pub(super) fn code_focus(&mut self, cx: &mut Context<Self>) {
        let active = self.state.focus_active();
        if active == self.state.workbench.was_active {
            return;
        }
        if active {
            for message in focus_started(&mut self.state.workbench, self.workbench.as_mut()) {
                self.workbench_message(message, cx);
            }
            self.terminals.set_cursor(None);
        } else {
            let ended = self.terminals.focus_ended(&mut self.state.workbench.code);
            if let Some(text) = ended.text {
                // It becomes a part of the one summary.
                self.state.workbench.held.push(Message { link: Some(Page::Code), ..Message::info(text) });
            }
            for session in ended.read {
                let _ = self.read_work(&session, cx);
            }
        }
    }
}

/// Stops what Meeting focus stops: checks, reads, questions, and moves that were waiting. A
/// start or a close that runs is finished and written down.
pub(super) fn focus_started(state: &mut WorkbenchState, services: Option<&mut WorkbenchServices>) -> Vec<Message> {
    if let Some(w) = services {
        w.code.cancel_reads();
        w.code.checks += 1;
        w.dismiss_close(state);
    }
    if let Some(setup) = state.code.setup.as_mut().filter(|s| s.phase == Phase::Checking) {
        (setup.phase, setup.cancelling, setup.error) = (Phase::Failed, false, Some(STOPPED_BY_FOCUS.into()));
    }
    for read in state.code.work.values_mut() {
        read.loading = false;
    }
    stop_waiting_moves(state)
}

fn session_path(code: &CodeState, session: &str) -> Option<String> {
    code.folder(session).map(ProjectFolder::path).or_else(|| code.session(session).map(|s| s.folder.as_path())).map(|p| p.to_string_lossy().into_owned())
}

fn branch_name(code: &CodeState, session: &str, repository: &str) -> Option<String> {
    code.session(session)?.worktrees.iter().find(|t| t.repository_id == repository).map(|t| t.branch.clone())
}
