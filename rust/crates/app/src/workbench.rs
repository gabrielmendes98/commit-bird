//! The workbench side of the app (`docs/WORKBENCH.md`): Meeting focus, projects and the
//! local ticket board. It has its own services, runtime, agent provider and working flag,
//! so nothing here can hold up the meeting assistant. Everything that changes data goes
//! through [`WorkbenchServices::perform`], which only sees [`WorkbenchState`].
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use commit_bird_ai::service::AgentProvider;
use commit_bird_ai::tickets::{RepositoryHint, TicketInput};
use commit_bird_core::history::Meeting;
use commit_bird_core::settings::{SHORTCUT_KEYS, normalize_shortcut, setting_default};
use commit_bird_core::workbench::meetings::{MeetingExtras, MeetingExtrasStore, Speaker};
use commit_bird_core::workbench::reviews::ReviewStore;
use commit_bird_core::workbench::sessions::SessionStore;
use commit_bird_core::workbench::{
    IgnoredIssues, DraftTicket, FoundRepository, MeetingRef, MeetingWorkspaces, PERSONAL_WORKSPACE, Project, ProjectStore, Readiness, Repository, Ticket, TicketEdit, TicketStatus, TicketStore, WorkbenchSettings, Workspace,
    WorkspaceKind, WorkspaceStore, discover, github_address,
};
use commit_bird_platform::gh::Cancel;
use commit_bird_core::{Env, Platform};
use gpui_kit::*;
use tokio_util::sync::CancellationToken;

pub use code::{CodeAction, CodeState};
pub use pulls::{PullAction, PullsState};
pub use shared::SharedState;
use commit_bird_core::workbench::keys::Secret;

use crate::agents::{AgentAction, AgentState, AgentWork};
use crate::controller::{Action, Store, StoreEvent};
use crate::github::{self, GithubState, RepoRow, Work};
use crate::model::{AppState, Page};
use crate::people::PeopleState;
use crate::rooms::{RoomAction, RoomState, RoomWork};
use crate::shortcuts;

/// The name the Meeting focus shortcut is registered under. It is not one of
/// `shortcuts::SHORTCUT_KEYS` and not a key of the main settings.
pub const FOCUS_HOTKEY: &str = "FOCUS_HOTKEY";
/// How deep a chosen folder is searched for repositories.
pub const DISCOVER_DEPTH: usize = 3;
/// Held messages named one by one in the summary after Meeting focus.
const SUMMARY_MAX: usize = 3;

const FOCUS_LISTENING: &str = "Meeting focus stays on while listening.";
const FOCUS_SESSION: &str = "Meeting focus stays on until the session ends.";
const SHORTCUT_TAKEN: &str = "Each action needs a different shortcut.";

#[derive(Clone, Debug)]
pub enum WorkbenchAction {
    /// The Meeting focus shortcut.
    ToggleFocus,
    /// The Leave button of the line under the title bar.
    LeaveFocus,
    SetFilter(Filter),
    /// `again`: the person confirmed that the meeting gets more tickets.
    CreateTickets { meeting: String, project: Option<String>, again: bool },
    /// Only the tasks selected in the recap. No model call or remote publication.
    DraftActions { meeting: String, project: Option<String>, again: bool, drafts: Vec<DraftTicket> },
    /// The project of the active workspace that gets draft tickets when a meeting ends.
    SetAutoTickets(Option<String>),
    CancelTickets,
    NewTicket { project: String, title: String, description: String },
    EditTicket { id: String, edit: TicketEdit },
    ApproveTicket(String),
    MoveTicket { id: String, status: TicketStatus },
    DeleteTicket(String),
    CreateProject(String),
    CreateFrom { owner: Workspace, source: ProjectSource },
    RenameProject { id: String, name: String },
    RemoveProject(String),
    /// `owner/name` or a GitHub address of the repository that will hold the board.
    SetBoardRepository { project: String, repository: Option<String> },
    /// Asks for a folder, then ties it to a repository that is not on this PC.
    ChooseRepositoryFolder { project: String, repository: String },
    /// Ties a folder to a repository that is not on this PC, when it is a clone of it.
    SetRepositoryFolder { project: String, repository: String, folder: PathBuf },
    AddFound { project: String, found: Vec<FoundRepository> },
    AddAddress { project: String, address: String },
    RemoveRepository { project: String, repository: String },
    /// Searches the saved folders, or asks for one first when there is none.
    FindRepositories,
    /// Asks for a folder, saves it and searches.
    ChooseFolder,
    AddFolders(Vec<PathBuf>),
    // ---- workspaces and GitHub (read only) ----
    /// Connect or Refresh in Settings: lists the accounts of the GitHub CLI.
    GhConnect,
    SelectWorkspace(String),
    /// Opens "Add workspace" and reads what the account offers. `account` is the one to use.
    OpenAddWorkspace { account: Option<String> },
    CloseAddWorkspace,
    AddWorkspace { kind: WorkspaceKind, account: String, login: String },
    RemoveWorkspace(String),
    /// Opens "Add from GitHub" and reads the repositories of the project's workspace.
    OpenRepositoryList { project: String },
    CloseRepositoryList,
    /// Adds repositories read from GitHub; a clone among `found` is tied to its repository.
    AddGithub { project: String, rows: Vec<RepoRow>, found: Vec<FoundRepository> },
    /// Reads the access of the account to the repositories of the project.
    RefreshAccess { project: String },
    /// `confirmed`: the person agreed to change it although tickets exist.
    SetMeetingWorkspace { meeting: String, workspace: String, confirmed: bool },
    // ---- shared tickets (GitHub Issues of the board repository) ----
    /// The Refresh button of the Board: reads the issues of the board repositories.
    RefreshBoard,
    /// Opens the Publish panel for these drafts and reads the board repository.
    OpenPublish { ids: Vec<String> },
    PublishToggleExcerpt(String),
    PublishUnderstood(bool),
    PublishCancel,
    /// The Publish button of the panel.
    PublishConfirm,
    ToggleSelect(String),
    /// Save to GitHub: writes the local changes of a shared ticket to its issue.
    SaveShared(String),
    /// Starts a ticket although someone else has it. The person confirmed.
    TakeOver(String),
    /// Unlinks on this PC only; the issue stays on GitHub.
    StopSharing(String),
    ResolveConflict { id: String, take_theirs: bool },
    /// Removes the cached shared tickets whose board is no longer visible.
    RemoveHidden,
    /// Copies the link of the issue; no browser is started.
    CopyIssueLink(String),
    // ---- people and invitations (the People section of Settings) ----
    /// "Load people" or Refresh: reads the people of the active workspace.
    LoadPeople,
    /// The repository whose people are shown, in the workspace of an owner. Reads nothing.
    ChoosePeopleRepository(String),
    /// The Invite button: checks what was typed (reads only), then opens the confirm panel.
    OpenInvite { who: String, team: Option<u64>, permission: commit_bird_platform::gh::Permission },
    InviteUnderstood(bool),
    /// Closes the confirm panel. Nothing was sent.
    InviteCancel,
    /// The confirm button of the panel: sends the invitation that was checked.
    InviteConfirm,
    /// Opens the confirm of a pending invitation, by its id.
    OpenCancelInvitation(u64),
    /// Closes that confirm. Nothing was sent.
    KeepInvitation,
    CancelInvitationConfirm,
    // ---- code sessions and pull requests ----
    /// The Code page: sessions, worktrees and terminals.
    Code(CodeAction),
    /// The Pull requests page: drafts, their state and reviews.
    Pull(PullAction),
    /// The agent in a remote meeting.
    Agent(AgentAction),
    /// The voice room of a project.
    Room(RoomAction),
    /// Stores a key of the workbench in the Credential Manager.
    SaveKey { key: &'static str, value: Secret },
}

/// The action of a registered shortcut that is not one of `SHORTCUT_KEYS`.
pub fn hotkey_action(name: &str) -> Option<Action> {
    (name == FOCUS_HOTKEY).then_some(Action::Workbench(WorkbenchAction::ToggleFocus))
}

// ---------- state ----------

/// Which tickets the board shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    NoProject,
    Project(String),
}

/// The ticket creation that is running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Working {
    pub meeting_id: String,
    pub meeting_title: String,
    /// Changing the visible board is fine. Moving this meeting to a different
    /// account while its draft is being generated requires another review.
    owner: Workspace,
    /// Started by the end of the meeting, not by a press.
    pub auto: bool,
}

/// A workbench message, shown as a notice or held during Meeting focus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub text: String,
    pub error: bool,
    pub link: Option<Page>,
}

impl Message {
    pub(crate) fn info(text: impl Into<String>) -> Self {
        Self { text: text.into(), error: false, link: None }
    }

    pub(crate) fn error(text: impl Into<String>) -> Self {
        Self { text: text.into(), error: true, link: None }
    }
}

/// What the workbench pages show. Kept apart from the state of the meeting assistant.
#[derive(Clone, Debug, Default)]
pub struct WorkbenchState {
    /// Meeting focus switched on by hand.
    pub focus: bool,
    /// Whether Meeting focus was active when it was last looked at.
    pub(crate) was_active: bool,
    /// The tickets and projects of the active workspace: what Board and Projects show.
    pub tickets: Arc<Vec<Ticket>>,
    pub projects: Arc<Vec<Project>>,
    /// Those of every workspace.
    pub all_tickets: Arc<Vec<Ticket>>,
    pub all_projects: Arc<Vec<Project>>,
    pub(crate) project_names: Arc<BTreeMap<String, String>>,
    /// Personal first. Empty only before the first load, which means Personal alone.
    pub workspaces: Arc<Vec<Workspace>>,
    /// `personal` or a workspace id; empty means Personal.
    pub active_workspace: String,
    /// Pinned until the local meeting ends, including while paused.
    pub listening_workspace: Option<String>,
    /// Meeting id to workspace id, for the meetings that are not Personal.
    pub meeting_workspaces: Arc<BTreeMap<String, String>>,
    pub(crate) archive_links_unavailable: bool,
    /// The source and the speakers of the meetings that this PC did not hear itself.
    pub meeting_extras: Arc<BTreeMap<String, MeetingExtras>>,
    pub github: GithubState,
    pub shared: SharedState,
    pub people: PeopleState,
    pub code: CodeState,
    pub pulls: PullsState,
    pub agent: AgentState,
    pub room: RoomState,
    /// Last disk check, keyed by repository id. Missing while checking.
    pub readiness: Arc<BTreeMap<String, Readiness>>,
    pub(crate) readiness_check: u64,
    pub filter: Filter,
    /// The project chosen for the last ticket creation of this run.
    pub(crate) last_project: Option<Option<String>>,
    pub working: Option<Working>,
    /// Messages held during Meeting focus.
    pub held: Vec<Message>,
    pub focus_hotkey: String,
    pub focus_registered: bool,
    pub repo_folders: Vec<PathBuf>,
    /// As they are stored, for the form in Settings.
    pub settings: WorkbenchSettings,
    pub finding: bool,
    /// The result of the last search; `None` before the first one.
    pub found: Option<Arc<Vec<FoundRepository>>>,
}

