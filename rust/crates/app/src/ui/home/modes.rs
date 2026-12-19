//! Modes: the list at the left, the editor at the right, its actions at the foot.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{PageState, act};
use crate::controller::{Action, Store};
use crate::model::{AppState, ModeInfo, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields;
use crate::ui::kit::{self, icons};
use crate::ui::shell::{Frame, page_header};
use crate::ui::workspace::WorkspaceView;

/// Modes: the list at the left, the editor at the right, its actions at the foot.
pub fn modes(view: &mut WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Frame {
    let entity = cx.entity();
    let ps = &view.page_state;
    let open_id = ps.previewing_mode.clone();
    let editing = ps.editing_mode.is_some();

    // `renderModes`: an optional name of the group, then its modes.
    let mut nav: Vec<AnyElement> = Vec::new();
    let mut group: Option<String> = None;
    for mode in &state.modes {
        if mode.group.is_some() && mode.group != group {
            nav.push(div().px(px(8.)).pt(px(16.)).pb(px(4.)).child(kit::small(mode.group.clone().unwrap_or_default())).into_any_element());
        } else if group.is_some() && mode.group.is_none() {
            nav.push(div().h(px(12.)).into_any_element());
        }
        group = mode.group.clone();
        let previewing = editing && open_id.as_deref() == Some(mode.id.as_str());
        let (e, m) = (entity.clone(), mode.clone());
        nav.push(
            kit::row(SharedString::from(format!("mode-{}", mode.id)), mode.title.clone())
                .icon(if mode.built_in { icons::MODES } else { icons::EDIT })
                .selected(previewing)
                .when(mode.id == state.selected_mode, |row| row.trailing(kit::icon(icons::CHECK, 16.).flex_none().text_color(t::green_text())).tip("Active"))
                .on_click(move |_, window, cx| e.update(cx, |v, cx| open_mode_editor(v, Some(&m), window, cx)))
                .into_any_element(),
        );
    }

    let active_title = state.active_mode().map(|m| m.title.clone()).unwrap_or_else(|| "General".into());
    let editor = editing.then(|| {
        let mode = open_id.as_ref().and_then(|id| state.modes.iter().find(|m| &m.id == id)).cloned();
        let custom_id = ps.editing_mode.clone().flatten();
        let title = mode.as_ref().map(|m| m.title.clone()).unwrap_or_else(|| "New mode".into());
        let description = mode.as_ref().and_then(|m| m.description.clone()).unwrap_or_else(|| "Your instructions and reference files, tailored to the conversation.".into());
        let hint = if mode.is_some() && custom_id.is_none() {
            "Use this mode as-is, or save your edited instructions and files as a custom mode."
        } else {
            "Instructions and selected documents guide AI responses while this mode is active."
        };
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(div().flex().flex_col().gap(px(8.)).child(kit::title(title)).child(kit::help(description)).child(kit::help(hint)))
            .child(kit::text_field(&ps.mode_name).label("Mode name"))
            .child(kit::text_area(&ps.mode_instructions, 190.).label("Meeting context"))
            .child(references_fieldset(state, ps, &entity))
    });
    let create = {
        let e = entity.clone();
        kit::button("create-mode", "New mode").primary().icon(icons::ADD).on_click(move |_, window, cx| e.update(cx, |v, cx| open_mode_editor(v, None, window, cx)))
    };
    let body = div()
        .flex()
        .gap(px(24.))
        .child(div().w(px(216.)).flex_none().flex().flex_col().gap(t::ROW_GAP).children(nav))
        .child(
            div().flex_1().min_w_0().children(editor).child(
                div()
                    .mt(px(24.))
                    .pt(px(16.))
                    .border_t_1()
                    .border_color(t::divider())
                    .child(div().type_label().font_weight(t::WEIGHT_NAME).text_color(t::text()).child(format!("Using {active_title}")))
                    .child(kit::help("Active modes guide your conversations.")),
            ),
        );
    Frame::new(page_header(Page::Modes).tool(create), body).foot(mode_actions(view, state, cx))
}

/// `openModeEditor`: a built-in opens as an editable copy, a custom mode opens for editing,
/// `None` starts a new mode.
pub fn open_mode_editor(v: &mut WorkspaceView, mode: Option<&ModeInfo>, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let custom = mode.filter(|m| !m.built_in);
    let name = match mode {
        Some(m) if custom.is_some() => m.title.clone(),
        Some(m) => format!("{} copy", m.title.chars().take(55).collect::<String>()),
        None => String::new(),
    };
    let instructions = mode.map(|m| m.instructions.clone()).unwrap_or_default();
    let ps = &mut v.page_state;
    ps.mode_edited = false;
    ps.mode_import_status.clear();
    ps.mode_import_from = None;
    ps.previewing_mode = mode.map(|m| m.id.clone());
    ps.editing_mode = Some(custom.map(|m| m.id.clone()));
    ps.mode_all_refs = custom.is_some_and(|m| m.reference_ids.is_none());
    ps.mode_refs = custom.and_then(|m| m.reference_ids.clone()).unwrap_or_default();
    ps.mode_name.update(cx, |i, cx| i.set_value(name, window, cx));
    ps.mode_instructions.update(cx, |i, cx| i.set_value(instructions, window, cx));
    // Filling the form is not an edit; the change events arrive after this.
    ps.mode_name.update(cx, |i, cx| i.focus(window, cx));
    cx.defer_in(window, |v, _, cx| {
        v.page_state.mode_edited = false;
        cx.notify();
    });
    cx.notify();
}

/// Clicking Modes opens the active mode when no editor is open.
pub fn open_selected_mode(v: &mut WorkspaceView, only_if_closed: bool, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    if only_if_closed && v.page_state.editing_mode.is_some() {
        return;
    }
    let mode = v.store.read(cx).state.active_mode().cloned();
    open_mode_editor(v, mode.as_ref(), window, cx);
}

/// The mode editor's form submit.
pub fn save_mode(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let ps = &v.page_state;
    let Some(custom_id) = ps.editing_mode.clone() else { return };
    if v.store.read(cx).state.busy {
        return;
    }
    let title = fields::input_value(&ps.mode_name, cx);
    let instructions = fields::textarea_value(&ps.mode_instructions, cx);
    let references = Some(if ps.mode_all_refs { None } else { Some(ps.mode_refs.clone()) });
    Store::dispatch(&v.store, Action::SaveMode { id: custom_id, title, instructions, references }, cx);
}

/// Reference files imported from the mode editor are selected for that mode.
pub fn apply_mode_import(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let Some(previous) = v.page_state.mode_import_from.take() else { return };
    let files = v.store.read(cx).state.context_files.clone();
    let imported: Vec<_> = files.iter().filter(|f| !previous.contains(&f.id)).collect();
    let failures: Vec<_> = imported.iter().filter(|f| !f.available).collect();
    v.page_state.mode_import_status = if !failures.is_empty() {
        failures.iter().map(|f| format!("{}: {}", f.name, f.error.clone().unwrap_or_else(|| "Could not read this file.".into()))).collect::<Vec<_>>().join(" ")
    } else if !imported.is_empty() {
        format!("{} reference file{} added. Save and activate to apply your selection.", imported.len(), if imported.len() == 1 { "" } else { "s" })
    } else {
        "No new files added.".into()
    };
    for file in imported.iter().filter(|f| f.available) {
        if !v.page_state.mode_refs.contains(&file.id) {
            v.page_state.mode_refs.push(file.id.clone());
        }
    }
    v.page_state.mode_edited = true;
    cx.notify();
}

/// The mode editor's "Files" fieldset (`#mode-references`).
fn references_fieldset(state: &AppState, ps: &PageState, entity: &Entity<WorkspaceView>) -> Div {
    let all = ps.mode_all_refs;
    let files: Vec<AnyElement> = state
        .context_files
        .iter()
        .filter(|f| f.available)
        .map(|f| {
            let (id, e) = (f.id.clone(), entity.clone());
            kit::checkbox(SharedString::from(format!("mode-ref-{}", f.id)), ps.mode_refs.contains(&f.id), f.name.clone())
                .on_change(move |_, _, cx| {
                    e.update(cx, |v, cx| {
                        v.page_state.mode_edited = true;
                        let refs = &mut v.page_state.mode_refs;
                        if let Some(i) = refs.iter().position(|r| r == &id) {
                            refs.remove(i);
                        } else {
                            refs.push(id.clone());
                        }
                        cx.notify();
                    })
                })
                .into_any_element()
        })
        .collect();
    let (e_all, e_add) = (entity.clone(), entity.clone());
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(div().child(kit::section_title("Files")).child(kit::help("PDF, Word, PowerPoint, text, Markdown, and code, up to 20 MB each.")))
        .child(
            div().flex().child(kit::button("mode-add-files", "Add reference files").icon(icons::ATTACH).on_click(move |_, _, cx| {
                e_add.update(cx, |v, cx| {
                    v.page_state.mode_edited = true;
                    v.page_state.mode_import_from = Some(v.store.read(cx).state.context_files.iter().map(|f| f.id.clone()).collect());
                    Store::dispatch(&v.store, Action::AddContext, cx);
                })
            })),
        )
        .when(!ps.mode_import_status.is_empty(), |d| d.child(kit::help(ps.mode_import_status.clone())))
        .child(kit::checkbox("mode-all-references", all, "Use all documents in the context library").on_change(move |_, _, cx| {
            e_all.update(cx, |v, cx| {
                v.page_state.mode_edited = true;
                v.page_state.mode_all_refs = !v.page_state.mode_all_refs;
                cx.notify();
            })
        }))
        .when(!all, |d| {
            d.child(if files.is_empty() {
                kit::help("No ready documents yet. Add reference files above.").into_any_element()
            } else {
                div().flex().flex_col().gap(px(8.)).children(files).into_any_element()
            })
        })
}

/// The mode editor's actions, in the bar at the foot of the page.
fn mode_actions(view: &WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Option<Div> {
    let (store, entity, ps) = (&view.store, cx.entity(), &view.page_state);
    let custom_id = ps.editing_mode.clone()?;
    let mode = ps.previewing_mode.as_ref().and_then(|id| state.modes.iter().find(|m| &m.id == id));
    let is_active = mode.is_some_and(|m| m.id == state.selected_mode);
    let (e_save, e_cancel, e_delete) = (entity.clone(), entity.clone(), entity);
    Some(
        kit::composer()
            .when_some(custom_id, |d, id| {
                d.child(kit::icon_button("mode-delete", icons::DELETE, "Delete mode").danger().on_click(kit::confirm("Delete this custom mode?", move |cx| {
                    e_delete.update(cx, |v, cx| {
                        Store::dispatch(&v.store, Action::DeleteMode(id.clone()), cx);
                        v.page_state.editing_mode = None;
                        cx.notify();
                    })
                })))
            })
            .child(div().flex_1().min_w_0().child(kit::help(if ps.mode_edited { "You have unsaved changes." } else { "" })))
            .child(kit::button("mode-cancel", "Cancel").link().on_click(move |_, _, cx| {
                e_cancel.update(cx, |v, cx| {
                    v.page_state.editing_mode = None;
                    cx.notify()
                })
            }))
            .when_some(mode.filter(|m| m.built_in && !ps.mode_edited).map(|m| m.id.clone()), |d, id| {
                d.child(kit::button("mode-use-template", if is_active { "Active" } else { "Use this mode" }).raised().disabled(is_active).on_click(act(store, Action::ChooseMode(id))))
            })
            .child(kit::button("mode-save", "Save and activate").save().disabled(state.busy).on_click(move |_, _, cx| e_save.update(cx, save_mode))),
    )
}
