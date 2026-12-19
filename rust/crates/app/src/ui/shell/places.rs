//! Home and the workspaces: which one is shown, how to go there, and what can be done with a
//! workspace.
use copilot_core::workbench::{TicketStatus, Workspace, WorkspaceKind};
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::github;
use crate::model::{AppState, Page};
use crate::ui::kit::{self, MenuEntry, icons, menu_row, menu_separator};
use crate::ui::settings::Section;
use crate::ui::workspace::WorkspaceView;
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
pub(super) fn workspaces(w: &WorkbenchState) -> Vec<Workspace> {
    if w.workspaces.is_empty() { vec![Workspace::personal()] } else { w.workspaces.to_vec() }
}

/// The tickets of a workspace that wait for an approval.
pub(super) fn waiting(w: &WorkbenchState, workspace: &str) -> usize {
    w.all_tickets.iter().filter(|t| t.workspace == workspace && t.status == TicketStatus::Todo && !t.approved()).count()
}

/// A code session that is open in the workspace.
pub struct CodeSession {
    pub id: String,
    pub ticket: usize,
    pub title: String,
    pub running: bool,
}

/// The open code sessions of the active workspace. Nothing starts one yet: the rows and their
/// category are drawn as soon as this returns something.
pub(super) fn code_sessions(_: &AppState) -> Vec<CodeSession> {
    Vec::new()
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
pub(super) fn go_to(store: &Entity<Store>, id: &str, cx: &mut App) {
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
            .sentence("Choose where projects and tickets live. The accounts come from the GitHub CLI on this PC. Adding one never signs you in, switches accounts or changes anything on GitHub.")
            .body(crate::ui::github::add_body(view, state))
            .cancel("Close")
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
    fn only_drafts_without_an_approval_wait() {
        let w = crate::shots::shot("S20").0.workbench;
        let drafts = w.tickets.iter().filter(|t| t.status == TicketStatus::Todo && !t.approved()).count();
        assert!(drafts > 0);
        assert_eq!(waiting(&w, copilot_core::workbench::PERSONAL_WORKSPACE), drafts);
        assert_eq!(waiting(&w, "elsewhere"), 0);
    }
}