impl WorkbenchState {
    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == id)
    }

    /// The project of a ticket, when it still exists.
    pub fn project_of(&self, ticket: &Ticket) -> Option<&Project> {
        ticket.project_id.as_deref().and_then(|id| self.project(id))
    }

    /// The workspace Board and Projects show.
    pub fn active(&self) -> Workspace {
        self.workspace(&self.active_workspace)
    }

    pub fn workspace(&self, id: &str) -> Workspace {
        self.workspaces.iter().find(|w| w.id == id).cloned().unwrap_or_else(Workspace::personal)
    }

    pub fn is_personal(&self) -> bool {
        self.active_workspace.is_empty() || self.active_workspace == PERSONAL_WORKSPACE
    }

    pub(crate) fn needs_archive_choice(&self) -> bool {
        !self.meeting_workspaces.is_empty() || self.workspaces.iter().any(|w| w.id != PERSONAL_WORKSPACE)
    }

    /// Never infer the source of an archive question from a board, project
    /// or CLI login. A stale selection must not silently become Personal.
    pub(crate) fn archive_owner(&self, chosen: Option<&Workspace>) -> Option<Workspace> {
        if self.archive_links_unavailable { return None; }
        match chosen {
            Some(owner) => self.workspaces.iter().find(|w| *w == owner).cloned(),
            None if !self.needs_archive_choice() => Some(Workspace::personal()),
            None => None,
        }
    }

    pub(crate) fn archive_group<'a>(&self, chosen: Option<&Workspace>, visible: impl Iterator<Item=&'a str>) -> ArchiveSource {
        let Some(owner) = self.archive_owner(chosen) else { return ArchiveSource::Unselected };
        let here = |id: &str| self.meeting_workspaces.get(id).map_or(PERSONAL_WORKSPACE, String::as_str) == owner.id;
        let ids = ask_pick(visible, |id| *id, Some(&here)).into_iter().map(str::to_owned).collect();
        ArchiveSource::Group { owner, ids }
    }

    /// The workspace of a saved meeting; Personal unless one was chosen.
    pub fn meeting_workspace(&self, meeting: &str) -> String {
        self.meeting_workspaces.get(meeting).cloned().unwrap_or_else(|| PERSONAL_WORKSPACE.into())
    }

    pub fn projects_in(&self, workspace: &str) -> Vec<&Project> {
        self.all_projects.iter().filter(|p| p.workspace == workspace).collect()
    }

    pub fn repository_name(&self, id: &str) -> Option<&str> {
        self.all_projects.iter().flat_map(|p| p.repositories.iter()).find(|r| r.id == id).map(|r| r.name.as_str())
    }

    /// Rendering a project never reads the disk.
    pub fn repository_status(&self, repository: &Repository) -> Option<Readiness> {
        match repository.path {
            None => Some(Readiness::NotOnThisPc),
            Some(_) => self.readiness.get(&repository.id).copied(),
        }
    }

    fn matches(&self, ticket: &Ticket) -> bool {
        match &self.filter {
            Filter::All => true,
            // A ticket whose project was removed has no project.
            Filter::NoProject => self.project_of(ticket).is_none(),
            Filter::Project(id) => ticket.project_id.as_deref() == Some(id),
        }
    }

    /// The tickets of one board column, with the filter applied, newest number first.
    pub fn column(&self, status: TicketStatus) -> Vec<&Ticket> {
        let mut tickets: Vec<&Ticket> = self.tickets.iter().filter(|t| t.status == status && self.matches(t)).collect();
        tickets.sort_by_key(|t| std::cmp::Reverse(t.number));
        tickets
    }

    /// The count beside Board in the sidebar.
    pub fn open_count(&self) -> usize {
        self.tickets.iter().filter(|t| t.status != TicketStatus::Done).count()
    }

    /// Tickets of the meeting in every workspace.
    pub fn meeting_count(&self, meeting: &str) -> usize {
        self.all_tickets.iter().filter(|t| t.meeting_id.as_deref() == Some(meeting)).count()
    }

    /// The project chosen by default for new tickets of the active workspace.
    pub fn default_project(&self) -> Option<String> {
        self.default_project_in(&self.active_workspace)
    }

    /// The project chosen by default for new tickets in `workspace`: the last one used, if
    /// it is still there and belongs to it.
    pub fn default_project_in(&self, workspace: &str) -> Option<String> {
        let workspace = if workspace.is_empty() { PERSONAL_WORKSPACE } else { workspace };
        let last = match &self.last_project {
            Some(chosen) => chosen.clone(),
            None => self.all_tickets.iter().rfind(|t| t.workspace == workspace).and_then(|t| t.project_id.clone()),
        };
        last.filter(|id| self.all_projects.iter().any(|p| &p.id == id && p.workspace == workspace))
    }
}

/// The columns to the left and right of a ticket's column.
pub fn neighbours(status: TicketStatus) -> (Option<TicketStatus>, Option<TicketStatus>) {
    let at = TicketStatus::ALL.iter().position(|s| *s == status).unwrap_or(0);
    (at.checked_sub(1).map(|i| TicketStatus::ALL[i]), TicketStatus::ALL.get(at + 1).copied())
}

/// `text` on one line, for titles that come from an AI.
pub fn one_line(text: &str) -> String {
    let spaced: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    spaced.split(' ').filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

mod archive;
pub(crate) use archive::ArchiveSource;
use archive::ASK_MEETINGS_MAX;

/// The meetings "Ask AI" reads: those in scope (all without a scope), the first
/// [`ASK_MEETINGS_MAX`] of them in the order given. The scope is applied before the cap.
pub fn ask_pick<T>(listed: impl IntoIterator<Item=T>, id: impl Fn(&T) -> &str, in_scope: Option<&dyn Fn(&str) -> bool>) -> Vec<T> {
    listed.into_iter().filter(|m| in_scope.is_none_or(|f| f(id(m)))).take(ASK_MEETINGS_MAX).collect()
}

/// Milliseconds since 1970.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub(crate) fn quoted(title: &str) -> String {
    let title = one_line(title);
    let short: String = title.chars().take(60).collect();
    if short == title { format!("“{title}”") } else { format!("“{}…”", short.trim_end()) }
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

// ---------- Meeting focus ----------

/// The shortcut and the Leave button. Returns why Meeting focus stays as it is.
fn toggle_focus(state: &mut AppState) -> Result<(), &'static str> {
    if state.listening {
        return Err(FOCUS_LISTENING);
    }
    if state.session_open() {
        return Err(FOCUS_SESSION);
    }
    state.workbench.focus = !state.workbench.focus;
    Ok(())
}

/// What Meeting focus starting or ending did.
#[derive(Debug, Default, PartialEq, Eq)]
struct FocusChange {
    /// Meeting focus just started: a running GitHub call is cancelled.
    started: bool,
    closed_page: bool,
    /// The summary of the messages that were held.
    summary: Option<Message>,
}

/// Notices that Meeting focus started or ended since the last call. Starting closes an
/// open WORK page; ending returns the summary of the held messages.
fn sync_focus(state: &mut AppState) -> Option<FocusChange> {
    let active = state.focus_active();
    if active == state.workbench.was_active {
        return None;
    }
    state.workbench.was_active = active;
    if !active {
        return Some(FocusChange { summary: summary(std::mem::take(&mut state.workbench.held)), ..Default::default() });
    }
    let closed_page = state.page.is_work();
    if closed_page {
        state.page = Page::Meeting;
    }
    Some(FocusChange { started: true, closed_page, summary: None })
}

/// Holds a message during Meeting focus; otherwise returns it to be shown.
fn hold(state: &mut AppState, message: Message) -> Option<Message> {
    if !state.focus_active() {
        return Some(message);
    }
    state.workbench.held.push(message);
    None
}

/// One message for everything held.
fn summary(held: Vec<Message>) -> Option<Message> {
    if held.is_empty() {
        return None;
    }
    let named: Vec<&str> = held.iter().take(SUMMARY_MAX).map(|m| m.text.as_str()).collect();
    let more = match held.len().saturating_sub(SUMMARY_MAX) {
        0 => String::new(),
        n => format!(" And {}.", plural(n, "more message", "more messages")),
    };
    Some(Message {
        text: format!("While Meeting focus was on: {}{more}", named.join(" ")),
        error: held.iter().any(|m| m.error),
        link: held.iter().find_map(|m| m.link),
    })
}

/// Whether one of the main shortcuts in `env` is the Meeting focus shortcut.
fn taken_by_main(focus: &str, env: &Env) -> bool {
    let focus = focus.trim();
    if focus.is_empty() {
        return false;
    }
    let wanted = normalize_shortcut(focus, Platform::current());
    SHORTCUT_KEYS.iter().any(|key| {
        let value = env.get(*key).map(String::as_str).or_else(|| setting_default(key)).unwrap_or("").trim();
        !value.is_empty() && normalize_shortcut(value, Platform::current()) == wanted
    })
}

// ---------- services ----------

/// A ticket creation, ready to run.
struct TicketJob {
    meeting: MeetingRef,
    project: Option<String>,
    input: TicketInput,
    provider: Arc<dyn AgentProvider>,
    cancel: CancellationToken,
}

/// What an action did.
#[derive(Debug, Default, PartialEq, Eq)]
struct Done {
    notice: Option<String>,
    created_project: Option<String>,
}

