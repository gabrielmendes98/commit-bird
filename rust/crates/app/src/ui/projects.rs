//! The Projects page, and the folders of the settings page. A project is a card like an
//! app among the integrations of a server: its picture and name in a band, and below it, while it
//! is open, its repositories, what adds more of them, and the repository its board is shared in.
use std::collections::BTreeSet;
use std::path::PathBuf;

use commit_bird_core::text::{js_len, js_trim};
use commit_bird_core::workbench::tickets::{DESCRIPTION_MAX, TITLE_MAX};
use commit_bird_core::workbench::{FoundRepository, Project, Readiness, Repository, WorkbenchSettings, Workspace, PERSONAL_WORKSPACE};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::github::{BoardCheck, board_text};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields;
use crate::ui::kit::{self, MenuEntry, Tone, icons};
use crate::ui::repositories;
use crate::ui::shell::{Frame, page_header};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::code::CodeAction;
use crate::workbench::{Filter, ProjectSource, WorkbenchAction, WorkbenchState, board_address, one_line};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Folder,
    Github,
}

/// Which card is open.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Open {
    /// The first project, if there is one.
    First,
    Project(String),
    /// The person closed the one that was open.
    Closed,
}

/// What the dialog with the name is for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Naming {
    From(Origin),
    New,
    Rename(String),
}

pub struct ProjectsView {
    workspace: String,
    open: Open,
    naming: Option<Naming>,
    // Keep the login shown when the dialog opened, including owners that
    // have no projects yet. An ID alone cannot detect a changed login.
    owners: Vec<Workspace>,
    owner: fields::SelectBox,
    name: Entity<InputState>,
    folder: Entity<InputState>,
    remote: Entity<InputState>,
    add_origin: Option<Origin>,
    add_expanded: Option<bool>,
    ticket_project: Option<String>,
    ticket_title: Entity<InputState>,
    ticket_description: Entity<TextareaState>,
    editing_board: bool,
    picker: u64,
    address: Entity<InputState>,
    /// The GitHub repository of the shared board, as typed.
    board: Entity<InputState>,
    /// What `board` showed when it was last filled from the stored project.
    board_loaded: Option<String>,
    /// The dialog with the repositories found on this PC is open.
    finding: bool,
    /// Search results ticked to be added, by folder.
    picked: BTreeSet<PathBuf>,
    found_scroll: ScrollHandle,
}

impl ProjectsView {
    pub fn new(state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        let first = state.workbench.projects.first();
        Self {
            workspace: state.workbench.active_workspace.clone(),
            open: Open::First,
            naming: None,
            owners: Vec::new(),
            owner: fields::new_select(Vec::new(), "", window, cx),
            name: fields::new_input("", "Project name", false, window, cx),
            folder: fields::new_input("", "Choose a folder or paste its path", false, window, cx),
            remote: fields::new_input("", "https://github.com/example/checkout", false, window, cx),
            add_origin: None,
            add_expanded: None,
            ticket_project: None,
            ticket_title: fields::new_input("", "What needs doing?", false, window, cx),
            ticket_description: fields::new_textarea("", "Add details or acceptance criteria", window, cx),
            editing_board: false,
            picker: 0,
            address: fields::new_input("", "Paste a GitHub repository link", false, window, cx),
            board: fields::new_input(first.and_then(|p| p.board_repository.as_deref()).unwrap_or(""), "Paste a GitHub repository link", false, window, cx),
            board_loaded: first.and_then(|p| p.board_repository.clone()),
            finding: false,
            picked: BTreeSet::new(),
            found_scroll: ScrollHandle::new(),
        }
    }

    pub fn subscriptions(&self, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Vec<Subscription> {
        // Add, Save and the button of the dialog follow what is typed.
        let redraw = |input: &Entity<InputState>, window: &mut Window, cx: &mut Context<WorkspaceView>| {
            cx.subscribe_in(input, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
        };
        vec![
            redraw(&self.name, window, cx),
            cx.subscribe_in(&self.owner, window, |_, _, _: &fields::Picked, _, cx| cx.notify()),
            redraw(&self.ticket_title, window, cx),
            cx.subscribe_in(&self.ticket_description, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) { cx.notify(); }
            }),
            fields::on_enter(&self.ticket_title, window, cx, |v, _, cx| create_ticket(v, cx)),
            redraw(&self.folder, window, cx),
            redraw(&self.remote, window, cx),
            fields::on_enter(&self.folder, window, cx, |this, _, cx| save_name(this, cx)),
            fields::on_enter(&self.remote, window, cx, |this, _, cx| save_name(this, cx)),
            redraw(&self.address, window, cx),
            redraw(&self.board, window, cx),
            fields::on_enter(&self.name, window, cx, |this, _, cx| save_name(this, cx)),
            fields::on_enter(&self.address, window, cx, |this, _, cx| add_address(this, cx)),
            fields::on_enter(&self.board, window, cx, |this, _, cx| save_board(this, cx)),
        ]
    }
}

fn send(store: &Entity<Store>, action: WorkbenchAction, cx: &mut App) {
    Store::dispatch(store, Action::Workbench(action), cx);
}

fn act(store: &Entity<Store>, action: WorkbenchAction) -> kit::Click {
    let store = store.clone();
    Box::new(move |_, _, cx| send(&store, action.clone(), cx))
}

fn shown<'a>(open: &Open, w: &'a WorkbenchState) -> Option<&'a Project> {
    match open {
        Open::Closed => None,
        Open::First => w.projects.first(),
        Open::Project(id) => w.project(id).or(w.projects.first()),
    }
}

pub(super) fn selected(view: &WorkspaceView, state: &WorkbenchState) -> Option<String> {
    shown(&view.projects.open, state).map(|p| p.id.clone())
}

pub(super) fn restore(v: &mut WorkspaceView, id: Option<String>, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    open(v, id.map(Open::Project).unwrap_or(Open::Closed), window, cx);
}

