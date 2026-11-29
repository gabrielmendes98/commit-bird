//! The workbench side of the app (`docs/WORKBENCH.md`): Meeting focus, projects and the
//! local ticket board. It has its own services, runtime, agent provider and working flag,
//! so nothing here can hold up the meeting assistant. Everything that changes data goes
//! through [`WorkbenchServices::perform`], which only sees [`WorkbenchState`].
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use copilot_ai::openai::OpenAiProvider;
use copilot_ai::tickets::{RepositoryHint, TicketInput};
use copilot_core::history::Meeting;
use copilot_core::settings::{SHORTCUT_KEYS, normalize_shortcut, setting_default};
use copilot_core::workbench::{
    DraftTicket, FoundRepository, MeetingRef, Project, ProjectStore, Readiness, Repository, Ticket, TicketEdit, TicketStatus, TicketStore, WorkbenchSettings,
    discover, github_address,
};
use copilot_core::{Env, Platform};
use gpui_kit::*;
use tokio_util::sync::CancellationToken;

use crate::controller::{Action, Store, StoreEvent};
use crate::model::{AppState, Page};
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
    CancelTickets,
    EditTicket { id: String, edit: TicketEdit },
    ApproveTicket(String),
    MoveTicket { id: String, status: TicketStatus },
    DeleteTicket(String),
    CreateProject(String),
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
}

/// A workbench message, shown as a notice or held during Meeting focus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub text: String,
    pub error: bool,
    pub link: Option<Page>,
}

impl Message {
    fn info(text: impl Into<String>) -> Self {
        Self { text: text.into(), error: false, link: None }
    }

