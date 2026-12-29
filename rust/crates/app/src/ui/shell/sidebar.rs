//! The sidebar: one list for meetings and development.
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::places;
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme as t;
use crate::ui::kit::{self, Side, Status, Tip, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::ui::desktop;
use crate::workbench::code::CodeLocation;

pub(super) fn sidebar(view: &WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Div {
    let head = home_head(cx);
    let mut rows = home(view, state);
    if !state.focus_active() {
        rows.push(space());
        rows.extend(workspace(view, state));
    }
    div()
        .flex_none()
        .w(crate::ui::desktop::side())
        .relative()
        .child(div().absolute().top_0().right_0().h_full().w(px(6.))
            .child(deferred(crate::ui::desktop::handle(crate::ui::desktop::Panel::Navigation, cx))))
        .h_full()
        .flex()
        .flex_col()
        .child(div().flex_none().w_full().h(t::HEADER).px(px(8.)).flex().items_center().border_b_1().border_color(t::divider()).child(head))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                // Keep navigation and its divider in the client area. A native caption here
                // would steal the resize gesture and restore a maximized window.
                .child(probe("sidebar"))
                .child(
                    div()
                        .id("nav")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&view.shell.sidebar_scroll)
                        .child(div().px(px(8.)).pt(px(8.)).pb(super::foot::height(state) + px(16.)).flex().flex_col().gap(t::ROW_GAP).children(rows)),
                )
                .child(kit::scrollbar("nav".into(), &view.shell.sidebar_scroll)),
        )
}

/// A row that opens a page.
fn nav(view: &WorkspaceView, state: &AppState, id: &'static str, page: Page, icon: IconName) -> kit::Row {
    let store = view.store.clone();
    kit::row(id, page.title()).icon(icon).selected(state.page == page).probe(id).on_press(move |_, cx| Store::dispatch(&store, Action::OpenPage(page), cx))
}

/// Between two groups: with the gap of the rows, 16.
fn space() -> AnyElement {
    div().flex_none().h(px(14.)).into_any_element()
}

/// Looks like a search field and opens the search of Saved meetings.
fn home_head(cx: &mut Context<WorkspaceView>) -> impl IntoElement + use<> {
    let entity = cx.entity();
    kit::button("find-meeting", "Find a meeting").icon(icons::SEARCH).full().probe("findMeeting").on_click(move |_, window, cx| {
        entity.update(cx, |view, cx| view.find_meeting(window, cx));
    })
}

fn home(view: &WorkspaceView, state: &AppState) -> Vec<AnyElement> {
    vec![
        nav(view, state, "nav-meeting", Page::Meeting, icons::MEETING).into_any_element(),
        nav(view, state, "nav-transcript", Page::Transcript, icons::TRANSCRIPT).into_any_element(),
        nav(view, state, "nav-history", Page::History, icons::SAVED).into_any_element(),
        nav(view, state, "nav-context", Page::Context, icons::CONTEXT).count(state.context_files.len()).into_any_element(),
        nav(view, state, "nav-modes", Page::Modes, icons::MODES).into_any_element(),
    ]
}