fn current(v: &WorkspaceView, cx: &App) -> Option<Project> {
    shown(&v.projects.open, &v.store.read(cx).state.workbench).cloned()
}

fn open(v: &mut WorkspaceView, next: Open, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    v.projects.open = next;
    v.projects.add_expanded = None;
    v.projects.add_origin = None;
    v.projects.editing_board = false;
    v.projects.finding = false;
    v.projects.picker += 1;
    v.projects.picked.clear();
    v.projects.address.update(cx, |i, cx| i.set_value("", window, cx));
    fill_board(v, true, window, cx);
    cx.notify();
}

/// Shows the stored board repository. A change of the stored value replaces what was typed;
/// `force` (another project was opened) always does.
fn fill_board(v: &mut WorkspaceView, force: bool, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let stored = current(v, cx).and_then(|p| p.board_repository);
    if force || stored != v.projects.board_loaded {
        v.projects.editing_board = false;
        let text = stored.clone().unwrap_or_default();
        v.projects.board.update(cx, |i, cx| i.set_value(text, window, cx));
        v.projects.board_loaded = stored;
    }
}

/// Whether the field holds something other than the stored board repository.
fn board_changed(v: &ProjectsView, project: &Project, cx: &App) -> bool {
    board_address(&fields::input_value(&v.board, cx)) != project.board_repository
}

/// Restoring a project refills its repository fields. Protect edits to them.
pub(super) fn unsaved(v: &WorkspaceView, cx: &App) -> bool {
    let projects = &v.projects;
    (projects.editing_board && current(v, cx).is_some_and(|p| board_changed(projects, &p, cx)))
        || !fields::input_value(&projects.address, cx).trim().is_empty()
        || (projects.finding && !projects.picked.is_empty())
}

fn save_board(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    if !v.projects.editing_board { return; }
    let Some(project) = current(v, cx).filter(|p| board_changed(&v.projects, p, cx)) else { return };
    let repository = board_address(&fields::input_value(&v.projects.board, cx));
    send(&v.store, WorkbenchAction::SetBoardRepository { project: project.id, repository }, cx);
}

/// Follows a change of the stored projects.
pub fn reload(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let w = v.store.read(cx).state.workbench.clone();
    if v.projects.workspace != w.active_workspace {
        v.projects.workspace = w.active_workspace;
        if v.projects.ticket_project.is_some() { ticket_created(v, window, cx); }
        v.projects.naming = None;
        open(v, Open::First, window, cx);
        return;
    }
    // Renamed, or gone: the dialog is done. A refused name stays to be corrected.
    let named = match &v.projects.naming {
        Some(Naming::Rename(id)) => w.project(id).is_none_or(|p| p.name == fields::input_value(&v.projects.name, cx).trim()),
        _ => false,
    };
    if named {
        v.projects.naming = None;
    }
    let missing = matches!(&v.projects.open, Open::Project(id) if w.project(id).is_none());
    if missing {
        open(v, Open::First, window, cx);
    } else {
        // An added address is done with; a refused one stays to be corrected.
        let typed = fields::input_value(&v.projects.address, cx);
        let added = matches!(ProjectSource::github(&typed), Some(ProjectSource::Github(ref full))
            if current(v, cx).is_some_and(|p| p.repositories.last().and_then(|r| r.github.as_ref()).is_some_and(|g| full.eq_ignore_ascii_case(g))));
        if added {
            v.projects.address.update(cx, |i, cx| i.set_value("", window, cx));
        }
        // What was added is no longer to be picked.
        if let Some(project) = current(v, cx) {
            v.projects.picked.retain(|path| !project.repositories.iter().any(|r| r.path.as_ref() == Some(path)));
        }
        fill_board(v, false, window, cx);
    }
    cx.notify();
}

pub fn project_created(v: &mut WorkspaceView, id: &str, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    reload(v, window, cx);
    v.projects.naming = None;
    for input in [&v.projects.remote, &v.projects.folder] {
        input.update(cx, |i, cx| i.set_value("", window, cx));
    }
    if v.store.read(cx).state.workbench.project(id).is_some() {
        open(v, Open::Project(id.to_string()), window, cx);
    }
}

fn selected_owner(v: &WorkspaceView, cx: &App) -> Option<Workspace> {
    let id = fields::select_value(&v.projects.owner, cx);
    let selected = v.projects.owners.iter().find(|o| o.id == id)?;
    v.store.read(cx).state.workbench.project_owner(&id).filter(|current| current == selected)
}

/// What the dialog with the name would store: nothing for an empty or unchanged name.
fn name_to_save(v: &WorkspaceView, cx: &App) -> Option<WorkbenchAction> {
    let name = fields::input_value(&v.projects.name, cx);
    let create = |source: ProjectSource| {
        let owner = selected_owner(v, cx)?;
        source.accepts(&owner).then_some(WorkbenchAction::CreateFrom { owner, source })
    };
    match v.projects.naming.clone()? {
        Naming::From(origin) => create(selected_source(&v.projects, origin, cx)?),
        _ if name.trim().is_empty() => None,
        Naming::New => create(ProjectSource::Empty(name)),
        Naming::Rename(id) => {
            let same = v.store.read(cx).state.workbench.project(&id).is_none_or(|p| p.name == name.trim());
            (!same).then_some(WorkbenchAction::RenameProject { id, name })
        }
    }
}

fn save_name(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    if let Some(action) = name_to_save(v, cx) {
        if let WorkbenchAction::CreateFrom { owner, .. } = &action {
            let w = &v.store.read(cx).state.workbench;
            let switching = owner.id != w.active_workspace;
            if switching && w.github.work.is_some() {
                v.store.update(cx, |s, cx| s.notify_user("Wait for GitHub to finish before changing accounts.", false, cx));
                return;
            }
            if unsaved(v, cx) || (switching && v.has_unsaved_edits(None, cx)) {
                v.store.update(cx, |s, cx| s.notify_user("Save or discard your edits before creating a project.", false, cx));
                return;
            }
        }
        send(&v.store, action, cx);
    }
}

