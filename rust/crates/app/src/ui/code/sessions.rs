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
use gpui_kit::component::input::InputEvent;
use gpui_kit::*;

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
    let input = fields::new_input(&initial, &default, false, window, cx);
    let (store, id) = (store.clone(), id.to_owned());
    let submit = {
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
            } else {
                ProjectSession::Create { from: id.clone(), name }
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
        let hint = if rename {
            "Only the session name changes."
        } else {
            "This session has its own terminals and layout. All sessions here edit the same files."
        };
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
                    .child(kit::help(hint)),
            )
            .action(
                kit::button("save-session", if rename { "Save name" } else { "Create session" })
                    .primary()
                    .probe("saveSession")
                    .disabled(error.is_some())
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
            .body(kit::help("The project files and other sessions will stay in place."))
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
        .on_click(move |_, window, cx| new_session(&store, &id, window, cx));
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(kit::small("Session"))
        .child(switch)
        .child(div().h(px(16.)).w(px(1.)).bg(t::divider()).mx(px(4.)))
        .child(new)
}