fn workspace(view: &WorkspaceView, state: &AppState) -> Vec<AnyElement> {
    let mut rows = vec![kit::category("Work").into_any_element(), nav(view, state, "nav-board", Page::Board, icons::BOARD).count(state.workbench.open_count()).into_any_element()];
    if let Some(waiting) = places::pull_requests(state) {
        rows.push(nav(view, state, "nav-pulls", Page::Pulls, icons::PULL_REQUEST).badge(waiting).into_any_element());
    }
    rows.push(nav(view, state, "nav-projects", Page::Projects, icons::PROJECTS).into_any_element());
    rows.push(nav(view, state, "nav-code", Page::Code, icons::CODE).into_any_element());
    let rooms = super::room::rows(view, state);
    if !rooms.is_empty() {
        rows.push(space());
        rows.extend(rooms);
    }
    let sessions = places::code_sessions(state);
    let w = &state.workbench;
    let direct = w.code.folders.iter().filter(|f| w.known_owner(&f.workspace)
        && f.linked_project(&w.all_projects).is_some()).collect::<Vec<_>>();
    if !sessions.is_empty() || !direct.is_empty() {
        rows.push(space());
        let store = view.store.clone();
        let target = w.code.direct.clone();
        let create = kit::icon_button("new-session", icons::ADD, "New session")
            .line(if target.is_some() {"Add a session to the current project."} else {"Open a project folder in Code."})
            .size(20.,16.).probe("newSession").on_click(move |_,window,cx| {
                if let Some(id) = &target {
                    crate::ui::code::sessions::new_session(&store, id, window, cx);
                } else {
                    Store::dispatch(&store, Action::OpenPage(Page::Projects), cx);
                }
            });
        rows.push(kit::category("Sessions").child(create).into_any_element());
        for (i, parent) in direct.iter().enumerate() {
            if direct[..i].iter().any(|other| parent.same_checkout(other)) { continue; }
            let Some(project) = parent.linked_project(&w.all_projects) else { continue };
            let mut title = w.project_label(project);
            if let Some(repo) = project.repositories.iter().find(|r| r.id == parent.repository && project.repositories.len() > 1) {
                title.push_str(&format!(" · {}", repo.name));
            }
            let preferred = w.code.preferred_folder(&parent.workspace, &parent.project, &parent.repository).unwrap_or(parent);
            let owner = parent.workspace.clone();
            let target = CodeLocation::Folder(preferred.id.clone());
            let store = view.store.clone();
            let row = kit::row(SharedString::from(format!("project-session-{}", parent.id)), title)
                .icon(icons::PROJECTS)
                .tip(Tip::new(parent.folder.display().to_string()).line("Last session in this folder").side(Side::Right))
                .probe(format!("codeProject{}", project.name))
                .on_press(move |_, cx| desktop::open_session(&store, &owner, &target, cx));
            let (store, id, owner) = (view.store.clone(), parent.id.clone(), parent.workspace.clone());
            let add = kit::icon_button(SharedString::from(format!("session-add-{id}")), icons::ADD, "New session in this folder")
                .size(24.,16.).probe(format!("addSession-{id}"))
                .on_click(move |_, window, cx| {
                    if desktop::prepare_code(&store, &owner, Some(&CodeLocation::Folder(id.clone())), cx) {
                        crate::ui::code::sessions::new_session(&store, &id, window, cx);
                    }
                });
            rows.push(div().flex_none().flex().items_center().gap(px(2.))
                .child(div().min_w_0().flex_1().child(row)).child(add).into_any_element());
            for folder in direct.iter().filter(|f| f.same_checkout(parent)) {
                let tabs = w.code.tabs_of(&folder.id);
                let active = state.page == Page::Code && w.code.direct.as_ref() == Some(&folder.id);
                let owner = folder.workspace.clone();
                let target = CodeLocation::Folder(folder.id.clone());
                let store = view.store.clone();
                let mode = if folder.isolated.is_some() { "Isolated" } else { "Shared" };
                let status = w.code.project_status(&folder.id);
                let row = kit::row(SharedString::from(format!("code-{}", folder.id)), folder.name.clone())
                    .icon(icons::CODE).selected(active).unread(tabs.iter().any(|t| t.bell))
                    .when(tabs.iter().any(|t| t.program || t.bell), |row| row.trailing(kit::status_dot(
                        if tabs.iter().any(|t| t.bell) { Status::Working } else { Status::Ready }, 10., t::chrome())))
                    .tip(Tip::new(folder.name.clone()).line(format!("{mode} · {status} · {} tabs · {}", tabs.len(), folder.path().display())).side(Side::Right))
                    .probe(format!("subSession-{}", folder.id))
                    .on_press(move |_, cx| desktop::open_session(&store, &owner, &target, cx));
                let row = crate::ui::code::sessions::context_menu(
                    &view.store, &folder.workspace, CodeLocation::Folder(folder.id.clone()), None, row,
                );
                rows.push(div().flex_none().pl(px(18.)).child(row).into_any_element());
            }
        }
        rows.extend(sessions.into_iter().map(|s| {
            let store = view.store.clone();
            let dot = match &s {
                _ if s.making => Some(Status::Working),
                _ if s.planned => Some(Status::Offline),
                _ => s.running.then_some(Status::Ready),
            };
            let says = match &s {
                _ if s.making => "Its folders are being made.",
                _ if s.planned => "Not started.",
                _ if s.bell => "A terminal asks for you.",
                _ if s.running => "A program is running.",
                _ => "Nothing is running.",
            };
            // A ticket number stays unique even when two repositories use the same title.
            let row = kit::row(SharedString::from(format!("code-{}", s.id)), s.label.clone())
                .icon(icons::CODE)
                .selected(s.open)
                .unread(s.bell)
                .when_some(dot, |row, dot| row.trailing(kit::status_dot(dot, 10., t::chrome())))
                .tip(Tip::new(s.label).line(says).side(Side::Right))
                .probe(format!("codeSession{}", s.number))
                // The page of a plan is open already; choosing it again would check it again.
                .when(!(s.planned && s.open), |row| {
                    let (owner, location) = (s.owner.clone(), s.location.clone());
                    row.on_press(move |_, cx| desktop::open_session(&store, &owner, &location, cx))
                });
            crate::ui::code::sessions::context_menu(&view.store, &s.owner, s.location, None, row).into_any_element()
        }));
    }
    rows
}