fn add_address(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let address = fields::input_value(&v.projects.address, cx);
    let Some(project) = current(v, cx).filter(|_| !address.trim().is_empty()) else { return };
    send(&v.store, WorkbenchAction::AddAddress { project: project.id, address }, cx);
}

/// Opens the dialog with the name.
fn name(v: &mut WorkspaceView, naming: Naming, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    v.projects.picker += 1;
    for value in [&v.projects.folder, &v.projects.remote] {
        value.update(cx, |i, cx| i.set_value("", window, cx));
    }
    let text = match &naming {
        Naming::New | Naming::From(_) => String::new(),
        Naming::Rename(id) => v.store.read(cx).state.workbench.project(id).map(|p| one_line(&p.name)).unwrap_or_default(),
    };
    v.projects.name.update(cx, |i, cx| i.set_value(text, window, cx));
    v.projects.naming = Some(naming);
    cx.notify();
}

/// Choosing an owner here does not change the board until the project is saved.
pub fn new_project(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let w = &v.store.read(cx).state.workbench;
    let local = w.is_personal();
    let active = if local { PERSONAL_WORKSPACE.to_string() } else { w.active_workspace.clone() };
    let mut owners = vec![Workspace::personal()];
    owners.extend(w.workspaces.iter().filter(|o| o.id != PERSONAL_WORKSPACE).filter_map(|o| w.project_owner(&o.id)));
    let options = owners.iter().map(|o| fields::Opt::new(o.id.clone(), w.project_owner_label(&o.id))).collect();
    v.projects.owners = owners;
    fields::set_select(&v.projects.owner, Some(options), &active, window, cx);
    name(v, Naming::From(if local { Origin::Folder } else { Origin::Github }), window, cx);
}

fn selected_source(p: &ProjectsView, origin: Origin, cx: &App) -> Option<ProjectSource> {
    match origin {
        Origin::Folder => ProjectSource::local(&fields::input_value(&p.folder, cx)),
        Origin::Github => ProjectSource::github(&fields::input_value(&p.remote, cx)),
    }
}

fn source_tabs(view: &Entity<WorkspaceView>, active: Origin, creating: bool) -> Div {
    let tabs = [(Origin::Folder, "Local folder", icons::PROJECTS, "Local"), (Origin::Github, "GitHub", icons::GITHUB, "Github")];
    div().flex().gap(px(6.)).children(tabs.into_iter().map(|(origin, label, icon, key)| {
        let view = view.clone();
        let id = format!("{}Source{key}", if creating { "project" } else { "add" });
        kit::tab(SharedString::from(id.clone()), label).icon(icon).selected(active == origin).probe(id).on_press(move |window, cx| {
            if active == origin { return; }
            view.update(cx, |v, cx| {
                if creating {
                    name(v, Naming::From(origin), window, cx);
                    let field = if origin == Origin::Folder { &v.projects.folder } else { &v.projects.remote };
                    field.update(cx, |i, cx| i.focus(window, cx));
                } else {
                    v.projects.add_origin = Some(origin);
                    v.projects.address.update(cx, |i, cx| i.set_value("", window, cx));
                    v.projects.finding = false;
                    v.projects.picked.clear();
                    cx.notify();
                }
            });
        })
    }))
}

fn browse(view: Entity<WorkspaceView>, cx: &mut App) {
    let Some(window) = cx.active_window() else { return };
    let token = view.read(cx).projects.picker;
    let Some(access) = view.read(cx).store.read(cx).device_action() else { return };
    let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Use this folder".into()) });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = rx.await else { return };
        let Some(path) = paths.first() else { return };
        let _ = window.update(cx, |_, window, cx| view.update(cx, |v, cx| {
            if access.is_cancelled() || v.projects.picker != token || v.projects.naming != Some(Naming::From(Origin::Folder)) { return; }
            v.projects.folder.update(cx, |i, cx| i.set_value(path.display().to_string(), window, cx));
            cx.notify();
        }));
    }).detach();
}

// ---------- page ----------

pub fn projects(view: &mut WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let w = &state.workbench;
    let entity = cx.entity();
    name_dialog(view, window, cx);
    found_dialog(view, state, window, cx);
    repositories::list_dialog(state, window, cx);
    let create = |id: &'static str| {
        let e = entity.clone();
        kit::button(id, "New project").primary().probe("newProject").on_click(move |_, window, cx| e.update(cx, |v, cx| new_project(v, window, cx)))
    };
    if w.all_projects.is_empty() {
        let text = "Choose a local folder to start coding, or connect a GitHub repository. Tickets are optional.";
        let height = crate::ui::shell::body_height(window, state);
        return Frame::new(page_header(Page::Projects), kit::empty_page(icons::PROJECTS, "Create your first project", text, vec![create("first-project").icon(icons::ADD)]).min_h(height));
    }
    let open = shown(&view.projects.open, w).map(|p| p.id.clone());
    let mut cards = Vec::with_capacity(w.projects.len());
    for project in w.all_projects.iter() {
        // A saved project must resolve to its original account before any
        // repository action is offered. Never fall back to Personal.
        let Some(owner) = w.project_owner(&project.workspace) else {
            cards.push(kit::card().child(kit::banner(Tone::Warn, format!(
                "{} · Account unavailable. Reconnect the GitHub account in Settings.", one_line(&project.name)
            ))));
            continue;
        };
        if project.workspace != w.active_workspace {
            let id = project.id.clone();
            let store = view.store.clone();
            let target = entity.clone();
            cards.push(kit::card().child(kit::button(SharedString::from(format!("open-project-{id}")), w.project_card_label(project))
                .icon(icons::PROJECTS).full().probe(format!("openProject-{id}")).disabled(w.github.work.is_some())
                .on_click(move |_, window, cx| {
                    if target.read(cx).has_unsaved_edits(None, cx) {
                        store.update(cx, |s, cx| s.notify_user("Save or discard your edits before switching projects.", false, cx));
                        return;
                    }
                    if !store.read(cx).state.workbench.can_reopen_project(&id, &owner) {
                        store.update(cx, |s, cx| s.notify_user("This project or its GitHub account changed. Reopen Projects.", true, cx));
                        return;
                    }
                    if !super::desktop::select_owner(&store, &owner.id, cx) { return; }
                    let current = &store.read(cx).state.workbench;
                    if current.project(&id).is_some() && current.can_reopen_project(&id, &owner) {
                        target.update(cx, |v, cx| { reload(v, window, cx); restore(v, Some(id.clone()), window, cx); });
                    }
                })));
            continue;
        }
        let on = open.as_deref() == Some(project.id.as_str());
        let body = on.then(|| project_body(view, project, state, &entity, cx));
        cards.push(
            kit::card()
                .p_0()
                .border_color(if on { t::wash_border(t::brand()) } else { t::border() })
                .child(project_band(view, project, on, state, &entity, window, cx))
                .children(body),
        );
    }
    Frame::new(page_header(Page::Projects).tool(create("new-project").icon(icons::ADD)), div().max_w(t::SETTINGS).mx_auto().flex().flex_col().gap(px(16.)).children(cards))
}

