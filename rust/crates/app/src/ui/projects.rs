//! The Projects page, and the workbench section of the settings page. A project is a card like an
//! app among the integrations of a server: its picture and name in a band, and below it, while it
//! is open, its repositories, what adds more of them, and the repository its board is shared in.
use std::collections::BTreeSet;
use std::path::PathBuf;

use copilot_core::workbench::settings::FOCUS_HOTKEY_DEFAULT;
use copilot_core::workbench::{FoundRepository, Project, Repository, WorkbenchSettings};
use gpui_kit::component::input::{InputEvent, InputState};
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
use crate::workbench::{WorkbenchAction, WorkbenchState, board_address, one_line};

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
    New,
    Rename(String),
}

pub struct ProjectsView {
    open: Open,
    naming: Option<Naming>,
    name: Entity<InputState>,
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
            open: Open::First,
            naming: None,
            name: fields::new_input("", "Project name", false, window, cx),
            address: fields::new_input("", "owner/name or a GitHub address", false, window, cx),
            board: fields::new_input(first.and_then(|p| p.board_repository.as_deref()).unwrap_or(""), "owner/name", false, window, cx),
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

fn current(v: &WorkspaceView, cx: &App) -> Option<Project> {
    shown(&v.projects.open, &v.store.read(cx).state.workbench).cloned()
}

fn open(v: &mut WorkspaceView, next: Open, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    v.projects.open = next;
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
        let text = stored.clone().unwrap_or_default();
        v.projects.board.update(cx, |i, cx| i.set_value(text, window, cx));
        v.projects.board_loaded = stored;
    }
}

/// Whether the field holds something other than the stored board repository.
fn board_changed(v: &ProjectsView, project: &Project, cx: &App) -> bool {
    board_address(&fields::input_value(&v.board, cx)) != project.board_repository
}

fn save_board(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let Some(project) = current(v, cx).filter(|p| board_changed(&v.projects, p, cx)) else { return };
    let repository = board_address(&fields::input_value(&v.projects.board, cx));
    send(&v.store, WorkbenchAction::SetBoardRepository { project: project.id, repository }, cx);
}

/// Follows a change of the stored projects.
pub fn reload(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let w = v.store.read(cx).state.workbench.clone();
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
        let added = current(v, cx).is_some_and(|p| p.repositories.last().and_then(|r| r.github.clone()).is_some_and(|g| !typed.is_empty() && typed.to_lowercase().contains(&g.to_lowercase())));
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
    v.projects.naming = None;
    open(v, Open::Project(id.to_string()), window, cx);
}

/// What the dialog with the name would store: nothing for an empty or unchanged name.
fn name_to_save(v: &WorkspaceView, cx: &App) -> Option<WorkbenchAction> {
    let name = fields::input_value(&v.projects.name, cx);
    if name.trim().is_empty() {
        return None;
    }
    match v.projects.naming.clone()? {
        Naming::New => Some(WorkbenchAction::CreateProject(name)),
        Naming::Rename(id) => {
            let same = v.store.read(cx).state.workbench.project(&id).is_none_or(|p| p.name == name.trim());
            (!same).then_some(WorkbenchAction::RenameProject { id, name })
        }
    }
}