impl Done {
    fn quiet() -> Result<Done, String> {
        Ok(Done::default())
    }

    fn told(text: impl Into<String>) -> Result<Done, String> {
        Ok(Done { notice: Some(text.into()), ..Done::default() })
    }
}

/// The workbench's own stores, runtime, provider and cancel token.
pub struct WorkbenchServices {
    runtime: Option<tokio::runtime::Runtime>,
    dir: PathBuf,
    tickets: TicketStore,
    ignored: IgnoredIssues,
    /// The code sessions on disk. Only the store of the app changes them; a worker gets a
    /// clone (`create_session`, `close_session`), and this one is loaded again after it.
    sessions: SessionStore,
    reviews: ReviewStore,
    /// The running checks, starts and reads of the Code page.
    code: code::CodeWork,
    pulls: pulls::PullServices,
    projects: ProjectStore,
    workspaces: WorkspaceStore,
    meeting_workspaces: MeetingWorkspaces,
    /// Where the words of a meeting came from, and the names in it.
    extras: MeetingExtrasStore,
    settings: WorkbenchSettings,
    /// The agent in a remote meeting (`agents.rs`).
    pub(crate) agent: AgentWork,
    /// The room this PC is in (`rooms.rs`).
    pub(crate) room: RoomWork,
    /// Meetings that wait for their tickets (`auto.rs`).
    auto: std::collections::VecDeque<auto::AutoTickets>,
    /// The GitHub CLI; `None` switches GitHub off. Set by `Store::start_workbench`.
    gh_program: Option<PathBuf>,
    gh_cancel: Option<Cancel>,
    provider: Option<Arc<dyn AgentProvider>>,
    /// For the included assistant. Set by `Store::start_workbench`.
    account: Option<Arc<crate::account::client::Client>>,
    cancel: Option<CancellationToken>,
    /// Set when the tickets could not be read: adding some could reuse numbers.
    tickets_error: Option<String>,
    /// Problems found at startup, shown once the windows are there.
    problems: Vec<String>,
}