fn count_of(n: usize) -> String {
    if n == 1 { "1 repository".into() } else { format!("{n} repositories") }
}

/// The upper part of a card: picture, name, what is in it, and its menu. A press opens the card.
fn project_band(view: &WorkspaceView, project: &Project, on: bool, state: &AppState, entity: &Entity<WorkspaceView>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let id = ElementId::from(SharedString::from(format!("project-{}", project.id)));
    let focus = kit::focus_of(&id, window, cx);
    let ringed = kit::rings(&focus, kit::Look::Rest, window);
    let total = project.repositories.len();
    let mut ready = 0;
    let mut plain = 0;
    let mut checking = false;
    for repo in &project.repositories {
        match state.workbench.repository_status(repo) {
            Some(Readiness::Ready) => ready += 1,
            Some(Readiness::NotGit) => plain += 1,
            Some(Readiness::NotOnThisPc) => {}
            None => checking = true,
        }
    }
    let line = match (total, plain) {
        (0, _) => "Add a repository to get started".into(),
        (1, 1) => "Local folder".into(),
        (_, 0) => count_of(total),
        _ => format!("{total} project folders"),
    };
    let toggle = {
        let (e, id) = (entity.clone(), project.id.clone());
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            if unsaved(e.read(cx), cx) {
                let store = e.read(cx).store.clone();
                store.update(cx, |s, cx| s.notify_user("Save or discard your edits before closing this project.", false, cx));
                return;
            }
            let next = if on { Open::Closed } else { Open::Project(id.clone()) };
            e.update(cx, |v, cx| open(v, next, window, cx))
        }
    };
    let (e, store, id_of_menu, stealth) = (entity.clone(), view.store.clone(), project.id.clone(), state.stealth);
    let menu = move |_: &mut Window, _: &mut App| -> Vec<MenuEntry> {
        let (e, rename) = (e.clone(), id_of_menu.clone());
        let (store, gone) = (store.clone(), id_of_menu.clone());
        let remove = kit::confirm("Remove this project? Its folders and its tickets stay.", move |cx| send(&store, WorkbenchAction::RemoveProject(gone.clone()), cx));
        vec![
            kit::menu_row("Rename").probe("projectRename").icon(icons::EDIT).on_pick(move |window, cx| e.update(cx, |v, cx| name(v, Naming::Rename(rename.clone()), window, cx))).into(),
            kit::menu_separator(),
            kit::menu_row("Remove project").probe("projectRemove").icon(icons::DELETE).danger().blocked(stealth.then_some("Not while stealth mode is on.")).on_pick(move |window, cx| remove(&ClickEvent::default(), window, cx)).into(),
        ]
    };
    div()
        .id(id)
        .relative()
        .min_h(px(72.))
        .px(px(16.))
        // The card cuts nothing off at its round corners.
        .rounded_t(t::RADIUS_8)
        .when(!on, |d| d.rounded_b(t::RADIUS_8))
        .flex()
        .items_center()
        .gap(px(12.))
        .bg(if on { t::wash(t::brand()) } else { t::toast() })
        .cursor_pointer()
        .track_focus(&focus)
        .hover(|s| s.bg(t::menu()))
        .on_click(toggle)
        .when(on, |d| d.relative().child(crate::ui::probe::probe(format!("projectReady-{}", project.id))))
        .child(kit::avatar(one_line(&project.name), 40.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().cut().type_body().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(state.workbench.project_card_label(project)))
                .child(kit::help(line).cut()),
        )
        .when(total > 0, |d| {
            if checking {
                d.child(ready_badge(None))
            } else if plain == total {
                d.child(ready_badge(Some(Readiness::NotGit)))
            } else {
                let (icon, tone) = if ready < total { (icons::PROJECTS, Tone::Plain) } else { (icons::CHECK, Tone::Good) };
                d.child(kit::icon_tag(icon, format!("{ready} of {total} ready"), tone))
            }
        })
        .child(
            div()
                .flex_none()
                .flex()
                .gap(px(4.))
                .child(
                    div()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(kit::icon_button(SharedString::from(format!("project-more-{}", project.id)), icons::MORE, "More").probe(format!("projectMore{}", project.name)).menu(menu)),
                )
                // As wide as a button, so that it stands over the ones in the rows below.
                .child(div().size(t::BUTTON).flex().items_center().justify_center().child(kit::icon(if on { icons::DOWN } else { icons::RIGHT }, 20.).text_color(t::help()))),
        )
        .when(ringed, |d| d.child(kit::ring(t::RADIUS_8, true)))
}

