//! The Projects page, and the workbench section of the settings page.
use std::collections::BTreeSet;
use std::path::PathBuf;

use copilot_core::workbench::settings::FOCUS_HOTKEY_DEFAULT;
use copilot_core::workbench::{FoundRepository, Project, Repository, WorkbenchSettings};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields;
use crate::ui::github as github_ui;
use crate::ui::kit::{self, Tone, icons};
use crate::ui::shell::{Frame, page_header};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, WorkbenchState, board_address, one_line};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Open {
    /// The first project, if there is one.
    First,
    New,
    Project(String),
}

pub struct ProjectsView {
    open: Open,
    name: Entity<InputState>,
    address: Entity<InputState>,
    /// The GitHub repository of the shared board, as typed.
    board: Entity<InputState>,
    /// What `board` showed when it was last filled from the stored project.
    board_loaded: Option<String>,
    /// Search results ticked to be added, by folder.
    picked: BTreeSet<PathBuf>,
    found_scroll: ScrollHandle,
    list_scroll: ScrollHandle,
}

impl ProjectsView {
    pub fn new(state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        let first = state.workbench.projects.first();
        Self {
            open: Open::First,
            name: fields::new_input(&first.map(|p| one_line(&p.name)).unwrap_or_default(), "Project name", false, window, cx),
            address: fields::new_input("", "owner/name or a GitHub address", false, window, cx),
            board: fields::new_input(first.and_then(|p| p.board_repository.as_deref()).unwrap_or(""), "owner/name", false, window, cx),
            board_loaded: first.and_then(|p| p.board_repository.clone()),
            picked: BTreeSet::new(),
            found_scroll: ScrollHandle::new(),
            list_scroll: ScrollHandle::new(),
        }
    }

