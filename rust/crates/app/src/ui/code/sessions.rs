//! The session menu works with the sidebar hidden, including in Focus view.
use super::page::code;
use crate::{
    controller::Store,
    theme::{self as t, TypeStyles as _},
    ui::{
        fields,
        kit::{self, icons},
        workspace::WorkspaceView,
    },
    workbench::code::{CodeAction, CodeState, ProjectFolder, ProjectSession},
};
use commit_bird_platform::git::{Cancel, Git, ParallelTree};
use gpui_kit::component::input::InputEvent;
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

pub(crate) fn new_session(store: &Entity<Store>, id: &str, window: &mut Window, cx: &mut App) {
    edit(store, id, false, window, cx);
}

fn edit(store: &Entity<Store>, id: &str, rename: bool, window: &mut Window, cx: &mut App) {
    let w = &store.read(cx).state.workbench;
    let Some(folder) = w.code.folder(id) else { return };
    let default = if rename { String::new() } else { w.code.next_session_name(folder) };
    let initial = if rename { folder.name.clone() } else { String::new() };
    let isolated = Rc::new(Cell::new(!rename));
    let check = Rc::new(RefCell::new(None));
    if !rename {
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
    let input = fields::new_input(&initial, &default, false, window, cx);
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
            if state.focus_active() || state.stealth || c.session_name_error(f, &name, rename).is_some() {
                return;
            }
            let action = if rename {
                ProjectSession::Rename { id: id.clone(), name }
            } else if isolated.get() {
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
    let (handle, enter) = (window.window_handle(), submit.clone());
    cx.subscribe(&input, move |input, event: &InputEvent, cx| {
        let _ = handle.update(cx, |_, window, cx| match event {
            InputEvent::PressEnter { .. } => enter(fields::input_value(&input, cx), window, cx),
            InputEvent::Change => window.refresh(),
            _ => {}
        });
    })
    .detach();
    kit::open_dialog(EDIT, window, cx, move |_, cx| {
        let state = &store.read(cx).state;
        let w = &state.workbench;
        let dialog = kit::dialog(if rename { "Rename session" } else { "New session" });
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
        let error = w.code.session_name_error(f, name, rename);
        let (input, submit) = (input.clone(), submit.clone());
        let field = kit::text_field(&input).label("Session name").error(error).probe("sessionName");
        let checked = check.borrow();
        let available = matches!(&*checked, Some(Ok(_)));
        let hint = if rename {
            "Only the session name changes.".to_string()
        } else if isolated.get() {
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
                    .child(kit::small(if rename { f.path() } else { &f.folder }.display().to_string()))
                    .child(field)
                    .when(!rename, |d| d.child(kit::small("Leave the name blank to use your first coding request.")).child(modes))
                    .child(kit::help(hint)),
            )
            .action(
                kit::button("save-session", if rename { "Save name" } else { "Create session" })
                    .primary()
                    .probe("saveSession")
                    .disabled(error.is_some() || w.code.project_job.is_some() || (isolated.get() && !available))
                    .on_click(move |_, window, cx| submit(fields::input_value(&input, cx), window, cx)),
            )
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
            return kit::dialog("Close session")
                .sentence("Return to the project to manage its sessions.")
                .done("Close");
        };
        let tabs = w.code.tabs_of(&id);
        let running = tabs.iter().filter(|t| t.running || t.starting).count();
        let detail = if running > 0 {
            format!(
                "This will stop the programs in {running} running terminal{} and remove this session. Save any work in those terminals first.",
                if running == 1 { "" } else { "s" }
            )
        } else {
            "This will remove the session and its saved tabs.".to_string()
        };
        let (store, id) = (store.clone(), id.clone());
        kit::dialog(format!("Close “{}”?", f.name))
            .sentence(detail)
            .body(kit::help(if f.isolated.is_some() && matches!(f.path().try_exists(),Ok(false)){
                "This worktree is missing. Closing forgets the session and leaves any Git branches intact."
            }else if f.isolated.is_some(){
                "Only a clean worktree and its merged session branch will be removed. Unmerged commits, local edits and ignored files keep the session open."
            } else { "The project files and other sessions will stay in place." }))
            .action(
                kit::button("close-project-session", "Close session")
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
            let (s, key) = (store.clone(), id.clone());
            items.push(kit::menu_separator());
            items.push(
                kit::menu_row("Rename session")
                    .icon(icons::EDIT)
                    .probe("renameSession")
                    .on_pick(move |w, cx| edit(&s, &key, true, w, cx))
                    .into(),
            );
            let (s, key) = (store.clone(), id.clone());
            items.push(
                kit::menu_row("Close session")
                    .icon(icons::CLOSE)
                    .danger()
                    .probe("closeSession")
                    .on_pick(move |w, cx| close(s.clone(), key.clone(), w, cx))
                    .into(),
            );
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