impl Drop for WorkbenchServices {
    fn drop(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.cancel();
        }
        if let Some(cancel) = &self.gh_cancel {
            cancel.cancel();
        }
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

impl WorkbenchServices {
    pub fn new(dir: PathBuf) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).thread_name("workbench").build().expect("workbench runtime");
        let review_profile = dir.clone();
        runtime.spawn_blocking(move || commit_bird_core::capture_temp::ReviewFiles::cleanup_interrupted(&review_profile));
        let mut problems = Vec::new();
        let settings = WorkbenchSettings::load(&dir).unwrap_or_else(|e| {
            problems.push(e);
            WorkbenchSettings::default()
        });
        let mut projects = ProjectStore::new(dir.clone());
        match projects.load() {
            Ok(report) if !report.skipped.is_empty() => problems.push(unreadable_projects(report.skipped.len())),
            Ok(_) => {}
            Err(e) => problems.push(e),
        }
        let mut workspaces = WorkspaceStore::new(dir.clone());
        match workspaces.load() {
            Ok(report) if !report.skipped.is_empty() => problems.push(format!("{} could not be read and stayed where it was.", plural(report.skipped.len(), "workspace", "workspaces"))),
            Ok(_) => {}
            Err(e) => problems.push(e),
        }
        let mut meeting_workspaces = MeetingWorkspaces::new(dir.clone());
        match meeting_workspaces.load() {
            Ok(report) if !report.skipped.is_empty() => problems.push("Some meeting workspaces could not be read and stayed where they were.".into()),
            Ok(_) => {}
            Err(e) => problems.push(e),
        }
        let (agent, problem) = AgentWork::new(dir.clone());
        problems.extend(problem);
        let mut extras = MeetingExtrasStore::new(dir.clone());
        match extras.load() {
            Ok(report) if !report.skipped.is_empty() => problems.push("Some names of meeting speakers could not be read and stayed where they were.".into()),
            Ok(_) => {}
            Err(e) => problems.push(e),
        }
        let mut tickets = TicketStore::new(dir.clone());
        let mut tickets_error = None;
        match tickets.load() {
            Ok(report) if !report.skipped.is_empty() => problems.push(format!("{} could not be read and stayed where they were.", plural(report.skipped.len(), "ticket file", "ticket files"))),
            Ok(_) => {}
            Err(e) => {
                let text = format!("The tickets could not be read. {e}");
                problems.push(text.clone());
                tickets_error = Some(text);
            }
        }
        let mut ignored = IgnoredIssues::new(dir.clone());
        ignored.load();
        let mut sessions = SessionStore::new(dir.clone());
        match sessions.load() {
            Ok(report) if !report.skipped.is_empty() => problems.push(format!("{} could not be read and stayed where they were.", plural(report.skipped.len(), "code session", "code sessions"))),
            Ok(_) => {}
            Err(e) => problems.push(format!("The code sessions could not be read. {e}")),
        }
        let mut reviews = ReviewStore::new(dir.clone());
        match reviews.load() {
            Ok(report) if !report.skipped.is_empty() => problems.push(format!("{} could not be read and stayed where they were.", plural(report.skipped.len(), "review", "reviews"))),
            Ok(_) => {}
            Err(e) => problems.push(format!("The reviews could not be read. {e}")),
        }
        Self { runtime: Some(runtime), agent, room: RoomWork::new(), dir, tickets, ignored, sessions, reviews, code: code::CodeWork::default(), pulls: Default::default(), projects, workspaces, meeting_workspaces, extras, settings, auto: Default::default(), gh_program: None, gh_cancel: None, provider: None, account: None, cancel: None, tickets_error, problems }
    }

    pub(crate) fn runtime(&self) -> &tokio::runtime::Runtime {
        self.runtime.as_ref().expect("workbench runtime")
    }

    /// A run with a data folder of its own, as the tests have it.
    pub(crate) fn isolated(&self) -> bool {
        self.code.isolated
    }

    /// What there is of the agents and the rooms, which have their keys together.
    pub(crate) fn publish_keys(&self, state: &mut WorkbenchState) {
        self.agent.publish(state);
        self.room.publish(&self.agent.keys, state);
    }

    /// Copies the stores into the state the pages render.
    fn publish(&self, state: &mut WorkbenchState) {
        let active = self.active_id();
        let (tickets, projects) = (self.tickets.list(), self.projects.list());
        let hidden = |t: &Ticket| t.remote.as_ref().is_some_and(|r| r.hidden);
        state.shared.hidden = tickets.iter().filter(|t| t.workspace == active && hidden(t)).count();
        state.shared.selected.retain(|id| tickets.iter().any(|t| &t.id == id && !t.is_shared()));
        state.tickets = Arc::new(tickets.iter().filter(|t| t.workspace == active && !hidden(t)).cloned().collect());
        state.projects = Arc::new(projects.iter().filter(|p| p.workspace == active).cloned().collect());
        state.code.sessions = Arc::new(self.sessions.list());
        state.pulls.reviews = Arc::new(self.reviews.list());
        state.all_tickets = Arc::new(tickets);
        state.all_projects = Arc::new(projects);
        state.workspaces = Arc::new(self.workspaces.list());
        state.project_names = Arc::new(links::labels(state));
        state.meeting_extras = Arc::new(self.extras.entries().clone());
        self.publish_keys(state);
        state.archive_links_unavailable = !self.meeting_workspaces.can_group();
        state.meeting_workspaces = Arc::new(self.meeting_workspaces.entries().map(|(m, w)| (m.to_string(), w.to_string())).collect());
        if state.active_workspace != active {
            state.filter = Filter::All;
            state.github.list = None;
            state.github.board.clear();
            // Another workspace has other people and another account: nothing is kept.
            state.people = PeopleState::default();
            state.github.errors.remove(&github::Spot::People);
            state.pulls.leave_workspace();
        }
        state.active_workspace = active;
        people::prune(state);
        code::prune(state);
        state.github.program = self.gh_program.is_some();
        if state.github.list.as_ref().is_some_and(|l| state.project(&l.project).is_none()) {
            state.github.list = None;
        }
        state.focus_hotkey = self.settings.focus_hotkey.clone();
        state.repo_folders = self.settings.repo_folders.clone();
        state.settings = self.settings.clone();
        if matches!(&state.filter, Filter::Project(id) if state.project(id).is_none()) {
            state.filter = Filter::All;
        }
        self.publish_pulls(state);
    }

    /// The workspace Board and Projects show: the saved choice while it still exists.
    fn active_id(&self) -> String {
        match &self.settings.active_workspace {
            Some(id) if self.workspaces.exists(id) => id.clone(),
            _ => PERSONAL_WORKSPACE.into(),
        }
    }

    pub(crate) fn verify_archive_group(&self, owner: &Workspace, ids: &[String]) -> bool {
        ids.len() <= ASK_MEETINGS_MAX && self.meeting_workspaces.verify_group(&self.workspaces, owner, ids)
    }

    fn save_project(&mut self, project: Project) -> Result<Project, String> {
        self.projects.save_in(project, &self.workspaces)
    }

    fn create_project(&mut self, env: &Env, owner: &Workspace, source: &ProjectSource) -> Result<Done, String> {
        if !source.accepts(owner) {
            return Err("Choose the GitHub owner in the repository link.".into());
        }
        let mut project = source.project()?;
        if owner != &Workspace::personal() && !self.workspaces.matches_saved(owner) {
            return Err("This GitHub connection changed. Check the account in Settings and reopen New project.".into());
        }
        project.workspace = owner.id.clone();
        let project = self.save_project(project)?;
        // A refused project must leave the previous board selected. Once the
        // project exists, a failed preference write must not invite a retry.
        let mut notice = "Project created.".to_string();
        if self.active_id() != owner.id
            && self.save_workbench_settings(env, |s| s.active_workspace = Some(owner.id.clone())).is_err()
        {
            notice = "Project created. Could not update the selected board. Open the project from its card.".into();
        }
        Ok(Done { notice: Some(notice), created_project: Some(project.id) })
    }

    fn save_workbench_settings(&mut self, env: &Env, change: impl FnOnce(&mut WorkbenchSettings)) -> Result<(), String> {
        let mut settings = self.settings.clone();
        change(&mut settings);
        self.settings = settings.save(&self.dir, env).map_err(|e| {
            if e == SHORTCUT_TAKEN { "The Meeting focus shortcut is already used by another action. Change it in Settings first.".into() } else { e }
        })?;
        Ok(())
    }

    /// Keeps what GitHub said about the account's access to a project's repositories, with
    /// the time. It is shown, never used to allow anything.
    fn keep_access(&mut self, state: &mut WorkbenchState, project: &str, found: &BTreeMap<String, RepoRow>) -> Result<(), String> {
        let mut project = self.projects.get(project)?;
        let now = now_ms();
        for repository in &mut project.repositories {
            if let Some(row) = repository.github.as_ref().and_then(|g| found.get(&g.to_lowercase())) {
                repository.access = Some(row.access(now));
            }
        }
        self.save_project(project)?;
        self.publish(state);
        Ok(())
    }

    fn new_ticket(&mut self, state: &mut WorkbenchState, project: &str, title: &str, description: &str) -> Result<Ticket, String> {
        if let Some(e) = &self.tickets_error { return Err(e.clone()); }
        let project = self.projects.get(project)?;
        if project.workspace != self.active_id() {
            return Err("Switch back to the project's workspace to create this ticket.".into());
        }
        // With several repositories the ticket editor lets the person choose the ones to change.
        let repository = match project.repositories.as_slice() { [one] => Some(one.id.as_str()), _ => None };
        let ticket = self.tickets.add_manual(&project.workspace, &project.id, title, description, repository)?;
        self.publish(state);
        state.filter = Filter::Project(project.id);
        Ok(ticket)
    }

    /// Every change to tickets, projects and folders.
    fn perform(&mut self, state: &mut WorkbenchState, env: &Env, action: &WorkbenchAction) -> Result<Done, String> {
        if matches!(action, WorkbenchAction::RemoveWorkspace(id) if state.listening_workspace.as_ref() == Some(id)) {
            return Err("Finish the meeting in this workspace before removing it.".into());
        }
        if state.code.folders.iter().any(|f| {
            let changes_folder = match action {
                WorkbenchAction::RemoveWorkspace(id) => f.workspace == *id,
                WorkbenchAction::RemoveProject(id) => f.project == *id,
                WorkbenchAction::SetRepositoryFolder { repository, .. } | WorkbenchAction::RemoveRepository { repository, .. } => f.repository == *repository,
                _ => false,
            };
            changes_folder && (f.isolated.is_some() || state.code.project_job.as_ref().is_some_and(|(id,_)| id==&f.id)
                || state.code.tabs.iter().any(|t| t.session == f.id))
        }) {
            return Err("Close this project's terminal tabs and isolated sessions before changing its folder or removing it.".into());
        }
        let done = self.apply(env, action);
        self.publish(state);
        done
    }

    fn apply(&mut self, env: &Env, action: &WorkbenchAction) -> Result<Done, String> {
        match action {
            WorkbenchAction::EditTicket { id, edit } => {
                let before = self.tickets.get(id)?;
                let after = self.tickets.edit(id, edit.clone())?;
                Done::told(if before.approved() && !after.approved() { "Ticket saved. It needs approval again." } else { "Ticket saved." })
            }
            WorkbenchAction::ApproveTicket(id) => {
                self.tickets.approve(id)?;
                Done::told("Ticket approved.")
            }
            WorkbenchAction::MoveTicket { id, status } => {
                self.tickets.move_to(id, *status)?;
                Done::quiet()
            }
            WorkbenchAction::DeleteTicket(id) => {
                self.tickets.delete(id)?;
                Done::told("Ticket deleted.")
            }
            WorkbenchAction::CreateProject(name) => {
                let owner = self.workspaces.get(&self.active_id())?;
                self.create_project(env, &owner, &ProjectSource::Empty(name.clone()))
            }
            WorkbenchAction::CreateFrom { owner, source } => self.create_project(env, owner, source),
            WorkbenchAction::RenameProject { id, name } => {
                let mut project = self.projects.get(id)?;
                project.name = name.clone();
                self.save_project(project)?;
                Done::told("Project renamed.")
            }
            WorkbenchAction::RemoveProject(id) => {
                self.projects.remove(id)?;
                Done::told("Project removed. Its tickets stay on the board.")
            }
            WorkbenchAction::SetBoardRepository { project, repository } => {
                let mut project = self.projects.get(project)?;
                project.board_repository = repository.clone();
                self.save_project(project)?;
                Done::told("Board repository saved.")
            }
            WorkbenchAction::SetRepositoryFolder { project, repository, folder } => {
                let project = clone_folder(&self.projects.get(project)?, repository, folder)?;
                let local_folder = project.repositories.iter().any(|r| &r.id == repository && r.github.is_none());
                self.save_project(project)?;
                Done::told(if local_folder { "Project folder updated." } else { "Folder set. The repository is ready." })
            }
            WorkbenchAction::AddFound { project, found } => {
                let mut project = self.projects.get(project)?;
                let added = found.iter().filter(|f| add_found(&mut project, f)).count();
                if added == 0 {
                    return Err("Those repositories are already in this project.".into());
                }
                self.save_project(project)?;
                Done::told(format!("{} added.", plural(added, "repository", "repositories")))
            }
            WorkbenchAction::AddAddress { project, address } => {
                let mut project = self.projects.get(project)?;
                let address = parse_address(address);
                if project.repositories.iter().any(|r| r.github.as_deref().is_some_and(|g| g.eq_ignore_ascii_case(&address))) {
                    return Err("That repository is already in this project.".into());
                }
                let mut repository = Repository::new(address.rsplit('/').next().unwrap_or(&address));
                repository.github = Some(address);
                project.repositories.push(repository);
                self.save_project(project)?;
                Done::told("1 repository added.")
            }
            WorkbenchAction::RemoveRepository { project, repository } => {
                let mut project = self.projects.get(project)?;
                project.repositories.retain(|r| &r.id != repository);
                self.save_project(project)?;
                Done::told("Repository removed from the project.")
            }
            WorkbenchAction::AddFolders(folders) => {
                self.save_workbench_settings(env, |s| s.repo_folders.extend(folders.iter().cloned()))?;
                Done::quiet()
            }
            WorkbenchAction::SelectWorkspace(id) => {
                let workspace = self.workspaces.get(id)?;
                self.save_workbench_settings(env, |s| s.active_workspace = Some(workspace.id.clone()))?;
                Done::quiet()
            }
            WorkbenchAction::AddWorkspace { kind, account, login } => {
                let workspace = self.workspaces.add(Workspace::new(*kind, login, account, login))?;
                self.save_workbench_settings(env, |s| s.active_workspace = Some(workspace.id.clone()))?;
                Done::told(format!("Connected {} as @{account}. Board and Projects now show this owner.", github::workspace_label(&workspace)))
            }
            WorkbenchAction::RemoveWorkspace(id) => {
                let workspace = self.workspaces.get(id)?;
                // In the store's words: refused while a project or a ticket uses it.
                self.workspaces.remove(id, &self.projects.list(), &self.tickets.list())?;
                let meetings: Vec<String> = self.meeting_workspaces.entries().filter(|(_, w)| *w == id).map(|(m, _)| m.to_string()).collect();
                for meeting in meetings {
                    self.meeting_workspaces.set(&meeting, PERSONAL_WORKSPACE, &self.workspaces)?;
                }
                if self.settings.active_workspace.as_deref() == Some(id.as_str()) {
                    self.save_workbench_settings(env, |s| s.active_workspace = None)?;
                }
                Done::told(format!("Workspace removed: {}.", github::workspace_label(&workspace)))
            }
            WorkbenchAction::AddGithub { project, rows, found } => {
                let mut project = self.projects.get(project)?;
                let now = now_ms();
                let same = |a: &Option<String>, b: &str| a.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(b));
                let mut added = 0;
                for row in rows {
                    if project.repositories.iter().any(|r| same(&r.github, &row.full_name)) {
                        continue;
                    }
                    let mut repository = Repository::new(row.full_name.rsplit('/').next().unwrap_or(&row.full_name));
                    repository.github = Some(row.full_name.clone());
                    repository.access = Some(row.access(now));
                    // A clone found on this PC is tied at once.
                    if let Some(clone) = found.iter().find(|f| same(&f.github, &row.full_name) && f.path.is_dir()) {
                        repository.path = Some(clone.path.clone());
                        repository.default_branch = clone.branch.clone();
                    }
                    project.repositories.push(repository);
                    added += 1;
                }
                if added == 0 {
                    return Err("Those repositories are already in this project.".into());
                }
                self.save_project(project)?;
                Done::told(format!("{} added.", plural(added, "repository", "repositories")))
            }
            WorkbenchAction::SetMeetingWorkspace { meeting, workspace, confirmed } => {
                let existing = self.tickets.list().iter().filter(|t| t.meeting_id.as_deref() == Some(meeting.as_str())).count();
                if self.meeting_workspaces.workspace_of(meeting) == workspace {
                    return Done::quiet();
                }
                if existing > 0 && !confirmed {
                    return Err(format!("This meeting already has {}. Confirm to change its workspace. The tickets stay where they are.", plural(existing, "ticket", "tickets")));
                }
                let target = self.workspaces.get(workspace)?;
                self.meeting_workspaces.set(meeting, workspace, &self.workspaces)?;
                Done::told(format!("New tickets for this meeting go to {}. The meeting stays on this device.", github::workspace_label(&target)))
            }
            // The rest is not a change to stored data.
            _ => Done::quiet(),
        }
    }

    /// The workbench's own provider, built from the same configuration as the assistant's.
    fn provider(&mut self, env: &Env) -> Result<Arc<dyn AgentProvider>, String> {
        if let Some(p) = &self.provider {
            return Ok(p.clone());
        }
        let provider = crate::services::build_provider(env, self.account.as_ref())?;
        self.provider = Some(provider.clone());
        Ok(provider)
    }

    fn ticket_destination(&self, state: &WorkbenchState, meeting: &str, project: Option<&str>, again: bool) -> Result<Option<Project>, String> {
        if state.working.is_some() {
            return Err("Tickets are already being created. Wait for them or stop.".into());
        }
        if let Some(e) = &self.tickets_error {
            return Err(e.clone());
        }
        let existing = state.meeting_count(meeting);
        if existing > 0 && !again {
            return Err(format!("This meeting already has {}. Confirm to create more.", plural(existing, "ticket", "tickets")));
        }
        let project = project.map(|id| self.projects.get(id)).transpose()?;
        if project.as_ref().is_some_and(|p| p.workspace != self.meeting_workspaces.workspace_of(meeting)) {
            return Err("That project belongs to another account. Confirm the new ticket destination first.".into());
        }
        if !self.meeting_owner_current(meeting) {
            return Err("The meeting account changed. Reopen the app and review the ticket destination.".into());
        }
        if project.as_ref().is_some_and(|p| !self.projects.matches_saved(p)) {
            return Err("The saved project changed. Reopen the app and review the ticket destination.".into());
        }
        Ok(project)
    }

    pub(crate) fn saved_project_current(&self, owner: &Workspace, project: &Project) -> bool {
        project.workspace == owner.id && self.projects.matches_saved(project)
            && if owner.id == PERSONAL_WORKSPACE { owner == &Workspace::personal() } else { self.workspaces.matches_saved(owner) }
    }

    pub(crate) fn can_link_meeting(&self, meeting: &str, owner: &str, project: Option<&str>) -> bool {
        self.meeting_workspaces.verify_owner(&self.workspaces, meeting, owner)
            && project.is_none_or(|id| self.projects.get(id).is_ok_and(|p| p.workspace == owner && self.projects.matches_saved(&p)))
    }

    fn meeting_owner_current(&self, meeting: &str) -> bool {
        let links = &self.meeting_workspaces;
        links.verify_owner(&self.workspaces, meeting, links.workspace_of(meeting))
    }

    /// Prepares a ticket creation and marks it as running. `None`: nothing starts, during
    /// Meeting focus.
    fn begin_tickets(&mut self, state: &mut WorkbenchState, focus: bool, env: &Env, meeting: &Meeting, project: Option<&str>, again: bool) -> Result<Option<TicketJob>, String> {
        if focus {
            return Ok(None);
        }
        let project = self.ticket_destination(state, &meeting.id, project, again)?;
        let owner = self.workspaces.get(self.meeting_workspaces.workspace_of(&meeting.id))?;
        if !commit_bird_core::config::missing_agent_keys(env)?.is_empty() {
            return Err("Add your AI provider key in Settings.".into());
        }
        let provider = self.provider(env)?;
        let repositories = project.iter().flat_map(|p| p.repositories.iter()).map(|r| RepositoryHint { id: r.id.clone(), name: r.name.clone(), github: r.github.clone() }).collect();
        let cancel = CancellationToken::new();
        self.cancel = Some(cancel.clone());
        state.last_project = Some(project.as_ref().map(|p| p.id.clone()));
        state.working = Some(Working { meeting_id: meeting.id.clone(), meeting_title: meeting.title.clone(), owner, auto: false });
        Ok(Some(TicketJob {
            meeting: MeetingRef { id: meeting.id.clone(), title: meeting.title.clone() },
            project: project.map(|p| p.id),
            input: TicketInput {
                title: meeting.title.clone(),
                transcript: meeting.transcript.clone(),
                notes: meeting.notes.clone(),
                repositories,
                speakers: state.speakers(&meeting.id).iter().map(|s| s.name.clone()).collect(),
                language: commit_bird_core::settings::output_language(env).to_string(),
            },
            provider,
            cancel,
        }))
    }

    /// Stores the drafts of a finished ticket creation and says what happened.
    fn finish_tickets(&mut self, state: &mut WorkbenchState, meeting: &MeetingRef, project: Option<&str>, stopped: bool, result: Result<Vec<DraftTicket>, String>) -> Message {
        let pending = state.working.take();
        let auto = pending.as_ref().is_some_and(|working| working.auto);
        self.cancel = None;
        let failed = |e: String| if auto { format!("Could not create tickets from {}. {e}", quoted(&meeting.title)) } else { format!("Could not create tickets. {e}") };
        let message = match result {
            _ if stopped => Message::info("Ticket creation stopped."),
            Err(e) => Message::error(failed(e)),
            Ok(mut drafts) => {
                let changed = pending.as_ref().is_some_and(|job| {
                    job.meeting_id != meeting.id || self.meeting_workspaces.workspace_of(&meeting.id) != job.owner.id
                        || self.workspaces.get(&job.owner.id).as_ref() != Ok(&job.owner)
                });
                if changed || !self.meeting_owner_current(&meeting.id) {
                    return Message::error(failed("The meeting account changed. Review the ticket destination and retry.".into()));
                }
                // The project or its repositories may have changed in the meantime.
                let project = match project.map(|id| self.projects.get(id)).transpose() {
                    Ok(Some(p)) if p.workspace != self.meeting_workspaces.workspace_of(&meeting.id) || !self.projects.matches_saved(&p) => {
                        return Message::error(failed("The ticket destination changed. Choose a project and retry.".into()));
                    }
                    Err(_) => return Message::error(failed("The project is no longer available. Choose another project and retry.".into())),
                    Ok(project) => project,
                };
                if auto && state.meeting_count(&meeting.id) > 0 {
                    return Message::info("This meeting already has tickets. No duplicates were created.");
                }
                for draft in &mut drafts {
                    draft.repository_ids.retain(|id| project.as_ref().is_some_and(|p| p.repositories.iter().any(|r| &r.id == id)));
                }
                let workspace = project.as_ref().map(|p| p.workspace.clone()).unwrap_or_else(|| self.meeting_workspaces.workspace_of(&meeting.id).to_string());
                match self.tickets.add_drafts_in(meeting, project.as_ref().map(|p| p.id.as_str()), &workspace, &drafts) {
                    Ok(tickets) if tickets.is_empty() && auto => Message::info(format!("No tickets came out of {}.", quoted(&meeting.title))),
                    Ok(tickets) if tickets.is_empty() => Message::info(format!("No work to turn into tickets was found in {}.", quoted(&meeting.title))),
                    Ok(tickets) => Message {
                        link: Some(Page::Board),
                        ..Message::info(match (auto, tickets.len()) {
                            (true, 1) => format!("1 draft ticket from {} is on the Board.", quoted(&meeting.title)),
                            (true, n) => format!("{n} draft tickets from {} are on the Board.", quoted(&meeting.title)),
                            (false, n) => format!("{} created from {}.", plural(n, "ticket", "tickets"), quoted(&meeting.title)),
                        })
                    },
                    Err(e) => Message::error(failed(e)),
                }
            }
        };
        self.publish(state);
        message
    }

    fn cancel_tickets(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.cancel();
        }
    }
}