fn ready_badge(ready: Option<Readiness>) -> Div {
    match ready {
        Some(Readiness::Ready) => kit::icon_tag(icons::CHECK, "Ready", Tone::Good),
        Some(Readiness::NotGit) => kit::icon_tag(icons::PROJECTS, "No Git repository", Tone::Plain),
        Some(Readiness::NotOnThisPc) => kit::icon_tag(icons::WARNING, "Not on this PC", Tone::Warn),
        None => kit::tag("Checking", Tone::Plain),
    }
}

/// Where a repository is: its address on GitHub, and its folder here. The tooltip has all of it.
fn repository_about(r: &Repository) -> Stateful<Div> {
    let path = r.path.as_ref().map(|p| p.display().to_string());
    let places: Vec<String> = [r.github.clone(), path].into_iter().flatten().collect();
    let id = SharedString::from(format!("repo-about-{}", r.id));
    let tip = places.iter().skip(1).fold(kit::Tip::new(places.first().cloned().unwrap_or_default()), |tip, folder| tip.line(folder.clone()));
    let line = div().id(id.clone()).child(kit::small(places.join(", ")).cut());
    if places.is_empty() { line } else { kit::with_tip(line, id, tip) }
}

fn repository_row(project: &Project, r: &Repository, ready: Option<Readiness>, store: &Entity<Store>) -> Div {
    let menu = {
        let (store, project, repository) = (store.clone(), project.id.clone(), r.id.clone());
        move |_: &mut Window, _: &mut App| -> Vec<MenuEntry> {
            let (store, project, repository) = (store.clone(), project.clone(), repository.clone());
            let remove = kit::confirm("Remove this repository from the project? Its folder and its tickets stay.", move |cx| send(&store, WorkbenchAction::RemoveRepository { project: project.clone(), repository: repository.clone() }, cx));
            vec![kit::menu_row("Remove from the project").probe("repoRemove").icon(icons::CLOSE).danger().on_pick(move |window, cx| remove(&ClickEvent::default(), window, cx)).into()]
        }
    };
    let plain = ready == Some(Readiness::NotGit);
    let choose = if plain && r.github.is_none() {
        let store = store.clone();
        Some(kit::button(SharedString::from(format!("recheck-{}", r.id)), "Check again")
            .raised().probe(format!("recheckFolder{}", r.name))
            .on_click(move |_, _, cx| store.update(cx, |s, cx| s.check_repositories(cx))))
    } else if plain || ready == Some(Readiness::NotOnThisPc) {
        Some(kit::button(SharedString::from(format!("choose-folder-{}", r.id)), "Choose folder")
            .raised()
            .probe(format!("chooseFolder{}", r.name))
            .on_click(act(store, WorkbenchAction::ChooseRepositoryFolder { project: project.id.clone(), repository: r.id.clone() })))
    } else {
        None
    };
    div()
        .min_h(t::TABLE_ROW)
        .py(px(10.))
        .border_b_1()
        .border_color(t::divider())
        .flex()
        .items_center()
        .gap(px(12.))
        .child(kit::icon(if r.github.is_some() { icons::GITHUB } else { icons::PROJECTS }, 20.).flex_none().text_color(t::help()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(div().mr(px(4.)).cut().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(one_line(&r.name)))
                        .children(repositories::access_tags(r)),
                )
                .child(repository_about(r))
                .when(plain, |d| d.child(kit::small("Boards and references work here. Code changes need a Git checkout.")))
                .children(repositories::access_limit(r).map(kit::small)),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(ready_badge(ready))
                .children(choose)
                .child(kit::icon_button(SharedString::from(format!("repo-more-{}", r.id)), icons::MORE, "More").probe(format!("repoMore{}", r.name)).menu(menu)),
        )
}

/// A local folder can be used directly with or without Git. A GitHub address alone
/// has no working directory, so keep the folder picker visible for it.
fn local_folders<'a>(project: &'a Project, w: &WorkbenchState) -> Vec<&'a Repository> {
    project.repositories.iter().filter(|r| r.path.is_some() &&
        w.repository_status(r) != Some(Readiness::NotOnThisPc)).collect()
}

pub(super) fn board_launcher(view: &WorkspaceView, project: &Project, w: &WorkbenchState) -> Option<kit::Button> {
    let folders = local_folders(project, w);
    (!folders.is_empty()).then(|| open_code(view, project, &folders))
}

fn open_code(view: &WorkspaceView, project: &Project, folders: &[&Repository]) -> kit::Button {
    let project_id = project.id.clone();
    let target = |r: &Repository| WorkbenchAction::Code(CodeAction::OpenProject {
        project: project_id.clone(), repository: r.id.clone(),
    });
    let open = kit::button("project-code", "Open in Code").primary().icon(icons::CODE).probe("projectCode");
    match folders {
        [] => open.disabled(true).tip(kit::Tip::new("Choose a local folder to open Code.")),
        [one] => open.tip(kit::Tip::new("Start Codex, Claude Code, or a terminal without a ticket")).on_click(act(&view.store, target(one))),
        _ => {
            let store = view.store.clone();
            let choices: Vec<_> = folders.iter().map(|r| {
                // Two clones can have the same name. Show their paths to distinguish them.
                let label = if folders.iter().any(|other| other.id != r.id && other.name == r.name) {
                    r.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| r.name.clone())
                } else {
                    r.name.clone()
                };
                (one_line(&label), target(r))
            }).collect();
            open.menu(move |_, _| {
                let mut rows = vec![MenuEntry::Heading("Choose a folder".into())];
                for (n, (name, action)) in choices.iter().enumerate() {
                    let (store, action) = (store.clone(), action.clone());
                    rows.push(kit::menu_row(name.clone()).icon(icons::PROJECTS).probe(format!("codeFolder{n}"))
                        .on_pick(move |_, cx| send(&store, action.clone(), cx)).into());
                }
                rows
            })
        }
    }
}