    pub fn subscriptions(&self, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Vec<Subscription> {
        vec![
            fields::on_enter(&self.board, window, cx, |this, _, cx| save_board(this, cx)),
            // Rename and Save appear only when something changed.
            cx.subscribe_in(&self.name, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&self.board, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            fields::on_enter(&self.name, window, cx, |this, _, cx| save_name(this, cx)),
            fields::on_enter(&self.address, window, cx, |this, _, cx| add_address(this, cx)),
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
        Open::New => None,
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
    let project = current(v, cx);
    let p = &v.projects;
    p.name.update(cx, |i, cx| i.set_value(project.as_ref().map(|p| one_line(&p.name)).unwrap_or_default(), window, cx));
    p.address.update(cx, |i, cx| i.set_value("", window, cx));
    if p.open == Open::New {
        p.name.update(cx, |i, cx| i.focus(window, cx));
    }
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
    open(v, Open::Project(id.to_string()), window, cx);
}

fn save_name(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let name = fields::input_value(&v.projects.name, cx);
    let action = match current(v, cx) {
        None => WorkbenchAction::CreateProject(name),
        Some(p) if name.trim() == p.name => return,
        Some(p) => WorkbenchAction::RenameProject { id: p.id, name },
    };
    send(&v.store, action, cx);
}

fn add_address(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let address = fields::input_value(&v.projects.address, cx);
    let Some(project) = current(v, cx).filter(|_| !address.trim().is_empty()) else { return };
    send(&v.store, WorkbenchAction::AddAddress { project: project.id, address }, cx);
}

/// "New project", from the header and from the menu of the workspace.
pub fn new_project(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    open(v, Open::New, window, cx);
    v.projects.name.update(cx, |i, cx| i.focus(window, cx));
}

/// Projects: the list at the left, the one that is open at the right.
pub fn projects(view: &mut WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Frame {
    let w = &state.workbench;
    let entity = cx.entity();
    let project = shown(&view.projects.open, w);
    let creating = view.projects.open == Open::New || w.projects.is_empty();
    let nav = w.projects.iter().map(|p| {
        let on = !creating && project.is_some_and(|shown| shown.id == p.id);
        let (e, id) = (entity.clone(), p.id.clone());
        kit::row(SharedString::from(format!("project-{}", p.id)), one_line(&p.name))
            .icon(icons::PROJECTS)
            .line(if p.repositories.len() == 1 { "1 repository".to_string() } else { format!("{} repositories", p.repositories.len()) })
            .selected(on)
            .on_click(move |_, window, cx| e.update(cx, |v, cx| open(v, Open::Project(id.clone()), window, cx)))
    });
    let create = {
        let e = entity.clone();
        kit::button("new-project", "New project").primary().icon(icons::ADD).on_click(move |_, window, cx| e.update(cx, |v, cx| new_project(v, window, cx)))
    };
    let editor = match project {
        Some(project) if !creating => project_editor(view, project, w, &entity, state, cx),
        _ => new_project_form(view, w, &entity, cx),
    };
    let body = if w.projects.is_empty() {
        div().max_w(t::SETTINGS).mx_auto().child(editor)
    } else {
        div()
            .flex()
            .gap(px(24.))
            .child(
                div()
                    .w(px(216.))
                    .flex_none()
                    .child(div().id("project-list").max_h(px(600.)).overflow_y_scroll().track_scroll(&view.projects.list_scroll).flex().flex_col().gap(t::ROW_GAP).children(nav)),
            )
            .child(div().flex_1().min_w_0().child(editor))
    };
    Frame::new(page_header(Page::Projects).tool(create), body)
}

fn new_project_form(view: &WorkspaceView, w: &WorkbenchState, entity: &Entity<WorkspaceView>, cx: &App) -> Div {
    let (e_save, e_cancel) = (entity.clone(), entity.clone());
    let blank = fields::input_value(&view.projects.name, cx).trim().is_empty();
    div()
        .when(w.projects.is_empty(), |d| d.child(kit::empty_state(icons::PROJECTS, "No projects yet", "A project names the repositories that belong together. Tickets say which of them they change.")))
        .child(
            kit::settings_card()
                .child(kit::title("New project").mb(px(16.)))
                .child(kit::text_field(&view.projects.name).label("Project name").probe("projectName"))
                .child(
                    div()
                        .mt(px(16.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(kit::button("create-project", "Create project").primary().disabled(blank).on_click(move |_, _, cx| e_save.update(cx, save_name)))
                        .when(!w.projects.is_empty(), |d| {
                            d.child(kit::button("cancel-project", "Cancel").link().on_click(move |_, window, cx| e_cancel.update(cx, |v, cx| open(v, Open::First, window, cx))))
                        }),
                ),
        )
}

/// "Ready" or "Not on this PC", in words.
fn ready_badge(ready: Option<bool>) -> Div {
    match ready {
        Some(true) => kit::icon_tag(icons::CHECK, "Ready", Tone::Good),
        Some(false) => kit::icon_tag(icons::WARNING, "Not on this PC", Tone::Warn),
        None => kit::tag("Checking", Tone::Plain),
    }
}

fn repository_about(r: &Repository) -> String {
    let path = r.path.as_ref().map(|p| p.display().to_string());
    match (&r.github, path) {
        (Some(github), Some(path)) => format!("{github}, {path}"),
        (Some(text), None) => text.clone(),
        (None, Some(text)) => text,
        (None, None) => String::new(),
    }
}

fn project_editor(view: &WorkspaceView, project: &Project, w: &WorkbenchState, entity: &Entity<WorkspaceView>, state: &AppState, cx: &App) -> Div {
    let store = &view.store;
    let p = &view.projects;
    let rows = project.repositories.iter().map(|r| {
        let (remove_store, project_id, id) = (store.clone(), project.id.clone(), r.id.clone());
        kit::card()
            .mb(px(8.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(160.))
                    .child(div().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(one_line(&r.name)))
                    .child(div().mt(px(2.)).cut().type_small().text_color(t::muted()).child(repository_about(r)))
                    .children(github_ui::access_lines(r).into_iter().map(|line| div().mt(px(2.)).type_small().text_color(t::muted()).child(line))),
            )
            .child(
                // Below the name when the window is narrow.
                div()
                    .flex_none()
                    .ml_auto()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .when(w.is_ready(r) == Some(false), |d| {
                        d.child(
                            kit::button(SharedString::from(format!("choose-folder-{}", r.id)), "Choose folder")
                                .raised()
                                .probe(format!("chooseFolder{}", r.name))
                                .on_click(act(store, WorkbenchAction::ChooseRepositoryFolder { project: project.id.clone(), repository: r.id.clone() })),
                        )
                    })
                    .child(ready_badge(w.is_ready(r)))
                    .child(
                        kit::icon_button(SharedString::from(format!("remove-repo-{}", r.id)), icons::DELETE, "Remove")
                            .danger()
                            .on_click(kit::confirm("Remove this repository from the project? Its folder and its tickets stay.", move |cx| {
                                send(&remove_store, WorkbenchAction::RemoveRepository { project: project_id.clone(), repository: id.clone() }, cx)
                            })),
                    ),
            )
    });
    let remove = {
        let (store, id) = (store.clone(), project.id.clone());
        kit::confirm("Remove this project? Its folders and its tickets stay.", move |cx| send(&store, WorkbenchAction::RemoveProject(id.clone()), cx))
    };
    let (e_name, e_address, e_board) = (entity.clone(), entity.clone(), entity.clone());
    let renamed = fields::input_value(&p.name, cx).trim() != project.name;
    let board_dirty = board_changed(p, project, cx);
    let searches = match w.repo_folders.len() {
        0 => "Choose a folder that holds your repositories.".to_string(),
        1 => "Searches 1 folder.".to_string(),
        n => format!("Searches {n} folders."),
    };
    let check = w.github.board.get(&project.id);
    let line = |field: kit::TextField, button: Option<kit::Button>| div().flex().items_center().gap(px(8.)).child(div().flex_1().min_w_0().child(field)).children(button.map(|b| b.large()));
    div()
        .child(
            div().mb(px(24.)).child(kit::labelled(
                "Project name",
                line(kit::text_field(&p.name), renamed.then(|| kit::button("rename-project", "Rename").on_click(move |_, _, cx| e_name.update(cx, save_name)))),
            )),
        )
        .child(kit::settings_heading("Repositories", Some("Ready means the folder is on this PC. Nothing is downloaded or changed here.")))
        .when(project.repositories.is_empty(), |d| d.child(kit::help("No repositories yet. Find them on this PC, or add one by its GitHub address.").mb(px(16.))))
        .children(rows)
        .child(
            kit::settings_card()
                .mt(px(16.))
                .child(kit::section_title("Find on this PC").mb(px(8.)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(kit::button("find-repositories", if w.finding { "Searching" } else { "Find repositories" }).raised().icon(icons::SEARCH).working(w.finding).on_click(act(store, WorkbenchAction::FindRepositories)))
                        .when(!w.repo_folders.is_empty(), |d| d.child(kit::button("add-repo-folder", "Add folder").raised().disabled(w.finding).on_click(act(store, WorkbenchAction::ChooseFolder))))
                        .child(kit::help(searches).flex_1().min_w_0().cut()),
                )
                .when_some(w.found.clone().filter(|_| !w.finding), |d, found| d.child(found_list(view, project, &found, entity)))
                .child(div().mt(px(16.)).child(kit::labelled(
                    "GitHub address",
                    line(kit::text_field(&p.address), Some(kit::button("add-address", "Add").raised().on_click(move |_, _, cx| e_address.update(cx, add_address)))),
                ))),
        )
        .children(github_ui::repositories_card(view, state, project, entity, cx))
        .child(
            div()
                .mb(px(24.))
                .child(
                    kit::labelled(
                        "Board repository, optional",
                        line(kit::text_field(&p.board), board_dirty.then(|| kit::button("save-board-repository", "Save").on_click(move |_, _, cx| e_board.update(cx, save_board)))),
                    )
                    .help("Tickets will be shared there later. Use a private repository."),
                )
                .children(check.map(|check| {
                    let public = *check == crate::github::BoardCheck::Public;
                    kit::help(crate::github::board_text(check)).id("board-check").mt(px(4.)).when(public, |d| d.text_color(t::yellow()))
                })),
        )
        .child(div().pt(px(16.)).border_t_1().border_color(t::divider()).flex().child(kit::button("remove-project", "Remove project").danger().icon(icons::DELETE).disabled(state.stealth).on_click(remove)))
}

/// The search results, to tick and add.
fn found_list(view: &WorkspaceView, project: &Project, found: &[FoundRepository], entity: &Entity<WorkspaceView>) -> Div {
    if found.is_empty() {
        return kit::help("No repositories found in those folders.").mt(px(12.));
    }
    let picked = &view.projects.picked;
    let rows = found.iter().map(|f| {
        let added = project.repositories.iter().any(|r| r.path.as_ref() == Some(&f.path));
        let on = added || picked.contains(&f.path);
        let (e, path) = (entity.clone(), f.path.clone());
        let mut about = f.path.display().to_string();
        if let Some(github) = &f.github {
            about = format!("{github}, {about}");
        }
        if added {
            about = format!("In this project. {about}");
        }
        div().flex_none().child(kit::checkbox(SharedString::from(format!("found-{}", f.path.display())), on, one_line(&f.name)).help(about).disabled(added).on_change(move |_, _, cx| {
            e.update(cx, |v, cx| {
                if !v.projects.picked.remove(&path) {
                    v.projects.picked.insert(path.clone());
                }
                cx.notify();
            })
        }))
    });
    let chosen: Vec<FoundRepository> = found.iter().filter(|f| picked.contains(&f.path)).cloned().collect();
    let label = if chosen.is_empty() { "Add selected".to_string() } else { format!("Add selected ({})", chosen.len()) };
    div()
        .mt(px(16.))
        .child(div().id("found-repositories").flex().flex_col().gap(px(12.)).max_h(px(220.)).overflow_y_scroll().track_scroll(&view.projects.found_scroll).children(rows))
        .child(div().mt(px(12.)).flex().child(kit::button("add-found", label).primary().disabled(chosen.is_empty()).on_click(act(&view.store, WorkbenchAction::AddFound { project: project.id.clone(), found: chosen }))))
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