/// The settings of the form with what it does not know. The workspace is chosen elsewhere and
/// stays. A form without the settings of the code sessions gives none, which keeps the stored
/// ones; an empty value clears one.
fn with_stored(mut form: WorkbenchSettings, stored: &WorkbenchSettings) -> WorkbenchSettings {
    form.active_workspace = stored.active_workspace.clone();
    form.keep_live_layouts(stored);
    form.auto_tickets = stored.auto_tickets.clone();
    form.meeting_project = stored.meeting_project.clone();
    form.agent = form.agent.or_else(|| stored.agent.clone());
    form.rooms = form.rooms.or_else(|| stored.rooms.clone());
    form.appearance = form.appearance.or(stored.appearance);
    form.meeting_exclusions = form.meeting_exclusions.or(stored.meeting_exclusions);
    form.meeting_detection = form.meeting_detection.or(stored.meeting_detection);
    form.sessions_folder = form.sessions_folder.or_else(|| stored.sessions_folder.clone());
    form.shell = form.shell.or_else(|| stored.shell.clone());
    form.code_cli = form.code_cli.or_else(|| stored.code_cli.clone());
    form.pair_programming = form.pair_programming.or(stored.pair_programming);
    form.review_cli = form.review_cli.or_else(|| stored.review_cli.clone());
    form
}

/// The startup notice for projects that were kept as they were.
fn unreadable_projects(count: usize) -> String {
    match count {
        1 => "One project could not be read and was left as it is.".into(),
        n => format!("{n} projects could not be read and were left as they are."),
    }
}

/// One source per new project. The local board follows the project name. A
/// remote board also needs the full repository key for unambiguous API calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectSource {
    Empty(String),
    Local(PathBuf),
    Github(String),
}

impl ProjectSource {
    pub fn local(text: &str) -> Option<Self> {
        let path = PathBuf::from(text.trim().trim_matches('"'));
        (path.is_absolute() && path.file_name().is_some()).then_some(Self::Local(path))
    }

    pub fn github(text: &str) -> Option<Self> {
        let text = text.trim();
        let address = github_address(text)
            .or_else(|| github_address(&format!("https://{text}")))
            .or_else(|| {
                // Accept the old short form as a convenience, but never
                // reinterpret another host or an incomplete URL as GitHub.
                let (owner, repo) = text.split_once('/')?;
                if owner.contains(['.', ':', '@']) || repo.contains('/') { return None; }
                github_address(&format!("https://github.com/{text}"))
            })?;
        Some(Self::Github(address))
    }

    /// Personal projects can store any GitHub URL. A connected board
    /// must belong to the selected organization or repository owner.
    pub fn accepts(&self, owner: &Workspace) -> bool {
        let Self::Github(full) = self else { return true };
        owner == &Workspace::personal() || full.split_once('/').is_some_and(|(login, _)| {
            owner.login.as_deref().is_some_and(|expected| expected.eq_ignore_ascii_case(login))
        })
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Empty(name) => name,
            Self::Local(path) => path.file_name().and_then(|s| s.to_str()).unwrap_or(""),
            Self::Github(full) => full.rsplit('/').next().unwrap_or_default(),
        }
    }

    fn project(&self) -> Result<Project, String> {
        let mut project = Project::new(self.name());
        let mut repo = Repository::new(&project.name);
        match self {
            Self::Empty(_) => return Ok(project),
            Self::Local(folder) => {
                if !folder.is_absolute() || !folder.is_dir() {
                    return Err("Choose an existing project folder on this PC.".into());
                }
                repo.path = Some(folder.clone());
            }
            Self::Github(full) => {
                repo.github = Some(full.clone());
                project.board_repository = Some(full.clone());
            }
        }
        project.repositories.push(repo);
        Ok(project)
    }
}