fn project_actions(view: &WorkspaceView, project: &Project, folders: &[&Repository], entity: &Entity<WorkspaceView>) -> Div {
    let open = open_code(view, project, folders);
    let project_id = project.id.clone();
    let store = view.store.clone();
    let board = kit::button("project-board", "View board").icon(icons::BOARD).quiet().probe("projectBoard")
        .tip(kit::Tip::new("Show tickets for this project"))
        .on_click(move |_, _, cx| {
            send(&store, WorkbenchAction::SetFilter(Filter::Project(project_id.clone())), cx);
            Store::dispatch(&store, Action::OpenPage(Page::Board), cx);
        });
    div().flex().flex_col().gap(px(8.))
        .child(div().flex().items_center().flex_wrap().gap(px(8.))
            .child(open).child(new_ticket_button(entity, &project.id)).child(board))
        .when(folders.is_empty(), |d| d.child(kit::help("Choose a local folder to open Code. You can use the board now.")))
}

pub(super) fn new_ticket_button(entity: &Entity<WorkspaceView>, project: &str) -> kit::Button {
    let (entity, project) = (entity.clone(), project.to_owned());
    kit::button("new-project-ticket", "New ticket").raised().icon(icons::ADD).probe("projectNewTicket")
        .on_click(move |_, window, cx| {
            entity.update(cx, |v, cx| {
                v.projects.ticket_project = Some(project.clone());
                cx.notify();
            });
            let view = entity.clone();
            kit::open_dialog("new-project-ticket", window, cx, move |_, cx| {
                let v = view.read(cx);
                let p = &v.projects;
                let name = p.ticket_project.as_deref().and_then(|id| v.store.read(cx).state.workbench.project(id))
                    .map(|project| one_line(&project.name)).unwrap_or_default();
                let (save, close) = (view.clone(), view.clone());
                let title = fields::input_value(&p.ticket_title, cx);
                let details = fields::textarea_value(&p.ticket_description, cx);
                let title_error = (js_len(&title) > TITLE_MAX).then(|| format!("Use up to {TITLE_MAX} characters."));
                let details_error = (js_len(&details) > DESCRIPTION_MAX).then(|| format!("Use up to {DESCRIPTION_MAX} characters."));
                let disabled = js_trim(&title).is_empty() || title_error.is_some() || details_error.is_some();
                kit::dialog("New ticket")
                    .body(div().flex().flex_col().gap(px(14.))
                        .child(kit::help(format!("To do · {name} · Local draft")).cut())
                        .child(kit::text_field(&p.ticket_title).label("Title").error(title_error).probe("newTicketTitle"))
                        .child(kit::text_area(&p.ticket_description, 96.).label("Description (optional)").error(details_error).in_dialog().probe("newTicketDetails")))
                    .focus_first(p.ticket_title.read(cx).focus_handle(cx))
                    .on_close(move |window, cx| close.update(cx, |v, cx| clear_ticket(v, window, cx)))
                    .action(kit::button("create-ticket", "Create ticket").primary().probe("createTicket")
                        .disabled(disabled)
                        .on_click(move |_, _, cx| save.update(cx, create_ticket)))
            });
        })
}

fn create_ticket(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let Some(project) = v.projects.ticket_project.clone() else { return };
    let title = fields::input_value(&v.projects.ticket_title, cx);
    let description = fields::textarea_value(&v.projects.ticket_description, cx);
    if js_trim(&title).is_empty() || js_len(&title) > TITLE_MAX || js_len(&description) > DESCRIPTION_MAX { return; }
    send(&v.store, WorkbenchAction::NewTicket { project, title, description }, cx);
}

fn clear_ticket(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    v.projects.ticket_project = None;
    v.projects.ticket_title.update(cx, |i, cx| i.set_value("", window, cx));
    v.projects.ticket_description.update(cx, |i, cx| i.set_value("", window, cx));
    cx.notify();
}

pub fn ticket_created(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    clear_ticket(v, window, cx);
    kit::close_dialog("new-project-ticket", window, cx);
}

