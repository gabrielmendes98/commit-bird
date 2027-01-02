//! Main-window layout. Meeting focus is a separate privacy control.
use super::{
    fields,
    kit::{self, icons},
    workspace::WorkspaceView,
};
use crate::{
    controller::{Action, Store},
    model::{AppState, Page},
    theme as t, win,
    workbench::code::CodeLocation,
    windows::AppWindows,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use std::{cell::Cell, path::PathBuf};

type Rect = (i32, i32, i32, i32);
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub folded: bool,
    pub focus: bool,
    pub sidebar: f32,
    pub details: f32,
    pub horizontal: f32,
    pub vertical: f32,
    pub transcript: f32,
    bounds: Option<Rect>,
    maximized: bool,
    pub splits: std::collections::HashMap<String, (String, String, bool)>,
    split_sizes: std::collections::HashMap<String, [f32; 2]>,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            folded: false,
            focus: false,
            sidebar: 250.,
            details: 264.,
            horizontal: 0.5,
            vertical: 0.5,
            transcript: 0.4,
            splits: Default::default(),
            split_sizes: Default::default(),
            bounds: None,
            maximized: false,
        }
    }
}
impl Layout {
    pub fn split_size(&self, id: &str, stacked: bool) -> f32 {
        self.split_sizes.get(id).copied().unwrap_or([self.horizontal, self.vertical])[stacked as usize].clamp(0.2, 0.8)
    }
    fn constrain(&mut self) {
        self.sidebar = self.sidebar.clamp(214., 380.);
        self.details = self.details.clamp(228., 480.);
        self.horizontal = self.horizontal.clamp(0.2, 0.8);
        self.vertical = self.vertical.clamp(0.2, 0.8);
        self.transcript = self.transcript.clamp(0.2, 0.8);
    }
}

// Like the theme, these measurements belong to the one workspace on the UI thread.
// Page breakpoints and actual sidebar drawing must always agree.
#[derive(Clone, Copy)]
struct Metrics {
    side: f32,
    details: f32,
    title: f32,
    transcript: f32,
}
thread_local! {static METRICS: Cell<Metrics> = const {Cell::new(Metrics{side:250.,details:264.,title:32.,transcript:0.4})};}
pub fn nav() -> Pixels {
    side()
}
pub fn side() -> Pixels {
    px(METRICS.get().side)
}
pub fn transcript() -> f32 {
    METRICS.get().transcript
}
pub fn details() -> Pixels {
    px(METRICS.get().details)
}
pub fn title() -> Pixels {
    px(METRICS.get().title)
}