fn save_name(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    if let Some(action) = name_to_save(v, cx) {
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
    let text = match &naming {
        Naming::New => String::new(),
        Naming::Rename(id) => v.store.read(cx).state.workbench.project(id).map(|p| one_line(&p.name)).unwrap_or_default(),
    };
    v.projects.name.update(cx, |i, cx| i.set_value(text, window, cx));
    v.projects.naming = Some(naming);
    cx.notify();
}

/// "New project", from the header and from the menu of the workspace.
pub fn new_project(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    name(v, Naming::New, window, cx);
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
    if w.projects.is_empty() {
        let text = "A project names the repositories that belong together. Tickets say which of them they change.";
        let height = window.viewport_size().height - t::TITLE_BAR - t::HEADER - px(48.);
        return Frame::new(page_header(Page::Projects), kit::empty_page(icons::PROJECTS, "No projects yet", text, vec![create("first-project")]).min_h(height));
    }
    let open = shown(&view.projects.open, w).map(|p| p.id.clone());
    let mut cards = Vec::with_capacity(w.projects.len());
    for project in w.projects.iter() {
        let on = open.as_deref() == Some(project.id.as_str());
        let body = on.then(|| project_body(view, project, state, &entity, cx));
        cards.push(
            kit::card()
                .p_0()
                .border_color(t::border())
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
    let missing = project.repositories.iter().filter(|r| state.workbench.is_ready(r) == Some(false)).count();
    let mut line = count_of(project.repositories.len());
    if missing > 0 {
        line = format!("{line}, {missing} not on this PC");
    }
    let toggle = {
        let (e, id) = (entity.clone(), project.id.clone());
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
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
        .bg(t::toast())
        .cursor_pointer()
        .track_focus(&focus)
        .hover(|s| s.bg(t::menu()))
        .on_click(toggle)
        .child(kit::avatar(one_line(&project.name), 40.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().cut().type_body().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(one_line(&project.name)))
                .child(kit::help(line).cut()),
        )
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

/// "Ready" or "Not on this PC", in words.
fn ready_badge(ready: Option<bool>) -> Div {
    match ready {
        Some(true) => kit::icon_tag(icons::CHECK, "Ready", Tone::Good),
        Some(false) => kit::icon_tag(icons::WARNING, "Not on this PC", Tone::Warn),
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

fn repository_row(project: &Project, r: &Repository, ready: Option<bool>, store: &Entity<Store>) -> Div {
    let menu = {
        let (store, project, repository) = (store.clone(), project.id.clone(), r.id.clone());
        move |_: &mut Window, _: &mut App| -> Vec<MenuEntry> {
            let (store, project, repository) = (store.clone(), project.clone(), repository.clone());
            let remove = kit::confirm("Remove this repository from the project? Its folder and its tickets stay.", move |cx| send(&store, WorkbenchAction::RemoveRepository { project: project.clone(), repository: repository.clone() }, cx));
            vec![kit::menu_row("Remove from the project").probe("repoRemove").icon(icons::CLOSE).danger().on_pick(move |window, cx| remove(&ClickEvent::default(), window, cx)).into()]
        }
    };
    let choose = (ready == Some(false)).then(|| {
        kit::button(SharedString::from(format!("choose-folder-{}", r.id)), "Choose folder")
            .raised()
            .probe(format!("chooseFolder{}", r.name))
            .on_click(act(store, WorkbenchAction::ChooseRepositoryFolder { project: project.id.clone(), repository: r.id.clone() }))
    });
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

/// What is in an open card.
fn project_body(view: &WorkspaceView, project: &Project, state: &AppState, entity: &Entity<WorkspaceView>, cx: &App) -> Div {
    let w = &state.workbench;
    let (store, p) = (&view.store, &view.projects);
    let (e_address, e_board, e_find) = (entity.clone(), entity.clone(), entity.clone());
    let typed = !fields::input_value(&p.address, cx).trim().is_empty();
    let with_button = |field: kit::TextField, button: Option<kit::Button>| div().flex().items_center().gap(px(8.)).child(div().flex_1().min_w_0().child(field)).children(button.map(|b| b.large()));
    let find = {
        let store = store.clone();
        kit::button("find-repositories", "Find on this PC").icon(icons::SEARCH).raised().working(w.finding).probe("findRepositories").on_click(move |_, _, cx| {
            e_find.update(cx, |v, cx| {
                v.projects.finding = true;
                cx.notify();
            });
            send(&store, WorkbenchAction::FindRepositories, cx)
        })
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
    div()
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(24.))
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
                .when(project.repositories.is_empty(), |d| d.child(kit::help("No repositories yet. Add the ones that belong to this project.").py(px(8.))))
                .children(project.repositories.iter().map(|r| repository_row(project, r, w.is_ready(r), store)))
                .children(repositories::errors(state)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(kit::labelled(
                    "Add a repository",
                    with_button(kit::text_field(&p.address).probe("repositoryAddress"), Some(kit::button("add-address", "Add").primary().disabled(!typed).probe("addAddress").on_click(move |_, _, cx| e_address.update(cx, add_address)))),
                ))
                .child(div().flex().flex_wrap().gap(px(8.)).children(repositories::list_button(state, project, store)).child(find))
                .child(kit::help("Nothing is downloaded, and nothing is changed on GitHub or in a folder.")),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(kit::labelled("Board repository, optional", with_button(kit::text_field(&p.board).icon(icons::BOARD).probe("boardRepository"), save)).help("Published tickets become issues there. Use a private repository."))
                .children(check),
        )
}

// ---------- dialogs ----------

fn name_dialog(view: &WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let entity = cx.entity();
    kit::dialog_when(view.projects.naming.is_some(), "project-name", window, cx, move |_, cx| {
        let view = entity.read(cx);
        let new = view.projects.naming == Some(Naming::New);
        let (e_save, e_close) = (entity.clone(), entity.clone());
        kit::dialog(if new { "New project" } else { "Rename project" })
            .sentence("A project names the repositories that belong together. Tickets say which of them they change.")
            .body(kit::text_field(&view.projects.name).label("Project name").probe("projectName"))
            .focus_first(view.projects.name.read(cx).focus_handle(cx))
            .on_close(move |_, cx| {
                e_close.update(cx, |v, cx| {
                    v.projects.naming = None;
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
            return repositories::added_row(one_line(&f.name), Some(about), vec![]);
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
    pub hotkey: Entity<InputState>,
    folders: Vec<PathBuf>,
    /// The saved folders this form knows about.
    saved: Vec<PathBuf>,
}

impl WorkbenchForm {
    pub fn new(state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        let saved = state.workbench.repo_folders.clone();
        Self { hotkey: fields::new_input(&state.workbench.focus_hotkey, "", false, window, cx), folders: saved.clone(), saved }
    }

    pub fn input(&self, cx: &App) -> WorkbenchSettings {
        WorkbenchSettings { focus_hotkey: fields::input_value(&self.hotkey, cx), repo_folders: self.folders.clone(), ..WorkbenchSettings::default() }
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

pub fn settings_section(form: &WorkbenchForm, cx: &Context<WorkspaceView>) -> Div {
    let entity = cx.entity();
    let reset = form.hotkey.clone();
    let changed = form.hotkey.read(cx).value().as_ref() != FOCUS_HOTKEY_DEFAULT;
    let rows = form.folders.iter().enumerate().map(|(index, folder)| {
        let e = entity.clone();
        div()
            .h(px(40.))
            .pl(px(12.))
            .pr(px(4.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(t::RADIUS_8)
            .bg(t::input())
            .border_1()
            .border_color(t::border())
            .child(kit::icon(icons::PROJECTS, 16.).flex_none().text_color(t::muted()))
            .child(div().flex_1().min_w_0().cut().type_label().text_color(t::text()).child(folder.display().to_string()))
            .child(kit::icon_button(SharedString::from(format!("remove-folder-{index}")), icons::CLOSE, "Remove").on_click(move |_, _, cx| {
                e.update(cx, |v, cx| {
                    if index < v.settings.workbench.folders.len() {
                        v.settings.workbench.folders.remove(index);
                    }
                    cx.notify();
                })
            }))
    });
    kit::settings_card()
        .child(kit::settings_heading(
            "Board and Meeting focus",
            Some("Meeting focus hides your workspaces and holds their messages. It is on while you listen, and the shortcut switches it on in every app. To disable the shortcut, clear its field."),
        ))
        .child(div().mb(px(16.)).child(kit::text_field(&form.hotkey).label("Meeting focus shortcut").when(changed, |field| {
            field.trailing(
                kit::icon_button("reset-FOCUS_HOTKEY", icons::RESET, "Reset").size(24., 16.).on_click(move |_, window, cx| reset.update(cx, |i, cx| i.set_value(FOCUS_HOTKEY_DEFAULT, window, cx))),
            )
        })))
        .child(
            kit::labelled("Repository folders", div().flex().flex_col().gap(px(8.)).children(rows).child(
                div().flex().child(kit::button("settings-add-folder", "Add folder").raised().icon(icons::ADD).on_click(move |_, window, cx| choose_folders(&entity, window, cx))),
            ))
            .help("Find repositories on the Projects page searches these folders."),
        )
}

/// Folders chosen here are saved with the page.
fn choose_folders(entity: &Entity<WorkspaceView>, _: &mut Window, cx: &mut App) {
    let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: true, prompt: Some("Search this folder".into()) });
    let view = entity.downgrade();
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(chosen))) = rx.await {
            let _ = view.update(cx, |v, cx| {
                let folders = &mut v.settings.workbench.folders;
                for folder in chosen {
                    if !folders.contains(&folder) {
                        folders.push(folder);
                    }
                }
                cx.notify();
            });
        }
    })
    .detach();
}
