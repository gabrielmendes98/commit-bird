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
    let chosen = w.auto_project().map(|p| p.id.clone());
    let mut choices = vec![(None, NONE.to_string())];
    choices.extend(w.projects_in(&w.active().id).into_iter().map(|p| (Some(p.id.clone()), one_line(&p.name))));
    let at = choices.iter().position(|(id, _)| *id == chosen).unwrap_or(0);
    (choices.len() > 1).then_some((choices, at))
}

fn rows(store: &Entity<Store>, choices: &[(Option<String>, String)], at: usize) -> Vec<kit::MenuEntry> {
    let row = |(n, (id, name)): (usize, &(Option<String>, String))| {
        let (store, id) = (store.clone(), id.clone());
        kit::menu_row(name.clone()).checked(n == at).probe(format!("autoTickets{n}"))
            .on_pick(move |_, cx| Store::dispatch(&store, Action::Workbench(WorkbenchAction::SetAutoTickets(id.clone())), cx)).into()
    };
    choices.iter().enumerate().map(row).collect()
}

/// Under the source of the sound, before anything was asked.
pub(super) fn line(view: &WorkspaceView, state: &AppState) -> Option<Div> {
    let (choices, at) = choices(state)?;
    let (store, label) = (view.store.clone(), choices[at].1.clone());
    let button = kit::button("auto-tickets", label).quiet().icon(icons::BOARD).tip(kit::Tip::new(TITLE).line("They are drafts on the Board. You publish and approve them."))
        .probe("autoTickets").menu(move |_, _| rows(&store, &choices, at));
    Some(div().mt(px(6.)).flex().flex_wrap().items_center().justify_center().gap(px(4.)).child(div().type_label().text_color(t::help()).child(TITLE)).child(button))
}

/// In the header while a conversation has the page.
pub(super) fn tool(view: &WorkspaceView, state: &AppState) -> Option<kit::IconButton> {
    let (choices, at) = choices(state).filter(|_| state.session_open())?;
    let store = view.store.clone();
    let tip = format!("{TITLE}: {}", choices[at].1);
    Some(kit::icon_button("auto-tickets", icons::BOARD, tip).on(at > 0).probe("autoTickets").menu(move |_, _| rows(&store, &choices, at)))
}
