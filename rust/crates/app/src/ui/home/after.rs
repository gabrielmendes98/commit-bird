//! What happens when the meeting ends: the project that gets its draft tickets.
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, icons};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, one_line};

const TITLE: &str = "When this meeting ends, create tickets for";
const NONE: &str = "No tickets";

/// The choices with the one that is taken. `None` without a project in this workspace.
fn choices(state: &AppState) -> Option<(Vec<(Option<String>, String)>, usize)> {
    let w = &state.workbench;
    let workspace = w.listening_destination();
    let chosen = w.auto_project_in(&workspace.id).map(|p| p.id.clone());
    let mut choices = vec![(None, NONE.to_string())];
    for project in w.all_projects.iter() {
        if state.session_open() && project.workspace != workspace.id { continue; }
        let mut label = one_line(&project.name);
        if w.all_projects.iter().any(|p| p.id != project.id && p.name == project.name) {
            label = format!("{} / {label}", one_line(&w.workspace(&project.workspace).name));
        }
        choices.push((Some(project.id.clone()), label));
    }
    let at = choices.iter().position(|(id, _)| *id == chosen).unwrap_or(0);
    (choices.len() > 1).then_some((choices, at))
}

fn rows(store: &Entity<Store>, choices: &[(Option<String>, String)], at: usize) -> Vec<kit::MenuEntry> {
    let row = |(n, (id, name)): (usize, &(Option<String>, String))| {
        let (store, id) = (store.clone(), id.clone());
        kit::menu_row(name.clone()).checked(n == at).probe(format!("autoTickets{n}"))
            .on_pick(move |_, cx| {
                if let Some(project) = &id {
                    let state = &store.read(cx).state;
                    let Some(owner) = state.workbench.all_projects.iter().find(|p| p.id == *project).map(|p| p.workspace.clone()) else { return };
                    if !state.session_open() && owner != state.workbench.active_workspace {
                        Store::dispatch(&store, Action::Workbench(WorkbenchAction::SelectWorkspace(owner.clone())), cx);
                        if store.read(cx).state.workbench.active_workspace != owner { return; }
                    }
                }
                Store::dispatch(&store, Action::Workbench(WorkbenchAction::SetAutoTickets(id.clone())), cx)
            }).into()
    };
    choices.iter().enumerate().map(row).collect()
}

/// Meeting files stay local regardless of the optional ticket destination.
pub(super) fn destination(_view: &WorkspaceView, _state: &AppState) -> Div {
    div().flex().justify_center().child(kit::help("Saved meetings stay on this device."))
}

/// Under the source of the sound, before anything was asked.
pub(super) fn line(view: &WorkspaceView, state: &AppState) -> Option<Div> {
    let (choices, at) = choices(state)?;
    let (store, label) = (view.store.clone(), choices[at].1.clone());
    let button = kit::button("auto-tickets", label).quiet().icon(icons::BOARD).tip(kit::Tip::new(TITLE).line("They are drafts on the Board. You publish and approve them."))
        .probe("autoTickets").menu(move |_, _| rows(&store, &choices, at));
    Some(div().mt(px(6.)).flex().flex_wrap().items_center().justify_center().gap(px(4.)).child(div().type_label().text_color(t::help()).child(TITLE)).child(button))
}

/// In the header when there are messages or a meeting on the page.
pub(super) fn tool(view: &WorkspaceView, state: &AppState) -> Option<kit::IconButton> {
    let (choices, at) = choices(state)?;
    let store = view.store.clone();
    let tip = format!("{} · {TITLE}: {}", state.workbench.listening_destination().name, choices[at].1);
    Some(kit::icon_button("auto-tickets", icons::BOARD, tip).on(at > 0).probe("autoTickets").menu(move |_, _| rows(&store, &choices, at)))
}
