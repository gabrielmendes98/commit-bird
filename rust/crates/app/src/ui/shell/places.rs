//! Home and the workspaces: which one is shown, how to go there, and what can be done with a
//! workspace.
use commit_bird_core::workbench::{TicketStatus, Workspace, WorkspaceKind};
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::github;
use crate::model::{AppState, Page};
use crate::ui::kit::{self, MenuEntry, icons, menu_row, menu_separator};
use crate::ui::settings::Section;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::code::Phase;
use crate::workbench::{WorkbenchAction, WorkbenchState};

/// What the sidebar shows. It follows from the open page; Settings belongs to none and keeps the
/// place it was opened from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Home,
    Workspace,
}

/// What the shell remembers.
#[derive(Default)]
pub struct ShellState {
    place: Place,
    /// The page Home opens.
    home: Option<Page>,
    pub(super) rail_scroll: ScrollHandle,
    pub(super) sidebar_scroll: ScrollHandle,
}

impl ShellState {
    /// Follows the open page. Called once per frame, before anything is drawn.
    pub fn follow(&mut self, page: Page) {
        if page.is_work() {
            self.place = Place::Workspace;
        } else if page != Page::Settings {
            self.place = Place::Home;
            self.home = Some(page);
        }
    }

    pub fn home_page(&self) -> Page {
        self.home.unwrap_or(Page::Meeting)
    }
}

/// The place that is shown now. Meeting focus leaves only Home.
pub fn place_of(view: &WorkspaceView, state: &AppState) -> Place {
    if state.focus_active() { Place::Home } else { view.shell.place }
}

/// The workspaces, Personal first.
pub(in crate::ui) fn workspaces(w: &WorkbenchState) -> Vec<Workspace> {
    if w.workspaces.is_empty() { vec![Workspace::personal()] } else { w.workspaces.to_vec() }
}

/// The tickets of a workspace that wait for an approval.
pub(super) fn waiting(w: &WorkbenchState, workspace: &str) -> usize {
    w.all_tickets.iter().filter(|t| t.workspace == workspace && t.status == TicketStatus::Todo && !t.approved()).count()
}

/// A code session that is open in the workspace.
pub struct CodeSession {
    pub id: String,
    /// The id of its ticket, and the number people know it by.
    pub ticket: String,
    pub number: u64,
    pub title: String,
    /// A program is open in one of its terminals.
    pub running: bool,
    /// A terminal rang while another one was on the page.
    pub bell: bool,
    /// It is the one on the Code page.
    pub open: bool,
    /// Its work was not started: there is a plan and no session yet.
    pub planned: bool,
    /// The folders of the plan are being made.
    pub making: bool,
}

/// The open code sessions of the active workspace, oldest first, and after them the ticket that
/// is about to be started: while the person is on its page, or its folders are being made.
pub(super) fn code_sessions(state: &AppState) -> Vec<CodeSession> {
    let (w, code) = (&state.workbench, &state.workbench.code);
    let workspace = w.active().id;
    let of_workspace = |ticket: &str| w.all_tickets.iter().find(|t| t.id == ticket && t.workspace == workspace);
    let on_page = code.ticket.as_deref().filter(|_| state.page == Page::Code);
    let planned = code.setup.as_ref().filter(|s| code.session_of(&s.ticket).is_none()).and_then(|s| {
        let (open, making) = (on_page == Some(s.ticket.as_str()), s.phase == Phase::Creating);
        let t = of_workspace(&s.ticket).filter(|_| open || making)?;
        Some(CodeSession { id: "planned".into(), ticket: t.id.clone(), number: t.number, title: t.title.clone(), running: false, bell: false, open, planned: true, making })
    });
    code.sessions
        .iter()
        .filter(|s| !s.closed)
        .filter_map(|s| {
            let ticket = of_workspace(&s.ticket_id)?;
            let tabs = code.tabs_of(&s.id);
            Some(CodeSession {
                id: s.id.clone(),
                ticket: ticket.id.clone(),
                number: ticket.number,
                title: ticket.title.clone(),
                running: tabs.iter().any(|t| t.program),
                bell: tabs.iter().any(|t| t.bell),
                open: on_page == Some(ticket.id.as_str()),
                planned: false,
                making: false,
            })
        })
        .chain(planned)
        .collect()
}