#[derive(Default)]
pub struct Desktop {
    pub layout: Layout,
    file: Option<PathBuf>,
    save: Option<Task<()>>,
    resize: Option<Resize>,
    workspace: String,
    fade: Option<std::time::Instant>,
}
fn fit((x, y, w, h): Rect, (left, top, width, height): Rect) -> Rect {
    let w = w.clamp(1, width.max(1));
    let h = h.clamp(1, height.max(1));
    (
        x.clamp(left, left + (width - w).max(0)),
        y.clamp(top, top + (height - h).max(0)),
        w,
        h,
    )
}
impl Desktop {
    pub fn load(store: &Store) -> Self {
        let file = store.services.as_ref().map(|s| s.data_dir.join("desktop-layout.json"));
        let mut layout: Layout = file
            .as_ref()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default();
        layout.constrain();
        Self {
            file,
            layout,
            ..Default::default()
        }
    }
    pub fn restore(&self, hwnd: isize) {
        if let Some((x, y, w, h)) = self.layout.bounds.filter(|&(_, _, w, h)| w >= 500 && h >= 320) {
            let area = win::work_area_at(x.saturating_add(w / 2), y.saturating_add(h / 2));
            let (x, y, w, h) = fit((x, y, w, h), area);
            win::set_client_bounds(hwnd, x, y, w, h, false);
        }
        if self.layout.maximized {
            win::maximize(hwnd);
        }
    }
    pub fn changed(&mut self, cx: &mut Context<WorkspaceView>) {
        self.save = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(240)).await;
            let _ = weak.update(cx, |v, _| v.desktop.flush());
        }));
        cx.notify();
    }
    pub fn flush(&self) {
        if let Some(file) = &self.file {
            if let Ok(data) = serde_json::to_vec(&self.layout) {
                if let Err(err) = commit_bird_core::paths::write_file_atomic(file, &data) {
                    eprintln!("Could not save window layout: {err}");
                }
            }
        }
    }
    pub fn bounds(&mut self, window: &Window, cx: &mut Context<WorkspaceView>) {
        if let Some(hwnd) = win::hwnd_of(window).filter(|h| win::visible(*h)) {
            if !window.is_fullscreen() && !win::minimized(hwnd) {
                let bounds = win::client_rect(hwnd);
                if bounds.2 > 0 && bounds.3 > 0 {
                    self.layout.maximized = window.is_maximized();
                    if !self.layout.maximized {
                        self.layout.bounds = Some(bounds);
                    }
                    self.changed(cx);
                }
            }
        }
        cx.notify();
    }
    pub fn cancel_resize(&mut self) {
        if self.resize.take().is_some_and(|r| matches!(r.panel, Panel::Across | Panel::Stacked)) {
            self.flush();
        }
    }
    pub fn measure(&mut self, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) -> f32 {
        let code = &state.workbench.code;
        // The shell may render before access is granted and folders have been restored.
        if !state.access.locked() && (!code.folders.is_empty() || !code.sessions.is_empty()) {
            self.layout.split_sizes.retain(|id, _| code.folder(id).is_some() || code.session(id).is_some());
        }
        let l = &self.layout;
        let w = f32::from(window.viewport_size().width);
        let side = if l.focus || l.folded {
            0.
        } else {
            l.sidebar.min((w - 690.).max(214.))
        };
        METRICS.set(Metrics {
            side,
            transcript: l.transcript,
            title: if window.is_fullscreen() { 0. } else { 32. },
            details: l.details.min((w - side - 580.).max(228.)),
        });
        if self.workspace != state.workbench.active_workspace {
            if !self.workspace.is_empty() && !cx.reduce_motion() {
                self.fade = Some(std::time::Instant::now());
            }
            self.workspace.clone_from(&state.workbench.active_workspace);
        }
        if let Some(start) = self.fade {
            let p = start.elapsed().as_secs_f32() / 0.135;
            if p < 1. && !cx.reduce_motion() {
                window.on_next_frame({
                    let view = cx.weak_entity();
                    move |_, cx| {
                        let _ = view.update(cx, |_, cx| cx.notify());
                    }
                });
                return 1. - 0.32 * (1. - p).powi(3);
            }
            self.fade = None;
        }
        1.
    }
}

#[derive(Clone)]
enum Command {
    Go(Page),
    Display(Rect),
    Project(String, String),
    Session(String, CodeLocation),
    Fold,
    Focus,
    Full,
    Reset,
    Palette,
}
pub(super) fn current(cx: &App) -> Option<Entity<WorkspaceView>> {
    Some(cx.try_global::<AppWindows>()?.workspace.as_ref()?.1.clone())
}
pub(super) fn select_owner(store: &Entity<Store>, owner: &str, cx: &mut App) -> bool {
    let w = &store.read(cx).state.workbench;
    if w.active_workspace == owner { return true; }
    if w.github.work.is_some() || !w.known_owner(owner) {
        store.update(cx, |s,cx| s.notify_user("Project access is unavailable. Check GitHub access and try again.", true, cx));
        return false;
    }
    Store::dispatch(store, Action::Workbench(crate::workbench::WorkbenchAction::SelectWorkspace(owner.to_string())), cx);
    store.read(cx).state.workbench.active_workspace == owner
}