    fn error(text: impl Into<String>) -> Self {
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
    pub tickets: Arc<Vec<Ticket>>,
    pub projects: Arc<Vec<Project>>,
    /// Repository id to "its folder is on this PC"; missing while that is being checked.
    pub ready: Arc<BTreeMap<String, bool>>,
    pub filter: Filter,
    /// The project chosen for the last ticket creation of this run.
    pub(crate) last_project: Option<Option<String>>,
    pub working: Option<Working>,
    /// Messages held during Meeting focus.
    pub held: Vec<Message>,
    pub focus_hotkey: String,
    pub focus_registered: bool,
    pub repo_folders: Vec<PathBuf>,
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

    pub fn repository_name(&self, id: &str) -> Option<&str> {
        self.projects.iter().flat_map(|p| p.repositories.iter()).find(|r| r.id == id).map(|r| r.name.as_str())
    }

    /// Whether a repository's folder is on this PC; `None` while that is being checked.
    pub fn is_ready(&self, repository: &Repository) -> Option<bool> {
        match repository.path {
            None => Some(false),
            Some(_) => self.ready.get(&repository.id).copied(),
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

    pub fn meeting_count(&self, meeting: &str) -> usize {
        self.tickets.iter().filter(|t| t.meeting_id.as_deref() == Some(meeting)).count()
    }

    /// The project chosen by default for new tickets: the last one used, if it still exists.
    pub fn default_project(&self) -> Option<String> {
        let last = match &self.last_project {
            Some(chosen) => chosen.clone(),
            None => self.tickets.last().and_then(|t| t.project_id.clone()),
        };
        last.filter(|id| self.project(id).is_some())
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

fn quoted(title: &str) -> String {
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
    Some(FocusChange { closed_page, summary: None })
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
    provider: Arc<OpenAiProvider>,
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
    projects: ProjectStore,
    settings: WorkbenchSettings,
    provider: Option<Arc<OpenAiProvider>>,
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
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

impl WorkbenchServices {
    pub fn new(dir: PathBuf) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).thread_name("workbench").build().expect("workbench runtime");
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
        Self { runtime: Some(runtime), dir, tickets, projects, settings, provider: None, cancel: None, tickets_error, problems }
    }

    fn runtime(&self) -> &tokio::runtime::Runtime {
        self.runtime.as_ref().expect("workbench runtime")
    }

    /// Copies the stores into the state the pages render.
    fn publish(&self, state: &mut WorkbenchState) {
        state.tickets = Arc::new(self.tickets.list());
        state.projects = Arc::new(self.projects.list());
        state.focus_hotkey = self.settings.focus_hotkey.clone();
        state.repo_folders = self.settings.repo_folders.clone();
        if matches!(&state.filter, Filter::Project(id) if state.project(id).is_none()) {
            state.filter = Filter::All;
        }
    }

    /// Every change to tickets, projects and folders.
    fn perform(&mut self, state: &mut WorkbenchState, env: &Env, action: &WorkbenchAction) -> Result<Done, String> {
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
                let project = self.projects.save(Project::new(name))?;
                Ok(Done { notice: Some("Project created.".into()), created_project: Some(project.id) })
            }
            WorkbenchAction::RenameProject { id, name } => {
                let mut project = self.projects.get(id)?;
                project.name = name.clone();
                self.projects.save(project)?;
                Done::told("Project renamed.")
            }
            WorkbenchAction::RemoveProject(id) => {
                self.projects.remove(id)?;
                Done::told("Project removed. Its tickets stay on the board.")
            }
            WorkbenchAction::SetBoardRepository { project, repository } => {
                let mut project = self.projects.get(project)?;
                project.board_repository = repository.clone();
                self.projects.save(project)?;
                Done::told("Board repository saved.")
            }
            WorkbenchAction::SetRepositoryFolder { project, repository, folder } => {
                let project = clone_folder(&self.projects.get(project)?, repository, folder)?;
                self.projects.save(project)?;
                Done::told("Folder set. The repository is ready.")
            }
            WorkbenchAction::AddFound { project, found } => {
                let mut project = self.projects.get(project)?;
                let added = found.iter().filter(|f| add_found(&mut project, f)).count();
                if added == 0 {
                    return Err("Those repositories are already in this project.".into());
                }
                self.projects.save(project)?;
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
                self.projects.save(project)?;
                Done::told("1 repository added.")
            }
            WorkbenchAction::RemoveRepository { project, repository } => {
                let mut project = self.projects.get(project)?;
                project.repositories.retain(|r| &r.id != repository);
                self.projects.save(project)?;
                Done::told("Repository removed from the project.")
            }
            WorkbenchAction::AddFolders(folders) => {
                let mut settings = self.settings.clone();
                settings.repo_folders.extend(folders.iter().cloned());
                self.settings = settings.save(&self.dir, env).map_err(|e| {
                    if e == SHORTCUT_TAKEN { "The Meeting focus shortcut is already used by another action. Change it in Settings first.".into() } else { e }
                })?;
                Done::quiet()
            }
            // The rest is not a change to stored data.
            _ => Done::quiet(),
        }
    }

    /// The workbench's own provider, built from the same configuration as the assistant's.
    fn provider(&mut self, env: &Env) -> Result<Arc<OpenAiProvider>, String> {
        if let Some(p) = &self.provider {
            return Ok(p.clone());
        }
        let provider = Arc::new(crate::services::build_provider(env)?);
        self.provider = Some(provider.clone());
        Ok(provider)
    }

    /// Prepares a ticket creation and marks it as running. `None`: nothing starts, during
    /// Meeting focus.
    fn begin_tickets(&mut self, state: &mut WorkbenchState, focus: bool, env: &Env, meeting: &Meeting, project: Option<&str>, again: bool) -> Result<Option<TicketJob>, String> {
        if focus {
            return Ok(None);
        }
        if state.working.is_some() {
            return Err("Tickets are already being created. Wait for them or stop.".into());
        }
        if let Some(e) = &self.tickets_error {
            return Err(e.clone());
        }
        let existing = state.meeting_count(&meeting.id);
        if existing > 0 && !again {
            return Err(format!("This meeting already has {}. Confirm to create more.", plural(existing, "ticket", "tickets")));
        }
        if !copilot_core::config::missing_agent_keys(env)?.is_empty() {
            return Err("Add your AI provider key in Settings.".into());
        }
        let provider = self.provider(env)?;
        let project = project.and_then(|id| state.project(id)).cloned();
        let repositories = project.iter().flat_map(|p| p.repositories.iter()).map(|r| RepositoryHint { id: r.id.clone(), name: r.name.clone(), github: r.github.clone() }).collect();
        let cancel = CancellationToken::new();
        self.cancel = Some(cancel.clone());
        state.last_project = Some(project.as_ref().map(|p| p.id.clone()));
        state.working = Some(Working { meeting_id: meeting.id.clone(), meeting_title: meeting.title.clone() });
        Ok(Some(TicketJob {
            meeting: MeetingRef { id: meeting.id.clone(), title: meeting.title.clone() },
            project: project.map(|p| p.id),
            input: TicketInput {
                title: meeting.title.clone(),
                transcript: meeting.transcript.clone(),
                notes: meeting.notes.clone(),
                repositories,
                language: copilot_core::settings::output_language(env).to_string(),
            },
            provider,
            cancel,
        }))
    }

    /// Stores the drafts of a finished ticket creation and says what happened.
    fn finish_tickets(&mut self, state: &mut WorkbenchState, meeting: &MeetingRef, project: Option<&str>, stopped: bool, result: Result<Vec<DraftTicket>, String>) -> Message {
        state.working = None;
        self.cancel = None;
        let message = match result {
            _ if stopped => Message::info("Ticket creation stopped."),
            Err(e) => Message::error(format!("Could not create tickets. {e}")),
            Ok(mut drafts) => {
                // The project or its repositories may have changed in the meantime.
                let project = project.and_then(|id| self.projects.get(id).ok());
                for draft in &mut drafts {
                    draft.repository_ids.retain(|id| project.as_ref().is_some_and(|p| p.repositories.iter().any(|r| &r.id == id)));
                }
                match self.tickets.add_drafts(meeting, project.as_ref().map(|p| p.id.as_str()), &drafts) {
                    Ok(tickets) if tickets.is_empty() => Message::info(format!("No work to turn into tickets was found in {}.", quoted(&meeting.title))),
                    Ok(tickets) => Message {
                        link: Some(Page::Board),
                        ..Message::info(format!("{} created from {}.", plural(tickets.len(), "ticket", "tickets"), quoted(&meeting.title)))
                    },
                    Err(e) => Message::error(format!("Could not create tickets. {e}")),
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

/// The startup notice for projects that were kept as they were.
fn unreadable_projects(count: usize) -> String {
    match count {
        1 => "One project could not be read and was left as it is.".into(),
        n => format!("{n} projects could not be read and were left as they are."),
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
        return Err("This repository has no GitHub address to compare the folder with.".into());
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
    (!text.is_empty()).then(|| github_address(text).unwrap_or_else(|| text.to_string()))
}

/// `owner/name` from an address a person typed. What is not recognised stays as typed, and
/// saving the project refuses it.
fn parse_address(text: &str) -> String {
    let text = text.trim();
    github_address(text).or_else(|| github_address(&format!("https://{text}"))).unwrap_or_else(|| text.to_string())
}

/// Which repositories have their folder on this PC. Reads the disk.
fn readiness(projects: &[Project]) -> BTreeMap<String, bool> {
    projects.iter().flat_map(|p| p.repositories.iter()).map(|r| (r.id.clone(), r.readiness() == Readiness::Ready)).collect()
}

// ---------- store ----------

impl Store {
    /// Loads the workbench data. Before the shortcuts are registered.
    pub fn start_workbench(&mut self) {
        let Some(s) = self.services.as_ref() else { return };
        let workbench = WorkbenchServices::new(s.data_dir.clone());
        workbench.publish(&mut self.state.workbench);
        self.workbench = Some(workbench);
    }

    /// Says what went wrong at startup, once.
    pub fn workbench_started(&mut self, cx: &mut Context<Self>) {
        self.check_repositories(cx);
        let problems = self.workbench.as_mut().map(|w| std::mem::take(&mut w.problems)).unwrap_or_default();
        if !problems.is_empty() {
            self.workbench_message(Message::error(problems.join(" ")), cx);
        }
    }

    pub fn workbench_action(&mut self, action: WorkbenchAction, cx: &mut Context<Self>) {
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
            WorkbenchAction::SetFilter(filter) => {
                self.state.workbench.filter = filter;
                cx.emit(StoreEvent::WorkbenchChanged);
            }
            _ if self.services.is_none() || self.workbench.is_none() => self.notify_user("This action is not available in preview mode.", true, cx),
            WorkbenchAction::CreateTickets { meeting, project, again } => self.create_tickets(&meeting, project.as_deref(), again, cx),
            WorkbenchAction::CancelTickets => {
                if let Some(w) = self.workbench.as_mut() {
                    w.cancel_tickets();
                }
            }
            WorkbenchAction::FindRepositories if self.state.workbench.repo_folders.is_empty() => self.choose_folder(cx),
            WorkbenchAction::FindRepositories => self.find_repositories(cx),
            WorkbenchAction::ChooseFolder => self.choose_folder(cx),
            WorkbenchAction::ChooseRepositoryFolder { project, repository } => self.choose_repository_folder(project, repository, cx),
            change => {
                let (Some(w), Some(s)) = (self.workbench.as_mut(), self.services.as_ref()) else { return };
                match w.perform(&mut self.state.workbench, &s.env, &change) {
                    Ok(done) => {
                        if let Some(id) = done.created_project {
                            cx.emit(StoreEvent::ProjectCreated(id));
                        }
                        if let Some(text) = done.notice {
                            self.workbench_message(Message::info(text), cx);
                        }
                        self.check_repositories(cx);
                        cx.emit(StoreEvent::WorkbenchChanged);
                    }
                    // Nothing changed: the forms keep what was typed.
                    Err(e) => self.workbench_message(Message::error(e), cx),
                }
            }
        }
    }

    /// Shows a workbench message in the workspace, or holds it during Meeting focus.
    fn workbench_message(&mut self, message: Message, cx: &mut Context<Self>) {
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
        let Some(change) = sync_focus(&mut self.state) else { return };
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
        let job = match job {
            Ok(Some(job)) => job,
            Ok(None) => return,
            Err(e) => return self.workbench_message(Message::error(e), cx),
        };
        let TicketJob { meeting, project, input, provider, cancel } = job;
        let token = cancel.clone();
        let running = w.runtime().spawn(async move { copilot_ai::tickets::meeting_tickets(provider.as_ref(), &input, token).await });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = running.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |store, cx| {
                let Some(w) = store.workbench.as_mut() else { return };
                let message = w.finish_tickets(&mut store.state.workbench, &meeting, project.as_deref(), cancel.is_cancelled(), result);
                store.workbench_message(message, cx);
                cx.emit(StoreEvent::WorkbenchChanged);
                cx.notify();
            });
        })
        .detach();
    }

    // ---------- repositories ----------

    /// Checks on a background thread which repositories are on this PC.
    pub fn check_repositories(&mut self, cx: &mut Context<Self>) {
        let Some(w) = self.workbench.as_ref() else { return };
        let projects = self.state.workbench.projects.clone();
        if projects.iter().all(|p| p.repositories.is_empty()) {
            return;
        }
        let check = w.runtime().spawn_blocking(move || readiness(&projects));
        cx.spawn(async move |this, cx| {
            let Ok(ready) = check.await else { return };
            let _ = this.update(cx, |store, cx| {
                if *store.state.workbench.ready != ready {
                    store.state.workbench.ready = Arc::new(ready);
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
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: true, prompt: Some("Search this folder".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(folders))) = rx.await {
                let _ = this.update(cx, |store, cx| {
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
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Use this folder".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(folders))) = rx.await
                && let Some(folder) = folders.into_iter().next()
            {
                let _ = this.update(cx, |store, cx| store.workbench_action(WorkbenchAction::SetRepositoryFolder { project, repository, folder }, cx));
            }
        })
        .detach();
    }

    /// Searches the saved folders on a background thread.
    fn find_repositories(&mut self, cx: &mut Context<Self>) {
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

    // ---------- settings and the focus shortcut ----------

    /// The workbench settings as they will be stored with the main settings in `main`. With
    /// only main settings to save, they must leave the Meeting focus shortcut alone.
    pub fn check_workbench_settings(&self, new: Option<WorkbenchSettings>, main: &Env) -> Result<Option<WorkbenchSettings>, String> {
        let Some(w) = self.workbench.as_ref() else { return Ok(None) };
        match new {
            Some(settings) => settings.validate(main).map(Some),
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

    /// Stores the workbench settings after the main settings were saved. The provider is
    /// built again from them; a request that is running keeps the one it started with.
    pub fn apply_workbench_settings(&mut self, new: Option<WorkbenchSettings>) -> Result<(), String> {
        let (Some(w), Some(s)) = (self.workbench.as_mut(), self.services.as_ref()) else { return Ok(()) };
        w.provider = None;
        let saved = match new {
            Some(new) => new.save(&w.dir, &s.env).map(|stored| w.settings = stored).map_err(|e| format!("The main settings were saved, the Board and Meeting focus settings were not. {e}")),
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

#[cfg(test)]
mod tests;
