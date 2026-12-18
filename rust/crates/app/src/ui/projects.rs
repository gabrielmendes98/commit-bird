//! The Projects page, and the workbench section of the settings page.
use std::collections::BTreeSet;
use std::path::PathBuf;

use copilot_core::workbench::settings::FOCUS_HOTKEY_DEFAULT;
use copilot_core::workbench::{FoundRepository, Project, Repository, WorkbenchSettings};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::AppState;
use crate::theme as t;
use crate::ui::board::empty_box;
use crate::ui::fields;
use crate::ui::github as github_ui;
use crate::ui::kit;
use crate::ui::probe::probe;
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

pub fn projects_page(view: &mut WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Div {
    let w = &state.workbench;
    let entity = cx.entity();
    let project = shown(&view.projects.open, w);
    let creating = view.projects.open == Open::New || w.projects.is_empty();
    let nav = w.projects.iter().map(|p| {
        let on = !creating && project.is_some_and(|shown| shown.id == p.id);
        let e = entity.clone();
        let id = p.id.clone();
        div()
            .id(SharedString::from(format!("project-{}", p.id)))
            .rounded(px(9.))
            .px(px(10.))
            .py(px(12.))
            .text_size(px(12.))
            .line_height(relative(1.5))
            .text_color(if on { white().into() } else { rgb(0xbcb1a8) })
            .when(on, |d| d.bg(rgb(0x3b3530)))
            .hover(|s| s.bg(rgb(0x3b3530)).text_color(white()))
            .cursor_pointer()
            .on_click(move |_, window, cx| e.update(cx, |v, cx| open(v, Open::Project(id.clone()), window, cx)))
            .child(div().truncate().child(one_line(&p.name)))
            .child(div().mt(px(2.)).text_size(px(10.)).text_color(rgb(0x96897e)).child(if p.repositories.len() == 1 { "1 repository".to_string() } else { format!("{} repositories", p.repositories.len()) }))
    });
    let body = match project {
        Some(project) if !creating => project_editor(view, project, w, &entity, state, cx),
        _ => new_project(view, w, &entity, cx),
    };
    div()
        .child(div().mb(px(18.)).child(kit::h1("Projects")).child(kit::subtitle("Group the repositories your tickets change or read.")))
        .child(github_ui::switcher_bar(view, state, cx))
        .child(
            div()
                .flex()
                .gap(px(28.))
                .min_h(px(480.))
                .child(
                    div()
                        .w(px(205.))
                        .flex_none()
                        .border_r_1()
                        .border_color(t::line())
                        .pr(px(16.))
                        .child(
                            kit::text_button("new-project", "＋ New project", None, false, {
                                let e = entity.clone();
                                Box::new(move |_, window, cx| e.update(cx, |v, cx| open(v, Open::New, window, cx)))
                            })
                            .justify_start()
                            .px(px(10.)),
                        )
                        .child(div().id("project-list").mt(px(18.)).max_h(px(520.)).overflow_y_scroll().track_scroll(&view.projects.list_scroll).flex().flex_col().gap(px(4.)).children(nav)),
                )
                .child(div().flex_1().min_w_0().child(body)),
        )
}

fn new_project(view: &WorkspaceView, w: &WorkbenchState, entity: &Entity<WorkspaceView>, cx: &App) -> Div {
    let e_save = entity.clone();
    let e_cancel = entity.clone();
    let blank = fields::input_value(&view.projects.name, cx).trim().is_empty();
    div()
        .when(w.projects.is_empty(), |d| d.child(empty_box("◫", "No projects yet", "A project names the repositories that belong together. Tickets say which of them they change.", None).mb(px(25.))))
        .child(div().mb(px(18.)).text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child("New project"))
        .child(kit::field("Project name", fields::input_el(&view.projects.name)).mb(px(17.)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(kit::primary_button("create-project", "Create project", None, blank, Box::new(move |_, _, cx| e_save.update(cx, save_name))))
                .when(!w.projects.is_empty(), |d| {
                    d.child(kit::text_button("cancel-project", "Cancel", None, false, Box::new(move |_, window, cx| e_cancel.update(cx, |v, cx| open(v, Open::First, window, cx)))))
                }),
        )
}

/// "Ready" or "Not on this PC", in words.
fn ready_badge(ready: Option<bool>) -> Div {
    let (border, bg, text, mark, label) = match ready {
        Some(true) => (t::badge_border(), t::badge_bg(), t::badge_text(), "✓", "Ready"),
        Some(false) => (t::warning_border(), t::warning_bg(), t::warning_text(), "○", "Not on this PC"),
        None => (t::line(), t::card(), t::muted(), "…", "Checking"),
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(5.))
        .text_size(px(11.))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(text)
        .rounded(px(6.))
        .px(px(8.))
        .py(px(5.))
        .child(div().font_family("Segoe UI Symbol").child(mark))
        .child(label)
}

fn repository_about(r: &Repository) -> String {
    let path = r.path.as_ref().map(|p| p.display().to_string());
    match (&r.github, path) {
        (Some(github), Some(path)) => format!("{github} · {path}"),
        (Some(text), None) => text.clone(),
        (None, Some(text)) => text,
        (None, None) => String::new(),
    }
}

fn project_editor(view: &WorkspaceView, project: &Project, w: &WorkbenchState, entity: &Entity<WorkspaceView>, state: &AppState, cx: &App) -> Div {
    let store = &view.store;
    let p = &view.projects;
    let rows = project.repositories.iter().map(|r| {
        let store = store.clone();
        let (project_id, id) = (project.id.clone(), r.id.clone());
        let (choose_store, choose_project, choose_id) = (store.clone(), project.id.clone(), r.id.clone());
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .bg(t::file_row())
            .border_1()
            .border_color(t::line())
            .rounded(px(10.))
            .px(px(15.))
            .py(px(12.))
            .mb(px(9.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(12.)).font_weight(FontWeight(550.)).truncate().child(one_line(&r.name)))
                    .child(div().mt(px(5.)).text_size(px(11.)).text_color(t::muted()).truncate().child(repository_about(r)))
                    .children(github_ui::access_lines(r).into_iter().map(|line| div().mt(px(3.)).text_size(px(11.)).line_height(relative(1.45)).text_color(t::muted()).child(line))),
            )
            .when(w.is_ready(r) == Some(false), |d| {
                d.child(kit::secondary_button(
                    SharedString::from(format!("choose-folder-{}", r.id)),
                    "Choose folder",
                    None,
                    false,
                    act(&choose_store, WorkbenchAction::ChooseRepositoryFolder { project: choose_project, repository: choose_id }),
                )
                .px(px(11.))
                .py(px(6.))
                .relative()
                .child(probe(format!("chooseFolder{}", r.name))))
            })
            // A fixed place, so the states line up from row to row.
            .child(div().flex_none().w(px(112.)).flex().justify_end().child(ready_badge(w.is_ready(r))))
            .child(kit::danger_button(
                SharedString::from(format!("remove-repo-{}", r.id)),
                "Remove",
                false,
                false,
                kit::confirm("Remove this repository from the project? Its folder and its tickets stay.", move |cx| {
                    send(&store, WorkbenchAction::RemoveRepository { project: project_id.clone(), repository: id.clone() }, cx)
                }),
            ))
    });
    let remove = {
        let store = store.clone();
        let id = project.id.clone();
        kit::confirm("Remove this project? Its folders and its tickets stay.", move |cx| send(&store, WorkbenchAction::RemoveProject(id.clone()), cx))
    };
    let (e_name, e_address, e_board) = (entity.clone(), entity.clone(), entity.clone());
    let renamed = fields::input_value(&p.name, cx).trim() != project.name;
    let board_dirty = board_changed(p, project, cx);
    div()
        .child(
            kit::field(
                "Project name",
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(fields::input_el(&p.name).flex_1())
                    .when(renamed, |d| d.child(kit::secondary_button("rename-project", "Rename", None, false, Box::new(move |_, _, cx| e_name.update(cx, save_name))))),
            )
            .mb(px(25.)),
        )
        .child(kit::settings_heading("Repositories", Some("Ready means the folder is on this PC. Nothing is downloaded or changed here.")))
        .when(project.repositories.is_empty(), |d| d.child(div().mb(px(18.)).text_size(px(12.)).text_color(rgb(0x8b7b6e)).child("No repositories yet. Find them on this PC, or add one by its GitHub address.")))
        .children(rows)
        .child(
            kit::settings_card()
                .mt(px(18.))
                .child(div().mb(px(9.)).text_size(px(12.)).font_weight(FontWeight::MEDIUM).child("Find on this PC"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(kit::secondary_button("find-repositories", if w.finding { "Searching…" } else { "Find repositories" }, None, w.finding, act(store, WorkbenchAction::FindRepositories)))
                        .when(!w.repo_folders.is_empty(), |d| d.child(kit::secondary_button("add-repo-folder", "Add folder", None, w.finding, act(store, WorkbenchAction::ChooseFolder))))
                        .child(div().flex_1().min_w_0().text_size(px(11.)).text_color(t::muted()).truncate().child(match w.repo_folders.len() {
                            0 => "Choose a folder that holds your repositories.".to_string(),
                            1 => "Searches 1 folder.".to_string(),
                            n => format!("Searches {n} folders."),
                        })),
                )
                .when_some(w.found.clone().filter(|_| !w.finding), |d, found| d.child(found_list(view, project, &found, entity)))
                .child(
                    kit::field(
                        "GitHub address",
                        div().flex().items_center().gap(px(10.)).child(fields::input_el(&p.address).flex_1()).child(kit::secondary_button("add-address", "Add", None, false, Box::new(move |_, _, cx| e_address.update(cx, add_address)))),
                    )
                    .mt(px(17.)),
                ),
        )
        .children(github_ui::repositories_card(view, state, project, entity, cx))
        .child(
            kit::field(
                "Board repository, optional",
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(fields::input_el(&p.board).flex_1())
                    .when(board_dirty, |d| d.child(kit::secondary_button("save-board-repository", "Save", None, false, Box::new(move |_, _, cx| e_board.update(cx, save_board))))),
            )
            .child(kit::small_hint("Tickets will be shared there later. Use a private repository."))
            .children(w.github.board.get(&project.id).map(|check| div().id("board-check").mt(px(6.)).text_size(px(11.)).line_height(relative(1.5)).text_color(if *check == crate::github::BoardCheck::Public { t::warning_text() } else { t::muted() }).child(crate::github::board_text(check))))
            .mb(px(20.)),
        )
        .child(div().border_t_1().border_color(t::line()).py(px(14.)).child(kit::danger_button("remove-project", "Remove project", false, state.stealth, remove)))
}

/// The search results, to tick and add.
fn found_list(view: &WorkspaceView, project: &Project, found: &[FoundRepository], entity: &Entity<WorkspaceView>) -> Div {
    if found.is_empty() {
        return div().mt(px(14.)).text_size(px(11.)).text_color(t::muted()).child("No repositories found in those folders.");
    }
    let picked = &view.projects.picked;
    let rows = found.iter().map(|f| {
        let added = project.repositories.iter().any(|r| r.path.as_ref() == Some(&f.path));
        let on = added || picked.contains(&f.path);
        let e = entity.clone();
        let path = f.path.clone();
        let mut about = f.path.display().to_string();
        if let Some(github) = &f.github {
            about = format!("{github} · {about}");
        }
        div()
            .id(SharedString::from(format!("found-{}", f.path.display())))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .py(px(7.))
            .when(added, |d| d.opacity(0.55))
            .when(!added, |d| {
                d.cursor_pointer().on_click(move |_, _, cx| {
                    e.update(cx, |v, cx| {
                        if !v.projects.picked.remove(&path) {
                            v.projects.picked.insert(path.clone());
                        }
                        cx.notify();
                    })
                })
            })
            .child(kit::checkbox_square(on, 13.).flex_none())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(12.)).text_color(t::inline_check()).truncate().child(one_line(&f.name)))
                    .child(div().mt(px(2.)).text_size(px(11.)).text_color(t::muted()).truncate().child(about)),
            )
            .when(added, |d| d.child(div().flex_none().text_size(px(10.)).text_color(t::muted()).child("In this project")))
    });
    let chosen: Vec<FoundRepository> = found.iter().filter(|f| picked.contains(&f.path)).cloned().collect();
    let label = if chosen.is_empty() { "Add selected".to_string() } else { format!("Add selected ({})", chosen.len()) };
    div()
        .mt(px(14.))
        .child(div().id("found-repositories").flex().flex_col().max_h(px(220.)).overflow_y_scroll().track_scroll(&view.projects.found_scroll).children(rows))
        .child(div().mt(px(10.)).flex().child(kit::primary_button("add-found", label, None, chosen.is_empty(), act(&view.store, WorkbenchAction::AddFound { project: project.id.clone(), found: chosen }))))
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
        WorkbenchSettings { focus_hotkey: fields::input_value(&self.hotkey, cx), repo_folders: self.folders.clone(), active_workspace: None, sessions_folder: None }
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
    let rows = form.folders.iter().enumerate().map(|(index, folder)| {
        let e = entity.clone();
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .bg(t::file_row())
            .border_1()
            .border_color(t::line())
            .rounded(px(10.))
            .px(px(15.))
            .py(px(8.))
            .mb(px(9.))
            .child(div().flex_1().min_w_0().text_size(px(12.)).font_weight(FontWeight::NORMAL).truncate().child(folder.display().to_string()))
            .child(
                kit::text_button(
                    SharedString::from(format!("remove-folder-{index}")),
                    "Remove",
                    None,
                    false,
                    Box::new(move |_, _, cx| {
                        e.update(cx, |v, cx| {
                            if index < v.settings.workbench.folders.len() {
                                v.settings.workbench.folders.remove(index);
                            }
                            cx.notify();
                        })
                    }),
                )
                .text_size(px(11.)),
            )
    });
    kit::settings_card()
        .child(kit::settings_heading(
            "Board and Meeting focus",
            Some("Meeting focus hides Board and Projects and holds their messages. It is on while you listen, and the shortcut switches it on in every app. To disable the shortcut, clear its field."),
        ))
        .child(
            kit::field("Meeting focus shortcut", fields::input_el(&form.hotkey)).mb(px(17.)).child(
                kit::text_button("reset-FOCUS_HOTKEY", "Reset", None, false, Box::new(move |_, window, cx| reset.update(cx, |i, cx| i.set_value(FOCUS_HOTKEY_DEFAULT, window, cx)))).self_start(),
            ),
        )
        .child(
            kit::field("Repository folders", div().flex().flex_col().children(rows))
                .child(kit::small_hint("Find repositories on the Projects page searches these folders."))
                .child(kit::secondary_button("settings-add-folder", "Add folder", None, false, Box::new(move |_, window, cx| choose_folders(&entity, window, cx))).self_start()),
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