/// Check a row again at activation. Selecting its owner can discard the
/// current board filters and editor state, so resolve drafts before switching.
pub(super) fn prepare_code(
    store: &Entity<Store>,
    owner: &str,
    target: Option<&CodeLocation>,
    cx: &mut App,
) -> bool {
    let Some(view) = current(cx) else { return false };
    let state = &store.read(cx).state;
    if state.work_locked() || state.stealth || state.focus_active() { return false; }
    let w = &state.workbench;
    let destination = (owner == w.active_workspace).then_some(Page::Code);
    if view.read(cx).has_unsaved_edits(destination, cx) {
        store.update(cx, |s,cx| s.notify_user("Save or discard your edits before opening Code.", false, cx));
        return false;
    }
    if !w.known_owner(owner) || target.is_some_and(|location| !location.available(w, owner)) {
        store.update(cx, |s,cx| s.notify_user("This session changed. Reopen its project or ticket.", true, cx));
        return false;
    }
    select_owner(store, owner, cx) &&
        target.is_none_or(|location| location.available(&store.read(cx).state.workbench, owner))
}

/// Reopen the exact session without launching a terminal or falling back to a new plan.
pub(super) fn open_session(store: &Entity<Store>, owner: &str, location: &CodeLocation, cx: &mut App) {
    use crate::workbench::{WorkbenchAction, code::{CodeAction, ProjectSession}};
    if !prepare_code(store, owner, Some(location), cx) { return; }
    let action = match location {
        CodeLocation::Folder(id) => CodeAction::ProjectSession(ProjectSession::Open(id.clone())),
        CodeLocation::Session(id) => {
            let Some(session) = store.read(cx).state.workbench.code.session(id) else { return };
            CodeAction::Choose(session.ticket_id.clone())
        }
        CodeLocation::Plan(ticket) => CodeAction::Choose(ticket.clone()),
        CodeLocation::Overview => return,
    };
    Store::dispatch(store, Action::Workbench(WorkbenchAction::Code(action)), cx);
}

fn execute(command: Command, window: &mut Window, cx: &mut App) {
    let Some(view) = current(cx) else { return };
    let store = view.read(cx).store.clone();
    if store.read(cx).state.work_locked() { return; }
    match command {
        Command::Full => window.toggle_fullscreen(),
        Command::Session(owner, location) => open_session(&store, &owner, &location, cx),
        Command::Project(project, repository) => {
            let Some(owner) = store.read(cx).state.workbench.all_projects.iter()
                .find(|p| p.id == project && p.repositories.iter().any(|r| r.id == repository && r.path.is_some()))
                .map(|p| p.workspace.clone()) else { return };
            if !prepare_code(&store, &owner, None, cx) { return; }
            use crate::workbench::{WorkbenchAction, code::CodeAction};
            Store::dispatch(
                &store,
                Action::Workbench(WorkbenchAction::Code(CodeAction::OpenProject { project, repository })),
                cx,
            );
        }
        Command::Display(area) => {
            if let Some(hwnd) = win::hwnd_of(window) {
                let maximized = window.is_maximized();
                if maximized {
                    win::restore_normal(hwnd);
                }
                let (_, _, width, height) = win::client_rect(hwnd);
                let (x, y, w, h) = fit((area.0 + (area.2 - width) / 2, area.1 + (area.3 - height) / 2, width, height), area);
                win::set_client_bounds(hwnd, x, y, w, h, false);
                if maximized {
                    win::maximize(hwnd);
                }
            }
        }
        Command::Palette => palette(window, cx),
        Command::Go(page) => Store::dispatch(&store, Action::OpenPage(page), cx),
        other => view.update(cx, |v, cx| {
            let l = &mut v.desktop.layout;
            match other {
                Command::Fold => {
                    l.folded = !l.folded && !l.focus;
                    l.focus = false;
                }
                Command::Focus => l.focus = !l.focus,
                Command::Reset => {
                    *l = Layout {
                        bounds: l.bounds,
                        maximized: l.maximized,
                        ..Default::default()
                    }
                }
                _ => return,
            }
            v.desktop.changed(cx);
        }),
    }
}
pub fn key(k: &Keystroke, window: &mut Window, cx: &mut App) -> bool {
    let m = k.modifiers;
    if let Some(forward) = history_shortcut(k, cfg!(target_os = "macos"))
        && !kit::dialog_is_open(cx) && !super::code::TerminalView::has_keyboard(window) {
        navigate(forward, window, cx);
        return true;
    }
    if k.key == "escape" && !m.modified() && !kit::dialog_is_open(cx) && !kit::has_menu(cx)
        && let Some(view) = current(cx)
        && view.update(cx, super::settings::speech_check::escape) {
        return true;
    }
    let cmd = match k.key.as_str() {
        "f11" if !m.modified() => Command::Full,
        "escape"
            if !m.modified()
                && window.is_fullscreen()
                && !kit::dialog_is_open(cx)
                && !cx.global::<AppWindows>().store.read(cx).terminal_has_cursor() =>
        {
            Command::Full
        }
        "k" if !m.alt
            && !m.shift
            && !kit::dialog_is_open(cx)
            && (m.control, m.platform) == (!cfg!(target_os = "macos"), cfg!(target_os = "macos"))
            && (!m.control || !super::code::TerminalView::has_keyboard(window)) =>
        {
            Command::Palette
        }
        "f11" if m.shift && !m.control && !m.alt => Command::Focus,
        _ => return false,
    };
    execute(cmd, window, cx);
    true
}
// Handle only the press, once, at the workspace root. Use the same guarded
// history as the header, including when Settings replaces the normal shell.
pub(super) fn mouse_history(event: &MouseDownEvent, window: &mut Window, cx: &mut App) {
    let Some(forward) = mouse_direction(event.button) else { return };
    cx.stop_propagation();
    if !super::code::TerminalView::has_keyboard(window) && !kit::has_menu(cx) {
        navigate(forward, window, cx);
    }
}

