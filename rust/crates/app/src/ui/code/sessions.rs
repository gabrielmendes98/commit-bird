//! The session menu works with the sidebar hidden, including in Focus view.
use super::page::code;
use crate::{
    controller::Store,
    theme::{self as t, TypeStyles as _},
    ui::{
        desktop, fields,
        kit::{self, icons},
        workspace::WorkspaceView,
    },
    workbench::code::{CodeAction, CodeLocation, CodeState, ProjectFolder, ProjectSession},
};
use commit_bird_platform::git::{Cancel, Git, ParallelTree};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const EDIT: &str = "edit-project-session";
const CLOSE: &str = "close-project-session";

fn dispatch(store: &Entity<Store>, action: ProjectSession, cx: &mut App) {
    Store::dispatch(store, code(CodeAction::ProjectSession(action)), cx);
}

fn bind_name_input(
    input: &Entity<InputState>,
    enter: impl Fn(String, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let handle = window.window_handle();
    cx.subscribe(input, move |input, event: &InputEvent, cx| {
        let _ = handle.update(cx, |_, window, cx| match event {
            InputEvent::PressEnter { .. } => enter(fields::input_value(&input, cx), window, cx),
            InputEvent::Change => window.refresh(),
            _ => {}
        });
    })
    .detach();
}

pub(crate) fn new_session(store: &Entity<Store>, id: &str, window: &mut Window, cx: &mut App) {
    let w = &store.read(cx).state.workbench;
    let Some(folder) = w.code.folder(id) else { return };
    let default = w.code.next_session_name(folder);
    let isolated = Rc::new(Cell::new(true));
    let check = Rc::new(RefCell::new(None));
    {
        let (repo, result, mode) = (folder.folder.clone(), check.clone(), isolated.clone());
        window
            .spawn(cx, async move |cx| {
                let parent = cx
                    .background_executor()
                    .spawn(async move {
                        let git = Git::new(Git::find().ok_or("Install Git for isolated workspaces, or choose Shared.")?);
                        ParallelTree::parent(&git, &repo, &Cancel::new())
                    })
                    .await;
                if parent.is_err() {
                    mode.set(false);
                }
                *result.borrow_mut() = Some(parent);
                let _ = cx.update(|w, _| w.refresh());
            })
            .detach();
    }
    let input = fields::new_input("", &default, false, window, cx);
    let (store, id) = (store.clone(), id.to_owned());
    let submit = {
        let (isolated, check) = (isolated.clone(), check.clone());
        let (store, id, default) = (store.clone(), id.clone(), default.clone());
        move |value: String, window: &mut Window, cx: &mut App| {
            let state = &store.read(cx).state;
            let c = &state.workbench.code;
            let Some(f) = c.folder(&id) else { return };
            let name = if value.trim().is_empty() {
                default.clone()
            } else {
                value.trim().to_owned()
            };
            if state.focus_active() || state.stealth || c.session_name_error(f, &name, false).is_some() {
                return;
            }
            let action = if isolated.get() {
                let Some(Ok((parent, base))) = check.borrow().clone() else { return };
                ProjectSession::Isolate {
                    from: id.clone(),
                    auto_name: value.trim().is_empty(),
                    name,
                    parent,
                    base,
                }
            } else {
                ProjectSession::Create { from: id.clone(), name, auto_name: value.trim().is_empty() }
            };
            kit::close_dialog(EDIT, window, cx);
            dispatch(&store, action, cx);
        }
    };
    bind_name_input(&input, submit.clone(), window, cx);
    kit::open_dialog(EDIT, window, cx, move |_, cx| {
        let state = &store.read(cx).state;
        let w = &state.workbench;
        let dialog = kit::dialog("New session");
        let Some(f) = w
            .code
            .folder(&id)
            .filter(|f| f.workspace == w.active_workspace && !state.focus_active() && !state.stealth)
        else {
            return dialog.sentence("Return to the project to manage its sessions.").done("Close");
        };
        let title = w.project(&f.project).map(|p| p.name.clone()).unwrap_or_default();
        let value = fields::input_value(&input, cx);
        let name = if value.trim().is_empty() { &default } else { &value };
        let error = w.code.session_name_error(f, name, false);
        let (input, submit) = (input.clone(), submit.clone());
        let field = kit::text_field(&input).label("Session name").error(error).probe("sessionName");
        let checked = check.borrow();
        let available = matches!(&*checked, Some(Ok(_)));
        let hint = if isolated.get() {
            match &*checked {
                Some(Ok((parent, base))) => format!(
                    "Start a new branch from {parent} at {}. Uncommitted edits stay in the original folder. Review and merge here when ready.",
                    &base[..8]
                ),
                _ => "Checking the parent branch…".into(),
            }
        } else if let Some(Err(reason)) = &*checked {
            format!("{reason} Shared sessions edit the same files.")
        } else {
            "Separate terminals in the original folder. Changes are immediately visible to every shared session.".into()
        };
        let (choose, share) = (isolated.clone(), isolated.clone());
        let modes = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                kit::button("workspace-isolated", "Isolated workspace")
                    .quiet()
                    .on(isolated.get())
                    .disabled(!available)
                    .probe("modeIsolated")
                    .on_click(move |_, w, _| {
                        choose.set(true);
                        w.refresh()
                    }),
            )
            .child(
                kit::button("workspace-shared", "Shared")
                    .quiet()
                    .on(!isolated.get())
                    .probe("modeShared")
                    .on_click(move |_, w, _| {
                        share.set(false);
                        w.refresh()
                    }),
            );
        dialog
            .focus_first(input.read(cx).focus_handle(cx))
            .body(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(div().type_heading().text_color(t::strong()).child(title))
                    .child(kit::small(f.folder.display().to_string()))
                    .child(field)
                    .child(kit::small("Leave the name blank to use your first coding request."))
                    .child(modes)
                    .child(kit::help(hint)),
            )
            .action(
                kit::button("save-session", "Create session")
                    .primary()
                    .probe("saveSession")
                    .disabled(error.is_some() || w.code.project_job.is_some() || (isolated.get() && !available))
                    .on_click(move |_, window, cx| submit(fields::input_value(&input, cx), window, cx)),
            )
    });
}