/// How many pull requests of the active workspace wait for a look: open ones whose checks failed
/// or where a person asked for changes.
pub(super) fn pull_requests(state: &AppState) -> Option<usize> {
    Some(crate::ui::pulls::waiting(&state.workbench.pulls))
}

fn send(store: &Entity<Store>, action: WorkbenchAction, cx: &mut App) {
    Store::dispatch(store, Action::Workbench(action), cx);
}

/// A press on a workspace in the rail: it becomes the active one, and its Board opens.
pub(in crate::ui) fn go_to(store: &Entity<Store>, id: &str, cx: &mut App) {
    if store.read(cx).state.workbench.active().id != id {
        send(store, WorkbenchAction::SelectWorkspace(id.to_string()), cx);
    }
    Store::dispatch(store, Action::OpenPage(Page::Board), cx);
}

/// The menu under the name of the workspace. What cannot be done now says why.
pub fn workspace_menu(view: &Entity<WorkspaceView>, cx: &App) -> Vec<MenuEntry> {
    let store = view.read(cx).store.clone();
    let state = &store.read(cx).state;
    let w = &state.workbench;
    let active = w.active();
    let personal = active.kind == WorkspaceKind::Personal;
    let working = w.github.work.is_some().then(|| "Wait for the current action on GitHub to finish.".to_string());
    let only_here = "Personal stays on this PC.".to_string();
    let invite = if personal {
        Some(only_here.clone())
    } else {
        // Known once the people of this workspace were read; until then the page says it.
        let here = crate::people::place(w);
        w.people.people.as_ref().filter(|p| here.as_ref().is_some_and(|(place, account)| p.place == *place && p.account == *account)).and_then(crate::people::only_text)
    };
    let refresh = if personal { Some(only_here) } else { working };
    let settings = |section: Section| {
        let view = view.clone();
        move |_: &mut Window, cx: &mut App| view.update(cx, |v, cx| v.open_settings_at(section, cx))
    };
    let question = format!("Remove the workspace {}? Its projects and tickets must be moved or deleted first, and nothing changes on GitHub.", github::workspace_label(&active));
    let remove = {
        let (store, id) = (store.clone(), active.id.clone());
        kit::confirm(question, move |cx| send(&store, WorkbenchAction::RemoveWorkspace(id.clone()), cx))
    };
    let add_project = {
        let view = view.clone();
        move |window: &mut Window, cx: &mut App| {
            view.update(cx, |v, cx| {
                Store::dispatch(&v.store, Action::OpenPage(Page::Projects), cx);
                crate::ui::projects::new_project(v, window, cx);
            })
        }
    };
    vec![
        menu_row("Invite people").icon(icons::INVITE).blocked(invite).probe("menuInvite").on_pick(settings(Section::People)).into(),
        menu_row("Add project").icon(icons::ADD).probe("menuAddProject").on_pick(add_project).into(),
        menu_row("Refresh").icon(icons::REFRESH).blocked(refresh).probe("menuRefresh").on_pick(move |_, cx| send(&store, WorkbenchAction::RefreshBoard, cx)).into(),
        menu_row("GitHub settings").icon(icons::SETTINGS).probe("menuGithub").on_pick(settings(Section::Github)).into(),
        menu_separator(),
        menu_row("Remove workspace")
            .icon(icons::DELETE)
            .danger()
            .blocked(personal.then_some("Personal is always there."))
            .probe("menuRemove")
            .on_pick(move |window, cx| remove(&ClickEvent::default(), window, cx))
            .into(),
    ]
}