fn mouse_direction(button: MouseButton) -> Option<bool> {
    match button {
        MouseButton::Navigate(direction) => Some(direction == NavigationDirection::Forward),
        _ => None,
    }
}

fn history_shortcut(k: &Keystroke, mac: bool) -> Option<bool> {
    let m = k.modifiers;
    if m.shift || m.control || m.function { return None; }
    match (mac, m.platform, m.alt, k.key.as_str()) {
        (true, true, false, "[") | (false, false, true, "left") => Some(false),
        (true, true, false, "]") | (false, false, true, "right") => Some(true),
        _ => None,
    }
}

pub(crate) fn navigate(forward: bool, window: &mut Window, cx: &mut App) {
    use crate::workbench::{Filter, WorkbenchAction as Work, PullAction};
    use super::shell::history::{List, Position};
    let Some(view) = current(cx) else { return };
    let v = view.read(cx);
    let store = v.store.clone();
    let state = &store.read(cx).state;
    if !v.can_navigate(forward, state) || kit::dialog_is_open(cx) || store.read(cx).recording().is_some() {
        return;
    }

    // Peek first. A failed scope switch or an unsaved edit must not consume
    // even the unavailable visits between here and the intended destination.
    let mut skipped = 0;
    let (next, meeting) = loop {
        let Some(next) = v.shell.visits.candidate(forward, skipped) else {
            if skipped > 0 {
                view.update(cx, |v, cx| {
                    v.shell.visits.discard(forward, skipped);
                    cx.notify();
                });
                store.update(cx, |s, cx| s.notify_user("That destination is no longer available.", false, cx));
            }
            return;
        };
        if v.has_unsaved_edits(Some(next.page), cx) {
            store.update(cx, |s,cx| s.notify_user("Save or discard your edits before navigating.", false, cx));
            return;
        }
        if next.available(&state.workbench) {
            let Some(id) = &next.meeting else { break (next.clone(), None) };
            // A deleted meeting must never route to a stale detail or a
            // different record. Pass the checked data directly to the view.
            if let Some(services) = &store.read(cx).services
                && let Ok(record) = services.history.get(id)
                && record.id == *id {
                break (next.clone(), Some(Box::new(record)));
            }
        }
        skipped += 1;
    };
    if next.owner.as_ref().is_some_and(|owner| !select_owner(&store, owner, cx)) { return; }
    let Some(Position { offset, list }) = view.update(cx, |v,_| {
        v.shell.visits.discard(forward, skipped);
        v.shell.visits.step(forward)
    }) else { return };
    let mut board_position = None;
    match list {
        List::Archive { query, filters } => {
            view.update(cx, |v, cx| {
                // A detail and its results share Page::History. Restore the
                // list with its filters even if the page itself never changes.
                // The edit guard above ran before advancing the visit.
                if meeting.is_none() {
                    super::home::history_opened(v, cx);
                }
                let ps = &mut v.page_state;
                // Cancel any pending debounced search from the view just left.
                ps.search_generation += 1;
                if ps.filters != filters || fields::input_value(&ps.history_search, cx) != query {
                    ps.history_answer = None;
                    ps.history_asked = None;
                    ps.filters = filters;
                    ps.history_search.update(cx, |input, cx| input.set_value(query.clone(), window, cx));
                }
            });
            Store::dispatch(&store, Action::RestoreArchive { query, meeting }, cx);
        }
        List::Board(mut filter, position) => {
            let w = &store.read(cx).state.workbench;
            if let Filter::Project(id) = &filter && w.project(id).is_none() { filter = Filter::All; }
            if filter != w.filter {
                Store::dispatch(&store, Action::Workbench(Work::SetFilter(filter)), cx);
            }
            board_position = Some(position);
            Store::dispatch(&store, Action::OpenPage(next.page), cx);
        }
        List::Pulls(filter) => {
            Store::dispatch(&store, Action::OpenPage(next.page), cx);
            if filter != store.read(cx).state.workbench.pulls.filter {
                Store::dispatch(&store, Action::Workbench(Work::Pull(PullAction::SetFilter(filter))), cx);
            }
            let action = match next.pull {
                Some((repository, number)) => PullAction::Open { repository, number },
                None => PullAction::CloseOpen,
            };
            Store::dispatch(&store, Action::Workbench(Work::Pull(action)), cx);
        }
        List::Code { tab } => {
            if let Some(location) = next.code {
                Store::dispatch(&store, Action::RestoreCode { location, tab }, cx);
            }
        }
        List::None => Store::dispatch(&store, Action::OpenPage(next.page), cx),
    }
    if skipped > 0 {
        store.update(cx, |s, cx| s.notify_user("Skipped a destination that is no longer available.", false, cx));
    }
    // Run after the ordinary page-open handlers reset their list selection.
    window.defer(cx, move |window,cx| view.update(cx, |v,cx| {
        if v.store.read(cx).state.page != next.page { return; }
        if next.page == Page::History {
            v.page_state.saved_answers_open = next.answers;
            // Apply the restored selection even for a matching search and
            // scroll offset. WorkspaceView handles the native page wake.
            window.refresh();
        }
        if let Some(section) = next.section { v.show_section(section, cx); }
        if let Some(id) = next.ticket { super::board::open_ticket(v, &id, window, cx); }
        if let Some(position) = board_position { v.board.restore_position(&position); }
        if next.page == Page::Projects { super::projects::restore(v, next.project, window, cx); }
        v.main_scroll.set_offset(offset);
        cx.notify();
    }));
}

