//! The sidebar: the pages of Home, or the pages of a workspace.
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Place, places};
use crate::controller::{Action, Store};
use crate::model::{AppState, MeetingItem, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Side, Status, Tip, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::WorkbenchAction;
use crate::workbench::code::CodeAction;

pub(super) fn sidebar(view: &WorkspaceView, state: &AppState, place: Place, cx: &mut Context<WorkspaceView>) -> Div {
    let (head, rows) = match place {
        Place::Home => (home_head(view, cx).into_any_element(), home(view, state, cx)),
        Place::Workspace => (workspace_head(state, cx).into_any_element(), workspace(view, state)),
    };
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

fn quiet(text: &'static str) -> AnyElement {
    div().flex_none().px(px(8.)).py(px(4.)).type_small().text_color(t::muted()).child(text).into_any_element()
}

// ---------- Home ----------

/// Looks like a search field and opens the search of Saved meetings.
fn home_head(view: &WorkspaceView, cx: &mut Context<WorkspaceView>) -> impl IntoElement + use<> {
    let (store, entity) = (view.store.clone(), cx.entity());
    kit::button("find-meeting", "Find a meeting").icon(icons::SEARCH).full().probe("findMeeting").on_click(move |_, window, cx| {
        Store::dispatch(&store, Action::OpenPage(Page::History), cx);
        entity.update(cx, |v, cx| v.page_state.history_search.update(cx, |i, cx| i.focus(window, cx)));
    })
}

fn home(view: &WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Vec<AnyElement> {
    let saved = state.page == Page::History;
    let mut rows = vec![
        nav(view, state, "nav-meeting", Page::Meeting, icons::MEETING).into_any_element(),
        nav(view, state, "nav-transcript", Page::Transcript, icons::TRANSCRIPT).into_any_element(),
        nav(view, state, "nav-history", Page::History, icons::SAVED).into_any_element(),
        nav(view, state, "nav-context", Page::Context, icons::CONTEXT).count(state.context_files.len()).into_any_element(),
        nav(view, state, "nav-modes", Page::Modes, icons::MODES).into_any_element(),
    ];
    // Saved meetings shows them itself.
    if saved {
        return rows;
    }
    rows.extend([space(), kit::category("Recent meetings").into_any_element()]);
    if state.recent_meetings.is_empty() {
        rows.push(quiet("Meetings with speech appear here."));
    }
    let entity = cx.entity();
    rows.extend(state.recent_meetings.iter().enumerate().map(|(n, meeting)| recent(&entity, meeting).probe(format!("recentMeeting{n}")).into_any_element()));
    rows
}

fn recent(view: &Entity<WorkspaceView>, meeting: &MeetingItem) -> kit::Row {
    let (view, id) = (view.clone(), meeting.id.clone());
    kit::row(SharedString::from(format!("recent-{}", meeting.id)), meeting.name())
        .trailing(kit::small(short_date(meeting.started_at)).flex_none())
        .on_press(move |_, cx| view.update(cx, |v, cx| v.open_meeting(&id, cx)))
}

/// "Today", "Nov 27", and with the year when it is another one.
fn short_date(ms: i64) -> String {
    let Some(at) = chrono::DateTime::from_timestamp_millis(ms).map(|d| d.with_timezone(&chrono::Local)) else { return String::new() };
    date_text(at.date_naive(), chrono::Local::now().date_naive())
}

fn date_text(day: chrono::NaiveDate, today: chrono::NaiveDate) -> String {
    use chrono::Datelike as _;
    if day == today {
        "Today".into()
    } else if day.year() == today.year() {
        day.format("%b %-d").to_string()
    } else {
        day.format("%b %-d, %Y").to_string()
    }
}

// ---------- a workspace ----------

/// The name of the workspace. A press opens its menu.
fn workspace_head(state: &AppState, cx: &mut Context<WorkspaceView>) -> impl IntoElement + use<> {
    let name = super::rail::name_of(&state.workbench.active());
    WorkspaceHead { name: name.into(), view: cx.entity() }
}

/// The id of the button that owns the workspace menu.
pub const WORKSPACE_MENU: &str = "workspace-menu";

#[derive(IntoElement)]
struct WorkspaceHead {
    name: SharedString,
    view: Entity<WorkspaceView>,
}

impl RenderOnce for WorkspaceHead {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = ElementId::from(WORKSPACE_MENU);
        let focus = kit::focus_of(&id, window, cx);
        let ringed = kit::rings(&focus, kit::Look::Rest, window);
        let open = kit::menu_is_open(&id, cx);
        let el = div()
            .id(id.clone())
            .relative()
            .w_full()
            .h(t::ROW)
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(t::RADIUS_8)
            .cursor_pointer()
            .track_focus(&focus)
            .when(open, |d| d.bg(t::selected()))
            .when(!open, |d| d.hover(|s| s.bg(t::hover())).active(|s| s.bg(t::hover_strong())))
            .child(div().flex_1().min_w_0().cut().in_middle().type_heading().text_color(t::strong()).child(self.name))
            .child(kit::icon(icons::DOWN, 20.).flex_none().text_color(t::help()))
            .when(ringed, |d| d.child(kit::ring(t::RADIUS_8, true)))
            .child(probe("workspaceMenu"));
        let view = self.view;
        kit::with_menu(el, id, move |_, cx| places::workspace_menu(&view, cx))
    }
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
    let direct = w.code.folders.iter().filter(|f| f.workspace == w.active_workspace).collect::<Vec<_>>();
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
            let Some(project) = w.project(&parent.project) else { continue };
            let title = project.repositories.iter().find(|r| r.id == parent.repository && project.repositories.len() > 1)
                .map(|r| format!("{} · {}", project.name, r.name)).unwrap_or_else(|| project.name.clone());
            let action = CodeAction::OpenProject { project: project.id.clone(), repository: parent.repository.clone() };
            let store = view.store.clone();
            let row = kit::row(SharedString::from(format!("project-session-{}", parent.repository)), title)
                .icon(icons::PROJECTS)
                .tip(Tip::new(parent.folder.display().to_string()).line("Last session in this folder").side(Side::Right))
                .probe(format!("codeProject{}", project.name))
                .on_press(move |_, cx| Store::dispatch(&store, Action::Workbench(WorkbenchAction::Code(action.clone())), cx));
            let (store, id) = (view.store.clone(), parent.id.clone());
            let add = kit::icon_button(SharedString::from(format!("session-add-{id}")), icons::ADD, "New session in this folder")
                .size(24.,16.).probe(format!("addSession-{id}"))
                .on_click(move |_,window,cx| crate::ui::code::sessions::new_session(&store,&id,window,cx));
            rows.push(div().flex_none().flex().items_center().gap(px(2.))
                .child(div().min_w_0().flex_1().child(row)).child(add).into_any_element());
            for folder in direct.iter().filter(|f| f.same_checkout(parent)) {
                let tabs = w.code.tabs_of(&folder.id);
                let active = state.page == Page::Code && w.code.direct.as_ref() == Some(&folder.id);
                let action = CodeAction::ProjectSession(crate::workbench::code::ProjectSession::Open(folder.id.clone()));
                let store = view.store.clone();
                let mode = if folder.isolated.is_some() { "Isolated" } else { "Shared" };
                let status = w.code.project_status(&folder.id);
                let row = kit::row(SharedString::from(format!("code-{}", folder.id)), folder.name.clone())
                    .icon(icons::CODE).selected(active).unread(tabs.iter().any(|t| t.bell))
                    .when(tabs.iter().any(|t| t.program || t.bell), |row| row.trailing(kit::status_dot(
                        if tabs.iter().any(|t| t.bell) { Status::Working } else { Status::Ready }, 10., t::chrome())))
                    .tip(Tip::new(format!("{mode} · {status}")).line(format!("{} tabs · {}", tabs.len(), folder.path().display())).side(Side::Right))
                    .probe(format!("subSession-{}", folder.id))
                    .on_press(move |_, cx| Store::dispatch(&store, Action::Workbench(WorkbenchAction::Code(action.clone())), cx));
                rows.push(div().flex_none().pl(px(18.)).child(row).into_any_element());
            }
        }
        rows.extend(sessions.into_iter().map(|s| {
            let (store, ticket) = (view.store.clone(), s.ticket.clone());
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
            // The number is in the tip: the name needs the whole row.
            kit::row(SharedString::from(format!("code-{}", s.id)), s.title.clone())
                .icon(icons::CODE)
                .selected(s.open)
                .unread(s.bell)
                .when_some(dot, |row, dot| row.trailing(kit::status_dot(dot, 10., t::chrome())))
                .tip(Tip::new(format!("#{} {}", s.number, s.title)).line(says).side(Side::Right))
                .probe(format!("codeSession{}", s.number))
                // The page of a plan is open already; choosing it again would check it again.
                .when(!(s.planned && s.open), |row| row.on_press(move |_, cx| Store::dispatch(&store, Action::Workbench(WorkbenchAction::Code(CodeAction::Choose(ticket.clone()))), cx)))
                .into_any_element()
        }));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::date_text;
    use chrono::NaiveDate;
    use core::prelude::v1::test;

    #[test]
    fn dates_are_as_short_as_they_can_be() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let today = day(2026, 12, 18);
        assert_eq!(date_text(today, today), "Today");
        assert_eq!(date_text(day(2026, 11, 27), today), "Nov 27");
        assert_eq!(date_text(day(2025, 3, 4), today), "Mar 4, 2025");
    }
}