/// The same actions are available from the session picker, sidebar and terminal tabs.
/// Capture the exact session, even when the person right-clicks a background row.
pub(super) fn actions(store: &Entity<Store>, owner: &str, target: &CodeLocation) -> Vec<kit::MenuEntry> {
    let probe = if matches!(target, CodeLocation::Session(_)) { "menuCloseSession" } else { "closeSession" };
    let pick = |deleting: bool| {
        let (store, owner, target) = (store.clone(), owner.to_owned(), target.clone());
        move |window: &mut Window, cx: &mut App| {
            if !desktop::prepare_code(&store, &owner, Some(&target), cx) { return; }
            if !deleting {
                rename(&store, &target, window, cx);
                return;
            }
            match &target {
                CodeLocation::Folder(id) => close(store.clone(), id.clone(), window, cx),
                CodeLocation::Session(id) => Store::dispatch(&store, code(CodeAction::AskClose(id.clone())), cx),
                _ => {}
            }
        }
    };
    vec![
        kit::menu_row("Rename session").icon(icons::EDIT).probe("renameSession").on_pick(pick(false)).into(),
        kit::menu_row("Delete session…").icon(icons::DELETE).danger().probe(probe).on_pick(pick(true)).into(),
    ]
}

pub(crate) fn context_menu(store: &Entity<Store>, owner: &str, target: CodeLocation, tab: Option<&str>, child: impl IntoElement) -> Div {
    let container = div().relative().flex_none().child(child);
    let id = match &target {
        CodeLocation::Folder(id) | CodeLocation::Session(id) => id,
        _ => return container, // A ticket plan has no session to manage yet.
    };
    let anchor: ElementId = SharedString::from(match tab {
        Some(tab) => format!("tab-actions-{tab}"),
        None => format!("session-actions-{id}"),
    }).into();
    let (store, owner, tab) = (store.clone(), owner.to_owned(), tab.map(str::to_owned));
    container.child(kit::anchor(anchor.clone())).on_mouse_down(MouseButton::Right, move |_, window, cx| {
        cx.stop_propagation();
        let mut rows = Vec::new();
        if let Some(tab) = &tab {
            let (store, tab) = (store.clone(), tab.clone());
            rows.push(kit::menu_row("Close terminal").icon(icons::CLOSE).probe("menuCloseTab")
                .on_pick(move |_, cx| Store::dispatch(&store, code(CodeAction::CloseTab { id: tab.clone(), confirmed: false }), cx)).into());
            rows.push(kit::menu_separator());
        }
        rows.extend(actions(&store, &owner, &target));
        kit::open_menu(anchor.clone(), Some(204.), rows, window, cx);
    })
}