pub fn controls(view: &WorkspaceView, state: &AppState, window: &Window) -> Div {
    let layout = &view.desktop.layout;
    let full = window.is_fullscreen();
    let button = |id: &'static str, icon, name: &'static str, cmd: Command| {
        kit::icon_button(id, icon, name)
            .size(28., 16.)
            .probe(id)
            .on_click(move |_, w, cx| execute(cmd.clone(), w, cx))
    };
    div()
        .flex()
        .items_center()
        .gap(px(2.))
        .child(kit::icon_button("history-back", icons::BACK, "Back")
            .size(28., 16.).probe("historyBack").disabled(!view.can_navigate(false, state))
            .line(if cfg!(target_os = "macos") { "Command + [" } else { "Alt + Left" })
            .on_click(|_, window, cx| navigate(false, window, cx)))
        .child(kit::icon_button("history-forward", gpui_kit::assets::IconName::ArrowRight, "Forward")
            .size(28., 16.).probe("historyForward").disabled(!view.can_navigate(true, state))
            .line(if cfg!(target_os = "macos") { "Command + ]" } else { "Alt + Right" })
            .on_click(|_, window, cx| navigate(true, window, cx)))
        .child(
            button(
                "toggleSidebar",
                icons::SIDE,
                if layout.folded || layout.focus {
                    "Show sidebar"
                } else {
                    "Collapse sidebar"
                },
                Command::Fold,
            )
            .on(!layout.folded && !layout.focus),
        )
        .child(button("commands", icons::SEARCH, if cfg!(target_os = "macos") { "Commands · Cmd+K" } else { "Commands · Ctrl+K" }, Command::Palette))
        .child(
            button(
                "focusView",
                icons::FOCUS,
                if layout.focus {
                    "Leave focus view · Shift+F11"
                } else {
                    "Focus view · Shift+F11"
                },
                Command::Focus,
            )
            .on(layout.focus),
        )
        .child(button(
            "fullscreen",
            if full { icons::SHRINK } else { icons::EXPAND },
            if full { "Exit fullscreen · F11" } else { "Fullscreen · F11" },
            Command::Full,
        ))
}
fn palette(window: &mut Window, cx: &mut App) {
    if kit::dialog_is_open(cx) {
        return;
    }
    let Some(view) = current(cx) else { return };
    let input = fields::new_input("", "Find a page, project, session or display…", false, window, cx);
    let displays = commit_bird_platform::screen::displays().unwrap_or_default();
    let chosen = std::rc::Rc::new(Cell::new(0usize));
    let at = chosen.clone();
    cx.subscribe(&input, move |_, e: &gpui_kit::component::input::InputEvent, cx| {
        if matches!(e, gpui_kit::component::input::InputEvent::Change) {
            at.set(0);
            cx.notify(view.entity_id());
        }
    })
    .detach();
    kit::open_dialog("commands", window, cx, move |window, cx| {
        let Some(v) = current(cx) else {
            return kit::dialog("Commands").done("Close");
        };
        let view = v.read(cx);
        let state = &view.store.read(cx).state;
        let mut commands = vec![
            ("Toggle fullscreen      F11".to_string(), Command::Full),
            ("Toggle focus view      Shift+F11".into(), Command::Focus),
            ("Toggle sidebar".into(), Command::Fold),
            ("Reset panel layout".into(), Command::Reset),
        ];
        if !window.is_fullscreen() && displays.len() > 1 {
            for d in &displays {
                let a = &d.work_area;
                commands.push((
                    format!(
                        "Move to display {} · {} × {}{}",
                        d.index + 1,
                        d.bounds.width,
                        d.bounds.height,
                        if d.is_primary { " · Primary" } else { "" }
                    ),
                    Command::Display((a.x, a.y, a.width, a.height)),
                ));
            }
        }
        if !view.onboarding.showing(state) {
            for page in [
                Page::Meeting,
                Page::Transcript,
                Page::History,
                Page::Context,
                Page::Modes,
                Page::Settings,
                Page::Code,
                Page::Projects,
                Page::Board,
                Page::Pulls,
            ] {
                if state.focus_active() && matches!(page, Page::Code | Page::Projects | Page::Board | Page::Pulls) {
                    continue;
                }
                commands.push((page.title().to_string(), Command::Go(page)));
            }
            if !state.focus_active() {
                for p in state.workbench.all_projects.iter() {
                    let name = state.workbench.project_label(p);
                    for r in p.repositories.iter().filter(|r| r.path.is_some()) {
                        let label = if p.repositories.len() > 1 {
                            format!("{} / {}", name, r.name)
                        } else {
                            name.clone()
                        };
                        commands.push((format!("Open in Code · {label}"), Command::Project(p.id.clone(), r.id.clone())));
                    }
                }
                let w = &state.workbench;
                for f in w.code.folders.iter().filter(|f| w.known_owner(&f.workspace)) {
                    if let Some(p) = f.linked_project(&w.all_projects) {
                        let name = w.project_label(p);
                        let repo = p.repositories.iter().find(|r| p.repositories.len() > 1 && r.id == f.repository);
                        let label = repo.map(|r| format!("{} / {}", name, r.name)).unwrap_or(name);
                        commands.push((format!("Session · {label} · {}", f.name),
                            Command::Session(f.workspace.clone(), CodeLocation::Folder(f.id.clone()))));
                    }
                }
                for session in w.code.sessions.iter().filter(|s| !s.closed && w.known_owner(&s.workspace)) {
                    if let Some(ticket) = w.session_ticket(session) {
                        commands.push((format!("Session · {}", session.label(ticket)),
                            Command::Session(session.workspace.clone(), CodeLocation::Session(session.id.clone()))));
                    }
                }
            }
        }
        let q = fields::input_value(&input, cx).trim().to_lowercase();
        commands.retain(|(name, _)| name.to_lowercase().contains(&q));
        let n = commands.len();
        let index = chosen.get().min(n.saturating_sub(1));
        let run = |command: Command, w: &mut Window, cx: &mut App| {
            kit::close_dialog("commands", w, cx);
            execute(command, w, cx);
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(kit::search_field(&input))
            .when(n == 0, |d| d.child(kit::help("No matching commands")));
        for (i, (label, cmd)) in commands.iter().enumerate().skip(index.saturating_sub(6)).take(8) {
            let cmd = cmd.clone();
            body = body.child(
                kit::row(("cmd", i), label.clone())
                    .probe(format!("command{i}"))
                    .selected(i == index)
                    .on_press(move |w, cx| run(cmd.clone(), w, cx)),
            );
        }
        if n > 8 {
            body = body.child(kit::small(format!("{} of {n}   ·   ↑ ↓ to move   ·   Enter to open", index + 1)));
        }
        let chosen = chosen.clone();
        let body = body.on_key_down(move |event, window, cx| {
            if n == 0 {
                return;
            }
            match event.keystroke.key.as_str() {
                "down" => chosen.set((index + 1) % n),
                "up" => chosen.set((index + n - 1) % n),
                "enter" => run(commands[index].1.clone(), window, cx),
                _ => return,
            }
            cx.stop_propagation();
            window.refresh();
        });
        kit::dialog("Commands")
            .focus_first(input.read(cx).focus_handle(cx))
            .body(body)
            .done("Close")
    });
}

#[derive(Clone, Copy, PartialEq)]
pub enum Panel {
    Navigation,
    Details,
    Across,
    Stacked,
    Transcript,
}
/// A divider is a pointer gesture, independent of GPUI drag-and-drop. The OS may
/// release capture without a mouse-up (for example when switching applications).
struct Resize {
    panel: Panel,
    origin: Point<Pixels>,
    start: f32,
    session: Option<String>,
}
pub fn handle(panel: Panel, cx: &Context<WorkspaceView>) -> impl IntoElement + use<> {
    let v = cx.entity();
    let stack = panel == Panel::Stacked;
    div()
        .flex_none()
        .occlude()
        .relative()
        .child(crate::ui::probe::probe(format!("divider{}", panel as usize)))
        .id(("panel-resize", panel as usize))
        .map(|d| {
            if stack {
                d.w_full().h(px(6.)).cursor(CursorStyle::ResizeUpDown)
            } else {
                d.h_full().w(px(6.)).cursor(CursorStyle::ResizeLeftRight)
            }
        })
        .hover(|d| d.bg(t::brand()))
        .on_mouse_down(MouseButton::Left, move |event, _, cx| {
            v.update(cx, |v, cx| {
                let code = &v.store.read(cx).state.workbench.code;
                let session = code.active.as_ref().and_then(|id| code.tab(id)).map(|t| t.session.clone());
                let start = match panel {
                    Panel::Navigation => f32::from(side()),
                    Panel::Details => f32::from(details()),
                    Panel::Transcript => transcript(),
                    Panel::Across | Panel::Stacked => {
                        let Some(id) = &session else { return };
                        v.desktop.layout.split_size(id, stack)
                    }
                };
                v.desktop.resize = Some(Resize {
                    panel,
                    origin: event.position,
                    start,
                    session,
                });
            });
            cx.stop_propagation();
        })
}

/// Capture the pointer across the window even when it travels faster than the handle.
pub fn resize_listeners(view: Entity<WorkspaceView>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let moving = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || moving.read(cx).desktop.resize.is_none() {
                    return;
                }
                moving.update(cx, |v, cx| {
                    let d = &mut v.desktop;
                    if event.pressed_button != Some(MouseButton::Left) || kit::dialog_is_open(cx) {
                        d.cancel_resize();
                        return;
                    }
                    let Some(r) = &d.resize else { return };
                    let dx = f32::from(event.position.x - r.origin.x);
                    let dy = f32::from(event.position.y - r.origin.y);
                    let width = f32::from(window.viewport_size().width - nav()).max(1.);
                    let height = f32::from(window.viewport_size().height).max(1.);
                    let l = &mut d.layout;
                    match r.panel {
                        Panel::Navigation => l.sidebar = r.start + dx,
                        Panel::Details => l.details = r.start - dx,
                        Panel::Transcript => l.transcript = r.start + dx / width,
                        Panel::Across | Panel::Stacked => {
                            let Some(id) = &r.session else { return };
                            let pair = l.split_sizes.entry(id.clone()).or_insert([l.horizontal, l.vertical]);
                            let stack = r.panel == Panel::Stacked;
                            pair[stack as usize] = (r.start + if stack { dy / height } else { dx / width }).clamp(0.2, 0.8);
                        }
                    }
                    l.constrain();
                    d.changed(cx);
                    cx.stop_propagation();
                });
            });
            let up = view.clone();
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && up.read(cx).desktop.resize.is_some() {
                    up.update(cx, |v, _| v.desktop.cancel_resize());
                }
            });
            let down = view.clone();
            window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && down.read(cx).desktop.resize.is_some() {
                    down.update(cx, |v, _| v.desktop.cancel_resize());
                }
            });
        },
    )
    .absolute()
    .size_0()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn only_side_buttons_follow_history() {
        assert_eq!(mouse_direction(MouseButton::Navigate(NavigationDirection::Back)), Some(false));
        assert_eq!(mouse_direction(MouseButton::Navigate(NavigationDirection::Forward)), Some(true));
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            assert_eq!(mouse_direction(button), None);
        }
    }

    #[test]
    fn history_shortcuts_respect_platform_and_editing_keys() {
        for (keys, mac, direction) in [
            ("alt-left", false, Some(false)), ("alt-right", false, Some(true)),
            ("cmd-[", true, Some(false)), ("cmd-]", true, Some(true)),
            ("alt-left", true, None), ("cmd-[", false, None),
            ("ctrl-left", false, None), ("alt-shift-left", false, None),
            ("cmd-shift-]", true, None), ("right", false, None),
        ] {
            assert_eq!(history_shortcut(&Keystroke::parse(keys).unwrap(), mac), direction, "{keys}");
        }
    }

    #[test]
    fn layout_loads_old_values_and_limits_bad_sizes() {
        let mut l: Layout = serde_json::from_str(r#"{"sidebar":9999,"horizontal":-1}"#).unwrap();
        l.constrain();
        assert_eq!((l.sidebar, l.horizontal, l.vertical, l.transcript), (380., 0.2, 0.5, 0.4));
    }
    #[test]
    fn unplugged_or_negative_monitor() {
        assert_eq!(fit((2000, 40, 1200, 800), (-1280, 0, 1280, 720)), (-1200, 0, 1200, 720));
        assert_eq!(fit((-1800, 25, 980, 640), (-1920, 0, 1920, 1080)), (-1800, 25, 980, 640));
    }
}