/// Ties `folder` to the repository when it is a clone of it, by the GitHub address of its
/// origin. Reads only the files of the folder.
fn clone_folder(project: &Project, repository: &str, folder: &std::path::Path) -> Result<Project, String> {
    let mut project = project.clone();
    let Some(target) = project.repositories.iter_mut().find(|r| r.id == repository) else {
        return Err("That repository is no longer in this project.".into());
    };
    let Some(github) = target.github.clone() else {
        if folder.file_name().is_none() || folder.file_name() != target.path.as_deref().and_then(std::path::Path::file_name) {
            return Err("This repository has no GitHub address. Choose the original folder name.".into());
        }
        if !folder.is_absolute() || !folder.is_dir() {
            return Err("Choose an existing project folder on this PC.".into());
        }
        target.path = Some(folder.to_path_buf());
        return Ok(project);
    };
    let Some(found) = discover(&[folder.to_path_buf()], 0).into_iter().next() else {
        return Err("That folder is not a git repository.".into());
    };
    if !found.github.as_deref().is_some_and(|origin| origin.eq_ignore_ascii_case(&github)) {
        return Err(format!("That folder is not a clone of {github}."));
    }
    target.path = Some(found.path);
    Ok(project)
}

/// Adds a repository found on this PC. One that is only known by its GitHub address gets
/// the folder instead. False when the project already has it.
fn add_found(project: &mut Project, found: &FoundRepository) -> bool {
    if project.repositories.iter().any(|r| r.path.as_ref() == Some(&found.path)) {
        return false;
    }
    let same = |r: &&mut Repository| matches!((&r.github, &found.github), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b)) && r.readiness() == Readiness::NotOnThisPc;
    if let Some(known) = project.repositories.iter_mut().find(same) {
        known.path = Some(found.path.clone());
        return true;
    }
    let mut repository = Repository::new(&found.name);
    repository.github = found.github.clone();
    repository.path = Some(found.path.clone());
    project.repositories.push(repository);
    true
}

/// The board repository a person typed: `owner/name` for an address, empty for none. What
/// is not recognised stays as typed, and saving the project refuses it.
pub fn board_address(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| parse_address(text))
}

/// `owner/name` from an address a person typed. What is not recognised stays as typed, and
/// saving the project refuses it.
fn parse_address(text: &str) -> String {
    match ProjectSource::github(text) {
        Some(ProjectSource::Github(full)) => full,
        _ => text.trim().to_string(),
    }
}

/// Check the Git layout off the UI thread.
fn readiness(projects: &[Project]) -> BTreeMap<String, Readiness> {
    projects.iter().flat_map(|p| p.repositories.iter()).map(|r| (r.id.clone(), r.readiness())).collect()
}

// ---------- store ----------

impl Store {
    /// Loads the workbench data. Before the shortcuts are registered.
    pub fn start_workbench(&mut self) {
        let Some(s) = self.services.as_ref() else { return };
        let mut workbench = WorkbenchServices::new(s.data_dir.clone());
        workbench.gh_program = github::locate_here();
        workbench.account = s.account.client.clone();
        workbench.code.isolated = std::env::var_os("COMMIT_BIRD_DATA_DIR").is_some();
        workbench.code.find = code::terminals::find_programs;
        workbench.publish(&mut self.state.workbench);
        links::migrate(&mut workbench, &mut self.state.workbench);
        if let Some(problem) = self.meeting_projects.problem() {
            workbench.problems.push(problem.into());
        } else {
            let count = self.meeting_projects.unresolved(&s.history, |meeting, project| {
                self.state.workbench.linked_meeting_project(meeting, project).is_some()
            });
            if count > 0 {
                workbench.problems.push(format!(
                    "Could not verify {count} meeting-to-project {}. The originals were kept. Check the links in Saved meetings.",
                    if count == 1 { "link" } else { "links" }
                ));
            }
        }
        self.workbench = Some(workbench);
        self.load_workbench_keys();
    }

    /// Says what went wrong at startup, once.
    pub fn workbench_started(&mut self, cx: &mut Context<Self>) {
        self.check_repositories(cx);
        // A restored Code page bypasses OpenPage. Discover tools just as on
        // normal navigation. Reconnect live services without starting programs.
        self.reconnect_terminals(cx);
        if self.state.page == Page::Code {
            self.code_opened(cx);
        }
        let problems = self.workbench.as_mut().map(|w| std::mem::take(&mut w.problems)).unwrap_or_default();
        if !problems.is_empty() {
            self.workbench_message(Message::error(problems.join(" ")), cx);
        }
    }

    pub fn workbench_action(&mut self, action: WorkbenchAction, cx: &mut Context<Self>) {
        if self.state.account.changing_profile { return; }
        match action {
            WorkbenchAction::ToggleFocus => {
                if let Err(reason) = toggle_focus(&mut self.state) {
                    self.notify_user(reason, false, cx);
                }
                self.sync_focus(cx);
            }
            WorkbenchAction::LeaveFocus => {
                if self.state.workbench.focus {
                    let _ = toggle_focus(&mut self.state);
                }
                self.sync_focus(cx);
            }
            WorkbenchAction::NewTicket { project, title, description } => {
                if self.state.focus_active() || self.state.stealth { return; }
                let Some(w) = self.workbench.as_mut() else { return };
                match w.new_ticket(&mut self.state.workbench, &project, &title, &description) {
                    Ok(ticket) => {
                        self.state.page = Page::Board;
                        cx.emit(StoreEvent::WorkbenchChanged);
                        cx.emit(StoreEvent::OpenPage(Page::Board));
                        cx.emit(StoreEvent::TicketCreated(ticket.id));
                        self.workbench_message(Message::info(format!("Ticket #{} added to To do.", ticket.number)), cx);
                    }
                    Err(e) => self.workbench_message(Message::error(e), cx),
                }
            }
            WorkbenchAction::SetFilter(filter) => {
                self.state.workbench.filter = filter;
                cx.emit(StoreEvent::WorkbenchChanged);
            }
            _ if self.services.is_none() || self.workbench.is_none() => self.notify_user("This action is not available in preview mode.", true, cx),
            WorkbenchAction::CreateTickets { meeting, project, again } => self.create_tickets(&meeting, project.as_deref(), again, cx),
            WorkbenchAction::DraftActions { meeting, project, again, drafts } => {
                if self.state.focus_active() || drafts.is_empty() {
                    return;
                }
                let (Some(w), Some(s)) = (self.workbench.as_mut(), self.services.as_ref()) else { return };
                let state = &mut self.state.workbench;
                let checked = w.ticket_destination(state, &meeting, project.as_deref(), again).and_then(|_| s.history.get(&meeting));
                let message = match checked {
                    Ok(m) => {
                        state.last_project = Some(project.clone());
                        w.approve_actions(state,&s.history,&MeetingRef{id:m.id,title:m.title},project.as_deref(),drafts)
                    }
                    Err(e) => Message::error(e),
                };
                if self.state.workbench.meeting_count(&meeting) > 0 {
                    self.drafts_finished(&meeting, false, cx);
                }
                self.workbench_message(message, cx);
                cx.emit(StoreEvent::WorkbenchChanged);
            }
            WorkbenchAction::SetAutoTickets(project) => {
                let (Some(w), Some(s)) = (self.workbench.as_mut(), self.services.as_ref()) else { return };
                let state = &mut self.state.workbench;
                let Some(owner) = state.destination_owner(project.as_deref()) else {
                    return self.notify_user("This meeting cannot use that project. Choose another destination.", true, cx);
                };
                if let Err(e) = w.choose_destination(state, &s.env, &owner, project.as_deref()) {
                    self.notify_user(e, true, cx);
                } else {
                    self.checkpoint_transcript();
                    cx.emit(StoreEvent::WorkbenchChanged);
                }
            }
            action if action.is_sharing(&self.state.workbench) => self.shared_action(action, cx),
            action if action.is_people() => self.people_action(action, cx),
            WorkbenchAction::Code(action) => self.code_action(action, cx),
            WorkbenchAction::Pull(action) => self.pull_action(action, cx),
            WorkbenchAction::Agent(action) => self.agent_action(action, cx),
            WorkbenchAction::Room(action) => self.room_action(action, cx),
            WorkbenchAction::SaveKey { key, value } => self.save_workbench_key(key, &value, cx),
            WorkbenchAction::GhConnect => self.gh_connect(cx),
            WorkbenchAction::OpenAddWorkspace { account } => self.gh_open_add(account, cx),
            WorkbenchAction::CloseAddWorkspace => {
                self.state.workbench.github.add = None;
                self.state.workbench.github.errors.remove(&github::Spot::AddWorkspace);
                cx.emit(StoreEvent::WorkbenchChanged);
            }
            WorkbenchAction::OpenRepositoryList { project } => self.gh_open_list(project, cx),
            WorkbenchAction::CloseRepositoryList => {
                self.state.workbench.github.list = None;
                self.state.workbench.github.errors.remove(&github::Spot::Repositories);
                cx.emit(StoreEvent::WorkbenchChanged);
            }
            WorkbenchAction::RefreshAccess { project } => self.gh_refresh(project, cx),
            // Nothing was searched in this run: the saved folders are searched first (files
            // only, on a background thread), so a clone there is tied at once.
            WorkbenchAction::AddGithub { project, rows, found } if found.is_empty() && !self.state.workbench.repo_folders.is_empty() => {
                let Some(access) = self.device_action() else { return };
                let Some(w) = self.workbench.as_ref() else { return };
                let folders = self.state.workbench.repo_folders.clone();
                let search = w.runtime().spawn_blocking(move || discover(&folders, DISCOVER_DEPTH));
                cx.spawn(async move |this, cx| {
                    let found = search.await.unwrap_or_default();
                    let _ = this.update(cx, |store, cx| {
                        if !access.is_cancelled() {
                            store.run_change(WorkbenchAction::AddGithub { project, rows, found }, cx);
                        }
                    });
                })
                .detach();
            }
            WorkbenchAction::CancelTickets => {
                if let Some(w) = self.workbench.as_mut() {
                    w.cancel_tickets();
                }
                if let Some(job) = self.state.workbench.working.clone().filter(|a| a.auto) {
                    self.drafts_finished(&job.meeting_id, false, cx);
                }
            }
            WorkbenchAction::FindRepositories if self.state.workbench.repo_folders.is_empty() => self.choose_folder(cx),
            WorkbenchAction::FindRepositories => self.find_repositories(cx),
            WorkbenchAction::ChooseFolder => self.choose_folder(cx),
            WorkbenchAction::ChooseRepositoryFolder { project, repository } => self.choose_repository_folder(project, repository, cx),
            change => self.run_change(change, cx),
        }
    }