fn rename(store: &Entity<Store>, target: &CodeLocation, window: &mut Window, cx: &mut App) {
    let w = &store.read(cx).state.workbench;
    let (initial, detail, hint) = match target {
        CodeLocation::Folder(id) => {
            let Some(f) = w.code.folder(id) else { return };
            (f.name.clone(), f.path().display().to_string(), "Only the session name changes.")
        }
        CodeLocation::Session(id) => {
            let Some(session) = w.code.session(id) else { return };
            let Some(ticket) = w.session_ticket(session) else { return };
            (session.display_name.as_ref().unwrap_or(&ticket.title).clone(), format!("#{} {}", ticket.number, ticket.title),
                "The board ticket stays unchanged. Clear the name to use the ticket title again.")
        }
        _ => return,
    };
    let (store, target, owner) = (store.clone(), target.clone(), w.active_workspace.clone());
    let input = fields::new_input(&initial, "Session name", false, window, cx);
    input.update(cx, |input, cx| input.select_all(window, cx));
    let validate = move |store: &Entity<Store>, value: &str, cx: &App| -> Result<CodeAction, &'static str> {
        let state = &store.read(cx).state;
        let w = &state.workbench;
        if state.focus_active() || state.stealth || state.work_locked() || w.active_workspace != owner || !target.available(w, &owner) {
            return Err("Reopen this session to rename it.");
        }
        let name = value.trim().to_owned();
        match &target {
            CodeLocation::Folder(id) => {
                let folder = w.code.folder(id).ok_or("Session unavailable.")?;
                if let Some(error) = w.code.session_name_error(folder, &name, true) { return Err(error); }
                if w.code.project_job.is_some() { return Err("Wait for the current session operation to finish."); }
                Ok(CodeAction::ProjectSession(ProjectSession::Rename { id: id.clone(), name }))
            }
            CodeLocation::Session(id) => {
                if !name.is_empty() && let Some(error) = CodeState::name_error(&name) { return Err(error); }
                Ok(CodeAction::RenameTicketSession { id: id.clone(), name })
            }
            _ => Err("Session unavailable."),
        }
    };
    let submit = {
        let (store, validate) = (store.clone(), validate.clone());
        move |name: String, window: &mut Window, cx: &mut App| {
            let Ok(action) = validate(&store, &name, cx) else { return };
            kit::close_dialog(EDIT, window, cx);
            Store::dispatch(&store, code(action), cx);
        }
    };
    bind_name_input(&input, submit.clone(), window, cx);
    kit::open_dialog(EDIT, window, cx, move |_, cx| {
        let error = validate(&store, &fields::input_value(&input, cx), cx).err();
        let (input, submit) = (input.clone(), submit.clone());
        kit::dialog("Rename session")
            .focus_first(input.read(cx).focus_handle(cx))
            .body(div().flex().flex_col().gap(px(12.))
                .child(kit::small(detail.clone()))
                .child(kit::text_field(&input).label("Session name").error(error).probe("sessionName"))
                .child(kit::help(hint)))
            .action(kit::button("save-session", "Save name").primary().probe("saveSession").disabled(error.is_some())
                .on_click(move |_, window, cx| submit(fields::input_value(&input, cx), window, cx)))
    });
}

