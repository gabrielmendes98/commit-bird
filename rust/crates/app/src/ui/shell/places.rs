//! Sidebar destinations, open sessions and GitHub account setup.
#[cfg(test)]
use commit_bird_core::workbench::TicketStatus;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::ui::kit;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::code::{CodeLocation, Phase};
use crate::workbench::WorkbenchAction;
#[cfg(test)]
use crate::workbench::WorkbenchState;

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
    pub(crate) visits: super::history::History,
    /// The page Home opens.
    home: Option<Page>,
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
    if state.access.locked() || state.focus_active() { Place::Home } else { view.shell.place }
}

/// The tickets of a workspace that wait for an approval.
#[cfg(test)]
pub(super) fn waiting(w: &WorkbenchState, workspace: &str) -> usize {
    w.all_tickets.iter().filter(|t| t.workspace == workspace && t.status == TicketStatus::Todo && !t.approved()).count()
}

/// A local ticket session and the original owner needed to reopen it.
pub struct CodeSession {
    pub id: String,
    pub owner: String,
    pub location: CodeLocation,
    pub number: u64,
    pub label: String,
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

/// List open sessions across the profile. Only the current board owns the
/// unfinished plan at the end of the list.
pub(super) fn code_sessions(state: &AppState) -> Vec<CodeSession> {
    let (w, code) = (&state.workbench, &state.workbench.code);
    let on_page = code.ticket.as_deref().filter(|_| state.page == Page::Code);
    let planned = code.setup.as_ref().filter(|s| code.session_of(&s.ticket).is_none()).and_then(|s| {
        let (open, making) = (on_page == Some(s.ticket.as_str()), s.phase == Phase::Creating);
        let t = w.all_tickets.iter().find(|t| t.id == s.ticket && t.workspace == w.active_workspace
            && !t.remote.as_ref().is_some_and(|r| r.hidden)).filter(|_| open || making)?;
        Some(CodeSession {
            id: "planned".into(), owner: t.workspace.clone(), location: CodeLocation::Plan(t.id.clone()),
            number: t.number, label: format!("#{} {}", t.number, t.title), running: false, bell: false, open, planned: true, making,
        })
    });
    code.sessions
        .iter()
        .filter(|s| !s.closed && w.known_owner(&s.workspace))
        .filter_map(|s| {
            let ticket = w.session_ticket(s)?;
            let tabs = code.tabs_of(&s.id);
            Some(CodeSession {
                id: s.id.clone(),
                owner: s.workspace.clone(),
                location: CodeLocation::Session(s.id.clone()),
                number: ticket.number,
                label: s.label(ticket),
                running: tabs.iter().any(|t| t.program),
                bell: tabs.iter().any(|t| t.bell),
                open: s.workspace == w.active_workspace && on_page == Some(ticket.id.as_str()),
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

/// Choose the GitHub account and owner to connect for new projects.
pub fn add_workspace_dialog(view: &WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let open = state.workbench.github.add.is_some() && !state.focus_active();
    let (entity, store) = (cx.entity(), view.store.clone());
    kit::dialog_when(open, "add-workspace", window, cx, move |_, cx| {
        let view = entity.read(cx);
        let state = &view.store.read(cx).state;
        let store = store.clone();
        kit::dialog("Connect a GitHub owner")
            .sentence("Choose the account and owner for new projects. This does not change anything on GitHub.")
            .body(crate::ui::github::add_body(&entity, view, state))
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
    fn code_sessions_follow_the_original_ticket_across_board_changes() {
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
            display_name: None,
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
        // Changing boards makes the unfinished plan unavailable, but the two
        // saved rows keep their owner and never select a terminal by themselves.
        let owner = state.workbench.active_workspace.clone();
        assert!(state.workbench.tab_available(&state.workbench.code.tabs[0]));
        state.workbench.active_workspace = "personal".into();
        assert!(!state.workbench.tab_available(&state.workbench.code.tabs[0]));
        let rows = code_sessions(&state);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.owner == owner && !row.open && !row.planned));
        assert!(rows[0].location.available(&state.workbench, &owner));
        assert!(!rows[0].location.available(&state.workbench, "personal"));
        assert_eq!(state.workbench.code.tabs.len(), 1);
        assert!(state.workbench.code.active.is_none());
        let mut hidden = state.workbench.all_tickets.to_vec();
        hidden[0].remote.as_mut().unwrap().hidden = true;
        state.workbench.all_tickets = std::sync::Arc::new(hidden);
        assert!(!rows[0].location.available(&state.workbench, &owner));
        assert_eq!(code_sessions(&state).len(), 1);
        // Reusing a ticket ID under another account cannot expose old work.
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