    /// A change of stored data: its notice, or why nothing changed.
    fn run_change(&mut self, change: WorkbenchAction, cx: &mut Context<Self>) {
let (Some(w), Some(s)) = (self.workbench.as_mut(), self.services.as_ref()) else { return };
        match w.perform(&mut self.state.workbench, &s.env, &change) {
            Ok(done) => {
                let g = &mut self.state.workbench.github;
                match &change {
                    WorkbenchAction::AddWorkspace { .. } => g.add = None,
                    WorkbenchAction::AddGithub { .. } => g.list = None,
                    // What a refresh said was about the old repository.
                    WorkbenchAction::SetBoardRepository { project, .. } => drop(g.board.remove(project)),
                    _ => {}
                }
                if let Some(id) = done.created_project {
                    cx.emit(StoreEvent::ProjectCreated(id));
                }
                if let Some(text) = done.notice {
                    self.workbench_message(Message::info(text), cx);
                }
                self.check_repositories(cx);
                self.recheck_old_plan(cx);
                cx.emit(StoreEvent::WorkbenchChanged);
            }
            // Nothing changed: the forms keep what was typed.
            Err(e) => self.workbench_message(Message::error(e), cx),
        }
    }

    /// Shows a workbench message in the workspace, or holds it during Meeting focus.
    pub(crate) fn workbench_message(&mut self, message: Message, cx: &mut Context<Self>) {
        if let Some(message) = hold(&mut self.state, message) {
            self.show_message(message, cx);
        }
    }

    fn show_message(&mut self, message: Message, cx: &mut Context<Self>) {
        self.notify_user(message.text, message.error, cx);
        if let Some(notice) = self.state.notice.as_mut() {
            notice.link = message.link;
        }
    }

    /// Reacts to Meeting focus starting or ending. Called after every change of the store,
    /// before the windows are drawn.
    pub fn sync_focus(&mut self, cx: &mut Context<Self>) {
        if self.state.work_locked() { return; }
        self.code_focus(cx);
        self.sync_pulls(cx);
        self.next_auto_tickets(cx);
        let Some(change) = sync_focus(&mut self.state) else { return };
        if change.started {
            self.cancel_github();
        }
        if let Some(message) = change.summary {
            self.show_message(message, cx);
        }
        if change.closed_page {
            cx.emit(StoreEvent::WorkPageClosed);
        }
        cx.notify();
    }

    fn create_tickets(&mut self, meeting: &str, project: Option<&str>, again: bool, cx: &mut Context<Self>) {
        let focus = self.state.focus_active();
        let (Some(w), Some(s)) = (self.workbench.as_mut(), self.services.as_ref()) else { return };
        let job = s.history.get(meeting).and_then(|m| w.begin_tickets(&mut self.state.workbench, focus, &s.env, &m, project, again));
        match job {
            Ok(Some(job)) => self.run_tickets(job, cx),
            Ok(None) => {}
            Err(e) => self.workbench_message(Message::error(e), cx),
        }
    }

