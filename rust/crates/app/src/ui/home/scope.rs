//! A question can use one meeting or a reviewed subset from one account.
//! The selection is independent of the board and never persisted.
use super::PageState;
use crate::model::AppState;
use crate::ui::{kit, workspace::WorkspaceView};
use crate::workbench::ArchiveSource;
use commit_bird_core::workbench::{Workspace, WorkspaceKind};
use gpui_kit::*;

pub(super) fn source(view: &WorkspaceView, cx: &App) -> ArchiveSource {
    let store = view.store.read(cx);
    let ps = &view.page_state;
    store.state.workbench.archive_group(
        ps.history_owner.as_ref(),
        ps.filters.visible(store).map(|m| m.id.as_str()),
    )
}

fn label(owner: &Workspace) -> String {
    if owner.kind == WorkspaceKind::Personal {
        return "Personal".into();
    }
    let login = owner.login.as_deref().unwrap_or(&owner.name);
    let account = owner.account.as_deref().unwrap_or_default();
    format!("{login} via @{account}")
}

pub(super) fn picker(
    ps: &PageState,
    state: &AppState,
    source: &ArchiveSource,
    cx: &Context<WorkspaceView>,
) -> Option<Div> {
    let w = &state.workbench;
    if w.archive_links_unavailable {
        return Some(div().mt(px(12.)).child(kit::help(
            "Some meeting links could not be read. Open one meeting to ask about it.",
        )));
    }
    if !w.needs_archive_choice() && ps.history_owner.is_none() {
        return None;
    }
    let owners = w.workspaces.clone();
    let selected = w.archive_owner(ps.history_owner.as_ref());
    let name = selected
        .as_ref()
        .map(label)
        .unwrap_or_else(|| "Choose a source".to_owned());
    let view = cx.entity();
    let picker = kit::button("ask-source", name.clone())
        .raised()
        .probe("askSource")
        .disabled(state.busy)
        .tip(kit::Tip::new(name).line("Only meetings from this source can be sent."))
        .menu(move |_, _| {
            owners
                .iter()
                .enumerate()
                .map(|(index, owner)| {
                    let (view, choice) = (view.clone(), owner.clone());
                    kit::menu_row(label(owner))
                        .checked(selected.as_ref() == Some(owner))
                        .probe(format!("askSource{index}"))
                        .on_pick(move |_, cx| {
                            view.update(cx, |v, cx| {
                                let state = &v.store.read(cx).state;
                                if state.busy
                                    || state.access.locked()
                                    || state.workbench.archive_owner(Some(&choice)).is_none()
                                {
                                    return;
                                }
                                let ps = &mut v.page_state;
                                if ps.history_owner.as_ref() != Some(&choice) {
                                    ps.history_owner = Some(choice.clone());
                                    ps.history_answer = None;
                                    ps.history_asked = None;
                                    cx.notify();
                                }
                            })
                        })
                        .into()
                })
                .collect()
        });
    let help = match source {
        ArchiveSource::Group { ids, .. } if ids.is_empty() => {
            "No matching meetings from this source."
        }
        ArchiveSource::Group { .. } => "Only marked meetings will be sent.",
        _ => "Choose one source or open a single meeting.",
    };
    Some(
        div()
            .mt(px(12.))
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .items_center()
            .child(kit::small("Ask AI about"))
            .child(picker)
            .child(kit::help(help)),
    )
}