/// What is in an open card.
fn project_body(view: &WorkspaceView, project: &Project, state: &AppState, entity: &Entity<WorkspaceView>, cx: &App) -> Div {
    let w = &state.workbench;
    let (store, p) = (&view.store, &view.projects);
    let (e_address, e_board, e_find) = (entity.clone(), entity.clone(), entity.clone());
    let typed = !fields::input_value(&p.address, cx).trim().is_empty();
    let folders = local_folders(project, w);
    let expanded = p.add_expanded.unwrap_or_else(|| typed || p.add_origin.is_some() || folders.is_empty());
    let expand = entity.clone();
    let toggle = kit::button("toggle-add-repository", "Add a repository").quiet()
        .icon(if expanded { icons::DOWN } else { icons::RIGHT }).probe("toggleAddRepository")
        .on_click(move |_, _, cx| expand.update(cx, |v, cx| {
            v.projects.add_expanded = Some(!expanded);
            cx.notify();
        }));
    let with_button = |field: kit::TextField, button: Option<kit::Button>| div().flex().items_center().gap(px(8.)).child(div().flex_1().min_w_0().child(field)).children(button.map(|b| b.large()));
    let find = {
        let store = store.clone();
        kit::button("find-repositories", "Find on this PC").icon(icons::SEARCH).working(w.finding).probe("findRepositories").on_click(move |_, _, cx| {
            e_find.update(cx, |v, cx| {
                v.projects.finding = true;
                cx.notify();
            });
            send(&store, WorkbenchAction::FindRepositories, cx)
        })
    };
    let add = kit::button("add-address", "Add").disabled(!typed).probe("addAddress").on_click(move |_, _, cx| e_address.update(cx, add_address));
    let address = |add: kit::Button| with_button(kit::text_field(&p.address).probe("repositoryAddress"), Some(add));
    let origin = p.add_origin.unwrap_or_else(|| {
        if w.is_personal() && project.repositories.iter().all(|r| r.github.is_none()) { Origin::Folder } else { Origin::Github }
    });
    let buttons = div().flex().flex_wrap().gap(px(8.));
    let ways = div().flex().flex_col().gap(px(12.)).child(source_tabs(entity, origin, false));
    let ways = match origin {
        Origin::Folder => ways.child(buttons.child(find.raised())),
        Origin::Github => ways.child(address(add.raised())).children(repositories::list_button(state, project, store)),
    };
    let check = w.github.board.get(&project.id).map(|check| {
        let tone = match check {
            BoardCheck::Private => Tone::Good,
            BoardCheck::Public => Tone::Warn,
            BoardCheck::NoAccess => Tone::Bad,
        };
        div().id("board-check").child(kit::banner(tone, board_text(check)))
    });
    let save = board_changed(p, project, cx).then(|| kit::button("save-board-repository", "Save").save().probe("saveBoardRepository").on_click(move |_, _, cx| e_board.update(cx, save_board)));
    let board = if p.editing_board {
        let e = entity.clone();
        div().flex().flex_col().gap(px(6.))
            .child(kit::labelled("Board repository", with_button(kit::text_field(&p.board).icon(icons::BOARD).probe("boardRepository"), save))
                .help("Published tickets become issues there. Clear the link to keep this board local."))
            .child(div().flex().child(kit::button("cancel-board", "Cancel").quiet().on_click(move |_, window, cx| {
                e.update(cx, |v, cx| { fill_board(v, true, window, cx); cx.notify(); })
            })))
    } else {
        let e = entity.clone();
        let title = project.board_repository.as_deref().and_then(|key| key.rsplit('/').next()).unwrap_or(&project.name);
        let location = if project.board_repository.is_some() { "GitHub" } else { "Local" };
        div().flex().items_center().gap(px(9.))
            .child(kit::icon(icons::BOARD, 18.))
            .child(div().flex_1().min_w_0().child(kit::section_title(format!("Board · {}", one_line(title))).cut()).child(kit::small(location)))
            .child(kit::button("edit-board", "Change board").quiet().probe("editBoard").on_click(move |_, _, cx| {
                e.update(cx, |v, cx| { v.projects.editing_board = true; cx.notify(); })
            }))
    };
    div()
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(project_actions(view, project, &folders, entity))
        .child(
            div()
                .child(
                    div()
                        .min_h(px(32.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(kit::section_title("Repositories"))
                        .child(kit::small(repositories::read_line(project).unwrap_or_default()).flex_1().min_w_0().cut())
                        .children(repositories::refresh_button(state, project, store)),
                )
                .when(project.repositories.is_empty(), |d| d.child(kit::help("Add a local folder to start coding or link a GitHub repository.").py(px(8.))))
                .children(project.repositories.iter().map(|r| repository_row(project, r, w.repository_status(r), store)))
                .children(repositories::errors(state)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(div().flex().child(toggle))
                .when(expanded, |d| d.child(ways).child(kit::help("Nothing is downloaded, and nothing is changed on GitHub or in a folder."))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(board)
                .children(check),
        )
}

// ---------- dialogs ----------

fn name_dialog(view: &WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let entity = cx.entity();
    kit::dialog_when(view.projects.naming.is_some(), "project-name", window, cx, move |_, cx| {
        let view = entity.read(cx);
        let new = !matches!(view.projects.naming, Some(Naming::Rename(_)));
        let (e_save, e_close) = (entity.clone(), entity.clone());
        let dialog = kit::dialog(if new { "New project" } else { "Rename project" });
        let owner = selected_owner(view, cx);
        let account = || {
            let show = new && (view.projects.owners.len() > 1 || owner.is_none());
            show.then(|| div().flex().flex_col().gap(px(6.))
                .child(kit::select(&view.projects.owner).label("Project owner and account").probe("projectOwner"))
                .when(owner.is_none(), |d| d.child(kit::banner(Tone::Warn, "Account unavailable. Choose a project owner or check GitHub accounts in Settings."))))
        };
        let dialog = if let Some(Naming::From(origin)) = view.projects.naming {
            let local = origin == Origin::Folder;
            let p = &view.projects;
            let input = if local { &p.folder } else { &p.remote };
            let source = selected_source(p, origin, cx);
            let error = if source.as_ref().zip(owner.as_ref()).is_some_and(|(s, o)| !s.accepts(o)) {
                Some("Choose the owner in this link or connect it in GitHub accounts.")
            } else if source.is_none() && !fields::input_value(input, cx).trim().is_empty() {
                Some(if local { "Enter a full folder path." } else { "Paste a link to a GitHub repository." })
            } else {
                None
            };
            let field = kit::text_field(input).error(error).probe(if local { "projectFolder" } else { "projectGithub" });
            let (choose, empty) = (entity.clone(), entity.clone());
            let controls = div().flex().items_center().gap(px(8.)).child(div().flex_1().min_w_0().child(field))
                .when(local, |d| d.child(kit::button("project-browse", "Choose folder").raised().large().probe("projectBrowse")
                    .on_click(move |_, _, cx| browse(choose.clone(), cx))));
            dialog.body(div().flex().flex_col().gap(px(14.))
                .child(source_tabs(&entity, origin, true))
                .children(account())
                .child(kit::labelled(if local { "Project folder" } else { "GitHub repository" }, controls)
                    .help(if local { "Use the folder already on this PC. The board stays local." }
                        else { "The repository also hosts the board. Nothing downloads or publishes when you create the project." }))
                .children(source.map(|s| kit::section_title(format!("Project and board · {}", one_line(s.name()))).cut()))
                .child(div().flex().child(kit::button("project-empty", "Start without a repository").quiet().probe("projectEmpty")
                    .on_click(move |_, window, cx| empty.update(cx, |v, cx| {
                        name(v, Naming::New, window, cx);
                        v.projects.name.update(cx, |i, cx| i.focus(window, cx));
                    })))))
                .focus_first(input.read(cx).focus_handle(cx))
        } else {
            dialog.body(div().flex().flex_col().gap(px(14.))
                .children(account())
                .child(kit::text_field(&view.projects.name).label("Project name").probe("projectName")))
                .focus_first(view.projects.name.read(cx).focus_handle(cx))
        };
        dialog
            .on_close(move |window, cx| {
                e_close.update(cx, |v, cx| {
                    v.projects.naming = None;
                    v.projects.picker += 1;
                    for input in [&v.projects.remote, &v.projects.folder] {
                        input.update(cx, |i, cx| i.set_value("", window, cx));
                    }
                    cx.notify();
                })
            })
            .action(
                kit::button("save-project-name", if new { "Create project" } else { "Rename" })
                    .primary()
                    .disabled(name_to_save(view, cx).is_none())
                    .probe("saveProjectName")
                    .on_click(move |_, _, cx| e_save.update(cx, save_name)),
            )
    });
}

/// The repositories that were found on this PC, to tick and add.
fn found_dialog(view: &WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let w = &state.workbench;
    let project = shown(&view.projects.open, w).map(|p| p.id.clone());
    // Without a folder to search the choice of one comes first, and it can be cancelled.
    let open = view.projects.finding && (w.finding || w.found.is_some()) && project.is_some();
    let entity = cx.entity();
    kit::dialog_when(open, "found-repositories", window, cx, move |_, cx| {
        let view = entity.read(cx);
        let w = &view.store.read(cx).state.workbench;
        let dialog = kit::dialog("Find on this PC");
        let Some(project) = project.as_deref().and_then(|id| w.project(id)) else { return dialog };
        let found = w.found.clone().filter(|_| !w.finding);
        let picked = &view.projects.picked;
        let chosen: Vec<FoundRepository> = found.iter().flat_map(|f| f.iter()).filter(|f| picked.contains(&f.path)).cloned().collect();
        let folders = match w.repo_folders.len() {
            1 => "Searches 1 folder.".to_string(),
            n => format!("Searches {n} folders."),
        };
        let close = {
            let e = entity.clone();
            move |cx: &mut App| {
                e.update(cx, |v, cx| {
                    v.projects.finding = false;
                    v.projects.picked.clear();
                    cx.notify();
                })
            }
        };
        let add = {
            let (store, project, chosen, close) = (view.store.clone(), project.id.clone(), chosen.clone(), close.clone());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                send(&store, WorkbenchAction::AddFound { project: project.clone(), found: chosen.clone() }, cx);
                close(cx)
            }
        };
        let list = match &found {
            None => kit::help("Searching for repositories."),
            Some(found) if found.is_empty() => kit::help("No repositories found in those folders."),
            Some(found) => found_list(view, project, found, &entity),
        };
        dialog
            .sentence("Git repositories in your folders. Only their names are read.")
            .body(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(kit::help(folders))
                            .child(kit::button("add-repo-folder", "Add folder").raised().icon(icons::ADD).disabled(w.finding).on_click(act(&view.store, WorkbenchAction::ChooseFolder))),
                    )
                    .child(list),
            )
            .room(px(380.))
            .cancel("Close")
            .on_close(move |_, cx| close(cx))
            .action(kit::button("add-found", add_label(chosen.len())).probe("addFound").primary().disabled(chosen.is_empty()).on_click(add))
    });
}

/// The button under a list to tick.
pub(super) fn add_label(chosen: usize) -> String {
    if chosen == 0 { "Add repositories".into() } else { format!("Add {}", count_of(chosen)) }
}

/// The cursor goes to the field for an address, when the dialog over it is gone.
pub(super) fn to_address(entity: &Entity<WorkspaceView>, window: &mut Window) {
    let entity = entity.clone();
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| entity.update(cx, |v, cx| v.projects.address.update(cx, |i, cx| i.focus(window, cx))));
    });
}