    fn run_tickets(&mut self, job: TicketJob, cx: &mut Context<Self>) {
        let Some(access) = self.device_action() else { return };
        let Some(w) = self.workbench.as_mut() else { return };
        let TicketJob { meeting, project, input, provider, cancel } = job;
        let token = cancel.clone();
        let running = w.runtime().spawn(async move { commit_bird_ai::tickets::meeting_tickets(provider.as_ref(), &input, token).await });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = running.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |store, cx| {
                // An explicit retry may already own the current job.
                if access.is_cancelled() { return; }
                let Some(w) = store.workbench.as_mut() else { return };
                let state = &store.state.workbench;
                let auto = state.working.as_ref().is_some_and(|a| a.auto);
                // Revalidate after the provider returns. A move, deletion or manual
                // draft must not send late results to an unrelated board.
                let gone = store.services.as_ref().is_none_or(|s| s.history.get(&meeting.id).is_err());
                let stale = gone || auto && (state.meeting_count(&meeting.id) > 0
                    || !store.recovery.contains_key(&meeting.id)
                    || !state.all_projects.iter().any(|p| Some(&p.id) == project.as_ref() && p.workspace == state.meeting_workspace(&meeting.id)));
                let message = w.finish_tickets(&mut store.state.workbench, &meeting, project.as_deref(), cancel.is_cancelled() || stale, result);
                if auto || store.state.workbench.meeting_count(&meeting.id) > 0 {
                    store.drafts_finished(&meeting.id, message.error, cx);
                }
                store.workbench_message(message, cx);
                cx.emit(StoreEvent::WorkbenchChanged);
                cx.notify();
            });
        })
        .detach();
    }

    // ---------- GitHub (only after the person asked) ----------

    /// Stops the running call of the GitHub CLI, if any.
    pub(crate) fn cancel_github(&mut self) {
        if let Some(cancel) = self.workbench.as_ref().and_then(|w| w.gh_cancel.as_ref()) {
            cancel.cancel();
        }
    }

    /// Runs `job` with the CLI on the workbench runtime and hands its answer to `done`.
    /// Nothing starts during Meeting focus (the message is held), without a CLI, or while
    /// another call runs. False when nothing started.
    fn gh_start<T: Send + 'static>(
        &mut self,
        work: Work,
        spot: github::Spot,
        job: impl FnOnce(&std::path::Path, &Cancel) -> Result<T, github::GhError> + Send + 'static,
        done: impl FnOnce(&mut Store, T, &mut Context<Store>) + 'static,
        cx: &mut Context<Self>,
    ) -> bool {
        self.gh_start_with(true, work, spot, job, done, cx)
    }

    /// [`gh_start`](Self::gh_start); a call that is not `cancellable` (a write) is not stopped
    /// by Meeting focus: it finishes and is recorded, and its message is held.
    fn gh_start_with<T: Send + 'static>(
        &mut self,
        cancellable: bool,
        work: Work,
        spot: github::Spot,
        job: impl FnOnce(&std::path::Path, &Cancel) -> Result<T, github::GhError> + Send + 'static,
        done: impl FnOnce(&mut Store, T, &mut Context<Store>) + 'static,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.state.work_locked() { return false; }
        if self.state.focus_active() {
            self.workbench_message(Message::info("Meeting focus is on. GitHub waits until it ends."), cx);
            return false;
        }
        let Some(w) = self.workbench.as_mut() else { return false };
        let Some(program) = w.gh_program.clone() else {
            // The panel opens anyway, so the reason is shown where the person looked.
            if spot == github::Spot::AddWorkspace {
                self.state.workbench.github.add.get_or_insert_with(Default::default);
            }
            self.gh_failed(spot, github::GhError::NotInstalled, cx);
            return false;
        };
        if self.state.workbench.github.work.is_some() {
            self.workbench_message(Message::error("Wait for the GitHub request that is running."), cx);
            return false;
        }
        let cancel = Cancel::new();
        w.gh_cancel = cancellable.then(|| cancel.clone());
        let running = w.runtime().spawn_blocking(move || job(&program, &cancel));
        let g = &mut self.state.workbench.github;
        g.work = Some(work);
        g.errors.remove(&spot);
        if matches!(spot, github::Spot::Board | github::Spot::BoardAuto) {
            g.errors.remove(&github::Spot::Board);
        }
        cx.emit(StoreEvent::WorkbenchChanged);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = running.await.map_err(|_| github::GhError::Unreadable).and_then(|r| r);
            let _ = this.update(cx, |store, cx| {
                if let Some(w) = store.workbench.as_mut() {
                    w.gh_cancel = None;
                }
                store.state.workbench.github.work = None;
                match result {
                    Ok(value) => done(store, value, cx),
                    Err(error) => store.gh_failed(spot, error, cx),
                }
                store.code_after_github(cx);
                cx.emit(StoreEvent::WorkbenchChanged);
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// Shows what went wrong next to the action, and as a message. A stopped call is not
    /// an error.
    fn gh_failed(&mut self, spot: github::Spot, error: github::GhError, cx: &mut Context<Self>) {
        let g = &mut self.state.workbench.github;
        let stopped = error == github::GhError::Cancelled;
        match spot {
            github::Spot::Settings => g.connection = if stopped { github::Connection::Unchecked } else { github::Connection::Problem(error.clone()) },
            github::Spot::AddWorkspace => {
                if let Some(panel) = &mut g.add {
                    panel.candidates = None;
                    panel.loading = false;
                }
            }
            github::Spot::Repositories => g.list.iter_mut().for_each(|panel| panel.loading = false),
            github::Spot::Refresh | github::Spot::Board | github::Spot::BoardAuto | github::Spot::People => {}
        }
        if stopped {
            return self.workbench_message(Message::info("The GitHub request was stopped."), cx);
        }
        let text = github::error_text(&error);
        if spot == github::Spot::BoardAuto {
            // The periodic read only says it in the toolbar.
            g.errors.insert(github::Spot::Board, text);
            return cx.emit(StoreEvent::WorkbenchChanged);
        }
        g.errors.insert(spot, text.clone());
        self.workbench_message(Message::error(text), cx);
        cx.emit(StoreEvent::WorkbenchChanged);
    }

    fn gh_connect(&mut self, cx: &mut Context<Self>) {
        let started = self.gh_start(
            Work::Connect,
            github::Spot::Settings,
            github::connect,
            |store, accounts, _| store.state.workbench.github.connection = github::Connection::Connected(accounts),
            cx,
        );
        if started {
            self.state.workbench.github.connection = github::Connection::Connecting;
        }
    }

    fn gh_open_add(&mut self, account: Option<String>, cx: &mut Context<Self>) {
        let requested = account.clone().unwrap_or_default();
        let started = self.gh_start(
            Work::Candidates,
            github::Spot::AddWorkspace,
            move |program, cancel| github::open_add(program, account.as_deref(), cancel),
            |store, opened, cx| {
                let github::Opened { accounts, account, candidates } = opened;
                let loaded = candidates.as_ref().ok().cloned();
                if let Some(panel) = store.state.workbench.github.add.as_mut() {
                    *panel = github::AddPanel { accounts, account, candidates: loaded, loading: false };
                }
                if let Err(error) = candidates {
                    store.gh_failed(github::Spot::AddWorkspace, error, cx);
                }
            },
            cx,
        );
        if started {
            let panel = self.state.workbench.github.add.get_or_insert_with(Default::default);
            panel.candidates = None;
            panel.account = requested;
            panel.loading = true;
        }
    }

    fn gh_open_list(&mut self, project: String, cx: &mut Context<Self>) {
        let workspace = self.state.workbench.active();
        if workspace.kind == WorkspaceKind::Personal || self.state.workbench.project(&project).is_none() {
            return self.workbench_message(Message::error("Connect a repository owner in GitHub accounts and open its project first."), cx);
        }
        let id = project.clone();
        let started = self.gh_start(
            Work::Repositories,
            github::Spot::Repositories,
            move |program, cancel| github::repositories(program, &workspace, cancel),
            move |store, (rows, more), _| {
                if let Some(panel) = store.state.workbench.github.list.as_mut().filter(|l| l.project == id) {
                    (panel.rows, panel.more, panel.loading) = (rows, more, false);
                }
            },
            cx,
        );
        if started {
            self.state.workbench.github.list = Some(github::RepoPanel { project, loading: true, ..Default::default() });
        }
    }

    fn gh_refresh(&mut self, project: String, cx: &mut Context<Self>) {
        let workspace = self.state.workbench.active();
        let Some(found) = self.state.workbench.project(&project).cloned().filter(|_| workspace.kind != WorkspaceKind::Personal) else {
            return self.workbench_message(Message::error("Access is read from GitHub for projects of an organization or owner workspace."), cx);
        };
        let wanted = found.repositories.iter().filter_map(|r| r.github.clone()).collect();
        let board = found.board_repository.clone();
        self.gh_start(
            Work::Refresh,
            github::Spot::Refresh,
            move |program, cancel| github::refresh(program, &workspace, &wanted, board.as_deref(), cancel),
            move |store, refreshed, cx| {
                let (Some(w), board) = (store.workbench.as_mut(), refreshed.board) else { return };
                match w.keep_access(&mut store.state.workbench, &project, &refreshed.access) {
                    Ok(()) => {
                        match board {
                            Some(check) => store.state.workbench.github.board.insert(project, check),
                            None => store.state.workbench.github.board.remove(&project),
                        };
                        let more = if refreshed.more { " More repositories exist than were read." } else { "" };
                        store.workbench_message(Message::info(format!("Access read from GitHub.{more}")), cx);
                    }
                    Err(e) => store.workbench_message(Message::error(e), cx),
                }
            },
            cx,
        );
    }

    // ---------- repositories ----------

    /// Recheck saved folders without blocking the window.
    pub fn check_repositories(&mut self, cx: &mut Context<Self>) {
        let Some(w) = self.workbench.as_ref() else { return };
        let state = &mut self.state.workbench;
        state.readiness_check += 1;
        let check_id = state.readiness_check;
        let projects = state.projects.clone();
        if projects.iter().all(|p| p.repositories.is_empty()) {
            return;
        }
        let check = w.runtime().spawn_blocking(move || readiness(&projects));
        cx.spawn(async move |this, cx| {
            let Ok(ready) = check.await else { return };
            let _ = this.update(cx, |store, cx| {
                let state = &mut store.state.workbench;
                // A slower check of an old folder must not overwrite a newer result.
                if state.readiness_check == check_id && *state.readiness != ready {
                    state.readiness = Arc::new(ready);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn choose_folder(&mut self, cx: &mut Context<Self>) {
        if self.state.stealth {
            return self.notify_user("Turn off stealth mode before choosing folders.", true, cx);
        }
        let Some(access) = self.device_action() else { return };
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: true, prompt: Some("Search this folder".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(folders))) = rx.await {
                let _ = this.update(cx, |store, cx| {
                    if access.is_cancelled() || store.state.stealth { return; }
                    store.workbench_action(WorkbenchAction::AddFolders(folders), cx);
                    store.find_repositories(cx);
                });
            }
        })
        .detach();
    }

    /// Asks for the folder of one repository that is not on this PC.
    fn choose_repository_folder(&mut self, project: String, repository: String, cx: &mut Context<Self>) {
        if self.state.stealth {
            return self.notify_user("Turn off stealth mode before choosing folders.", true, cx);
        }
        let Some(access) = self.device_action() else { return };
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Use this folder".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(folders))) = rx.await
                && let Some(folder) = folders.into_iter().next()
            {
                let _ = this.update(cx, |store, cx| {
                    if access.is_cancelled() || store.state.stealth { return; }
                    store.workbench_action(WorkbenchAction::SetRepositoryFolder { project, repository, folder }, cx);
                });
            }
        })
        .detach();
    }

    /// Searches the saved folders on a background thread.
    fn find_repositories(&mut self, cx: &mut Context<Self>) {
        let Some(access) = self.device_action() else { return };
        let state = &mut self.state.workbench;
        if state.finding || state.repo_folders.is_empty() {
            return;
        }
        let Some(w) = self.workbench.as_ref() else { return };
        state.finding = true;
        let folders = state.repo_folders.clone();
        let search = w.runtime().spawn_blocking(move || discover(&folders, DISCOVER_DEPTH));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = search.await;
            let _ = this.update(cx, |store, cx| {
                if access.is_cancelled() { return; }
                store.state.workbench.finding = false;
                match found {
                    Ok(found) => store.state.workbench.found = Some(Arc::new(found)),
                    Err(e) => store.workbench_message(Message::error(e.to_string()), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_layout<T: Copy + PartialEq>(
        &mut self, layout: T, field: impl Fn(&mut WorkbenchSettings) -> &mut T, cx: &mut Context<Self>,
    ) {
        if *field(&mut self.state.workbench.settings) == layout { return; }
        if let (Some(w), Some(s)) = (self.workbench.as_mut(), self.services.as_ref()) {
            if let Err(error) = w.save_workbench_settings(&s.env, |settings| *field(settings) = layout) {
                self.notify_user(error, true, cx);
                return;
            }
        }
        *field(&mut self.state.workbench.settings) = layout;
    }

    // ---------- settings and the focus shortcut ----------

    /// The workbench settings as they will be stored with the main settings in `main`. With
    /// only main settings to save, they must leave the Meeting focus shortcut alone.
    pub fn check_workbench_settings(&self, new: Option<WorkbenchSettings>, main: &Env) -> Result<Option<WorkbenchSettings>, String> {
        let Some(w) = self.workbench.as_ref() else { return Ok(None) };
        match new {
            // The stored values first: an empty one clears a setting only while it can still be seen.
            Some(settings) => with_stored(settings, &w.settings).validate(main).map(Some),
            None if taken_by_main(&w.settings.focus_hotkey, main) => Err(SHORTCUT_TAKEN.into()),
            None => Ok(None),
        }
    }

    /// Registers a new Meeting focus shortcut before anything is saved. One that did not
    /// change never stops the save.
    pub fn try_focus_hotkey(&mut self, new: Option<&WorkbenchSettings>) -> Result<(), String> {
        let (Some(new), Some(w)) = (new, self.workbench.as_ref()) else { return Ok(()) };
        if new.focus_hotkey == w.settings.focus_hotkey {
            return Ok(());
        }
        let value = new.focus_hotkey.clone();
        self.bind_focus_hotkey(&value).map_err(|_| format!("Cannot register {value}. Choose a different shortcut."))
    }

    /// Stores what `check_workbench_settings` gave, after the main settings were saved. The provider is
    /// built again from them; a request that is running keeps the one it started with.
    pub fn apply_workbench_settings(&mut self, new: Option<WorkbenchSettings>) -> Result<(), String> {
        let (Some(w), Some(s)) = (self.workbench.as_mut(), self.services.as_ref()) else { return Ok(()) };
        w.provider = None;
        let saved = match new {
            Some(new) => new.save(&w.dir, &s.env).map(|stored| w.settings = stored).map_err(|e| format!("Main settings saved. Could not save desktop preferences. Check file access and try saving again. {e}")),
            None => Ok(()),
        };
        w.publish(&mut self.state.workbench);
        if saved.is_err() {
            let _ = self.register_focus_hotkey();
        }
        saved
    }

    /// Registers the saved Meeting focus shortcut, system-wide and under its own name.
    pub fn register_focus_hotkey(&mut self) -> Result<(), String> {
        let Some(value) = self.workbench.as_ref().map(|w| w.settings.focus_hotkey.clone()) else { return Ok(()) };
        self.bind_focus_hotkey(&value)
    }

    fn bind_focus_hotkey(&mut self, value: &str) -> Result<(), String> {
        self.state.workbench.focus_registered = false;
        let Some(hotkeys) = self.services.as_mut().and_then(|s| s.hotkeys.as_mut()) else { return Ok(()) };
        hotkeys.unregister(FOCUS_HOTKEY);
        // Everyday Ctrl combinations are left to the app in front; in our windows they work.
        if value.trim().is_empty() || shortcuts::is_contextual(value) {
            return Ok(());
        }
        hotkeys.register(FOCUS_HOTKEY, value)?;
        self.state.workbench.focus_registered = true;
        Ok(())
    }

    /// A shortcut another app owns is a message in the workspace; the others keep working.
    pub fn register_focus_hotkey_at_startup(&mut self) {
        if self.register_focus_hotkey().is_err()
            && let Some(w) = self.workbench.as_mut()
        {
            let value = crate::ui::kit::shortcut_chip(&w.settings.focus_hotkey);
            w.problems.push(format!("Could not register the Meeting focus shortcut {value}. Close any app using it, or choose another one in Settings."));
        }
    }
}

mod links;
pub(crate) mod auto;
mod evidence;
pub mod code;
pub mod people;
pub mod pulls;
pub mod shared;

#[cfg(test)]
mod tests;