/// "Add workspace", a dialog over whatever page is open, while its panel is open in the state.
pub fn add_workspace_dialog(view: &WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let open = state.workbench.github.add.is_some() && !state.focus_active();
    let (entity, store) = (cx.entity(), view.store.clone());
    kit::dialog_when(open, "add-workspace", window, cx, move |_, cx| {
        let view = entity.read(cx);
        let state = &view.store.read(cx).state;
        let store = store.clone();
        kit::dialog("Add workspace")
            .sentence("Where projects and tickets live. Nothing changes on GitHub.")
            .body(crate::ui::github::add_body(view, state))
            .room(px(400.))
            .done("Done")
            .on_close(move |_, cx| send(&store, WorkbenchAction::CloseAddWorkspace, cx))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn the_place_follows_the_page_and_settings_keeps_it() {
        let mut shell = ShellState::default();
        assert_eq!((shell.place, shell.home_page()), (Place::Home, Page::Meeting));
        shell.follow(Page::Modes);
        shell.follow(Page::Board);
        assert_eq!((shell.place, shell.home_page()), (Place::Workspace, Page::Modes));
        shell.follow(Page::Settings);
        assert_eq!(shell.place, Place::Workspace);
        shell.follow(Page::Transcript);
        shell.follow(Page::Settings);
        assert_eq!((shell.place, shell.home_page()), (Place::Home, Page::Transcript));
    }

    #[test]
    fn code_sessions_are_the_open_ones_of_this_workspace() {
        use crate::workbench::code::{Tab, TabKind};
        let mut state = crate::shots::shot("S20").0;
        assert!(code_sessions(&state).is_empty());
        let tickets: Vec<_> = state.workbench.all_tickets.iter().take(3).cloned().collect();
        let session = |id: &str, ticket: &commit_bird_core::workbench::tickets::Ticket, closed: bool| commit_bird_core::workbench::sessions::CodeSession {
            id: id.into(),
            ticket_id: ticket.id.clone(),
            ticket_number: ticket.number,
            workspace: ticket.workspace.clone(),
            folder: Default::default(),
            created_at: 1,
            updated_at: 1,
            worktrees: vec![],
            author_cli: None,
            shell: None,
            closed,
            ticket_file_hash: None,
            pair_sent: Vec::new(),
            findings_hash: None,
        };
        state.page = Page::Code;
        let code = &mut state.workbench.code;
        code.sessions = std::sync::Arc::new(vec![session("a", &tickets[0], false), session("b", &tickets[1], true), session("c", &tickets[2], false)]);
        code.ticket = Some(tickets[2].id.clone());
        code.tabs = vec![Tab { id: "t".into(), session: "a".into(), name: "Git Bash".into(), title: "Git Bash".into(), kind: TabKind::Shell, starting: false, running: true, program: true, exit: None, started_at: 1, bell: true }];
        let rows: Vec<_> = code_sessions(&state).into_iter().map(|s| (s.id, s.number, s.running, s.bell, s.open)).collect();
        assert_eq!(rows, [("a".to_string(), tickets[0].number, true, true, false), ("c".to_string(), tickets[2].number, false, false, true)]);
        // A ticket that is about to be started stands after them, as long as its page is open.
        let code = &mut state.workbench.code;
        code.ticket = Some(tickets[1].id.clone());
        code.setup = Some(crate::shots::shot("S40").0.workbench.code.setup.map(|s| crate::workbench::code::Setup { ticket: tickets[1].id.clone(), ..s }).unwrap());
        let last = |state: &AppState| code_sessions(state).pop().map(|s| (s.number, s.planned, s.open));
        assert_eq!(last(&state), Some((tickets[1].number, true, true)));
        state.page = Page::Board;
        assert_eq!(last(&state), Some((tickets[2].number, false, false)));
        state.workbench.code.setup.as_mut().unwrap().phase = Phase::Creating;
        assert_eq!(last(&state), Some((tickets[1].number, true, false)));
        state.page = Page::Code;
        // The sessions of another workspace are in its own sidebar.
        state.workbench.all_tickets = std::sync::Arc::new(tickets.into_iter().map(|t| commit_bird_core::workbench::tickets::Ticket { workspace: "elsewhere".into(), ..t }).collect());
        assert!(code_sessions(&state).is_empty());
    }

    #[test]
    fn only_drafts_without_an_approval_wait() {
        let w = crate::shots::shot("S24").0.workbench;
        let drafts = w.tickets.iter().filter(|t| t.status == TicketStatus::Todo && !t.approved()).count();
        assert!(drafts > 0);
        assert_eq!(waiting(&w, commit_bird_core::workbench::PERSONAL_WORKSPACE), drafts);
        assert_eq!(waiting(&w, "elsewhere"), 0);
    }
}