fn found_list(view: &WorkspaceView, project: &Project, found: &[FoundRepository], entity: &Entity<WorkspaceView>) -> Div {
    let rows = found.iter().map(|f| {
        let added = project.repositories.iter().any(|r| r.path.as_ref() == Some(&f.path));
        let on = view.projects.picked.contains(&f.path);
        let (e, path) = (entity.clone(), f.path.clone());
        let mut about = f.path.display().to_string();
        if let Some(github) = &f.github {
            about = format!("{github}, {about}");
        }
        if added {
            return repositories::added_row(&f.path.display().to_string(), one_line(&f.name), Some(about), vec![]);
        }
        let tick = kit::checkbox(SharedString::from(format!("found-{}", f.path.display())), on, one_line(&f.name)).on_change(move |_, _, cx| {
            e.update(cx, |v, cx| {
                if !v.projects.picked.remove(&path) {
                    v.projects.picked.insert(path.clone());
                }
                cx.notify();
            })
        });
        repositories::tick_row(tick, Some(about), vec![])
    });
    repositories::tick_list("found-list", &view.projects.found_scroll, rows.collect())
}

// ---------- settings page ----------

/// The fields of the "Board and Meeting focus" section.
pub struct WorkbenchForm {
    pub folders: Vec<PathBuf>,
    /// The saved folders this form knows about.
    saved: Vec<PathBuf>,
}

impl WorkbenchForm {
    pub fn new(state: &AppState) -> Self {
        let saved = state.workbench.repo_folders.clone();
        Self { folders: saved.clone(), saved }
    }

    pub fn input(&self) -> WorkbenchSettings {
        WorkbenchSettings { repo_folders: self.folders.clone(), ..WorkbenchSettings::default() }
    }

    /// Folders added on the Projects page are saved at once.
    pub fn folders_saved(&mut self, state: &AppState) {
        for folder in &state.workbench.repo_folders {
            if !self.saved.contains(folder) && !self.folders.contains(folder) {
                self.folders.push(folder.clone());
            }
        }
        self.saved = state.workbench.repo_folders.clone();
    }
}