fn close(store: Entity<Store>, id: String, window: &mut Window, cx: &mut App) {
    kit::open_dialog(CLOSE, window, cx, move |_, cx| {
        let state = &store.read(cx).state;
        let w = &state.workbench;
        let Some(f) = w
            .code
            .folder(&id)
            .filter(|f| f.workspace == w.active_workspace && !state.focus_active() && !state.stealth)
        else {
            return kit::dialog("Delete session")
                .sentence("Return to the project to manage its sessions.")
                .done("Close");
        };
        let tabs = w.code.tabs_of(&id);
        let running = tabs.iter().filter(|t| t.running || t.starting).count();
        let detail = if running > 0 {
            format!(
                "This will stop {running} running terminal{} and remove all saved tabs in this session. Save your work first.",
                if running == 1 { "" } else { "s" }
            )
        } else {
            "This will remove the session and its saved tabs.".to_string()
        };
        let (store, id) = (store.clone(), id.clone());
        kit::dialog(format!("Delete “{}”?", f.name))
            .sentence(detail)
            .body(kit::help(if f.isolated.is_some() && matches!(f.path().try_exists(),Ok(false)){
                "The worktree is missing. All Git branches will stay in place."
            }else if f.isolated.is_some(){
                "Only a clean worktree and its merged session branch will be removed. Unmerged commits, local edits and ignored files keep the session open."
            } else { "The project files and other sessions will stay in place." }))
            .action(
                kit::button("close-project-session", "Delete session")
                    .danger()
                    .probe("confirmCloseSession")
                    .on_click(move |_, window, cx| {
                        kit::close_dialog(CLOSE, window, cx);
                        dispatch(&store, ProjectSession::Close(id.clone()), cx);
                    }),
            )
    });
}

pub(super) fn bar(view: &WorkspaceView, c: &CodeState, f: &ProjectFolder) -> Div {
    let (store, id) = (view.store.clone(), f.id.clone());
    let names = c
        .folders
        .iter()
        .filter(|other| other.same_checkout(f))
        .map(|other| (other.id.clone(), other.name.clone()))
        .collect::<Vec<_>>();
    let label = if f.name.chars().count() > 25 {
        format!("{}…", f.name.chars().take(24).collect::<String>())
    } else {
        f.name.clone()
    };
    let owner = f.workspace.clone();
    let switch = kit::button("session-switch", label)
        .quiet()
        .probe("sessionSwitch")
        .tip(kit::Tip::new(f.name.clone()))
        .menu(move |_, _| {
            let mut items: Vec<kit::MenuEntry> = names
                .iter()
                .map(|(key, name)| {
                    let (s, key) = (store.clone(), key.clone());
                    kit::menu_row(name.clone())
                        .checked(id == key)
                        .probe(format!("selectSession-{key}"))
                        .on_pick(move |_, cx| dispatch(&s, ProjectSession::Open(key.clone()), cx))
                        .into()
                })
                .collect();
            items.push(kit::menu_separator());
            items.extend(actions(&store, &owner, &CodeLocation::Folder(id.clone())));
            items
        });
    let (store, id) = (view.store.clone(), f.id.clone());
    let new = kit::button("new-subsession", "New session")
        .icon(icons::ADD)
        .quiet()
        .probe("newSubSession")
        .disabled(c.project_job.is_some())
        .on_click(move |_, window, cx| new_session(&store, &id, window, cx));
    let status = c.project_status(&f.id);
    let mode = f
        .isolated
        .as_ref()
        .map_or_else(|| "Shared".into(), |i| format!("Isolated · {}", i.parent));
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(switch)
        .child(div().h(px(16.)).w(px(1.)).bg(t::divider()).mx(px(4.)))
        .child(new)
        .child(kit::small(format!("{mode}  ·  {status}")).flex_1().min_w_0().truncate().ml(px(6.)))
        .when(f.isolated.is_some(), |d| {
            d.child(super::local::merge_button(view, f).disabled(c.project_job.is_some()))
        })
}
