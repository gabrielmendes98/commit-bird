//! Modes: the list at the left, the editor at the right, its actions at the foot.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{PageState, act};
use crate::controller::{Action, Store};
use crate::model::{AppState, ModeInfo, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields;
use crate::ui::kit::{self, icons};
use crate::ui::probe::probe;
use crate::ui::shell::{Frame, page_header};
use crate::ui::workspace::WorkspaceView;

/// The sign of a mode: each that comes with the app has its own.
fn sign(mode: &ModeInfo) -> gpui_kit::assets::IconName {
    if !mode.built_in {
        return icons::MODE_OWN;
    }
    match mode.id.as_str() {
        "interview" => icons::MODE_INTERVIEW,
        "behavioral-interview" => icons::MODE_BEHAVIORAL,
        "coding-interview" => icons::MODE_CODING,
        "system-design" => icons::MODE_DESIGN,
        "case-interview" => icons::MODE_CASE,
        "recruiter-screen" => icons::MODE_SCREEN,
        "sales" => icons::MODE_SALES,
        "recruiting" => icons::MODE_RECRUITING,
        "team-meet" => icons::MODE_TEAM,
        "lecture" => icons::MODE_LECTURE,
        _ => icons::MODE_GENERAL,
    }
}

/// Modes: the list at the left, the editor at the right, its actions at the foot.
pub fn modes(view: &WorkspaceView, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let (entity, ps) = (cx.entity(), &view.page_state);
    let open_id = ps.previewing_mode.as_deref().filter(|_| ps.editing_mode.is_some());

    // `renderModes`: an optional name of the group, then its modes.
    let mut nav: Vec<AnyElement> = Vec::new();
    let mut group = None;
    for mode in &state.modes {
        let name = match &mode.group {
            Some(name) => name.clone(),
            None if !mode.built_in => "Your modes".into(),
            // The one for everything comes first, the others after the named group.
            None if group.is_none() || group.as_deref() == Some("Built in") => "Built in".into(),
            None => "More modes".into(),
        };
        if group.as_ref() != Some(&name) {
            nav.push(kit::category(name.clone()).when(group.is_some(), |d| d.mt(px(12.))).into_any_element());
            group = Some(name);
        }
        let (e, m) = (entity.clone(), mode.clone());
        nav.push(
            kit::row(SharedString::from(format!("mode-{}", mode.id)), mode.title.clone())
                .icon(sign(mode))
                .selected(open_id == Some(mode.id.as_str()))
                .when(mode.id == state.selected_mode, |row| row.trailing(div().relative().flex_none().child(kit::icon(icons::CHECK, 16.).text_color(t::green_text())).child(probe("modeInUse"))).tip(kit::Tip::new("This mode is in use")))
                .probe(format!("mode:{}", mode.id))
                .on_click(move |_, window, cx| e.update(cx, |v, cx| open_mode_editor(v, Some(&m), window, cx)))
                .into_any_element(),
        );
    }
    let create = {
        let e = entity.clone();
        kit::button("create-mode", "New mode").icon(icons::ADD).probe("newMode").on_click(move |_, window, cx| e.update(cx, |v, cx| open_mode_editor(v, None, window, cx)))
    };
    let body = div()
        .flex()
        // The line between the two goes from the header to the foot.
        .mt(px(-16.))
        .mb(px(-24.))
        .child(div().w(px(232.)).flex_none().pt(px(16.)).pr(px(16.)).pb(px(24.)).flex().flex_col().gap(t::ROW_GAP).children(nav))
        .child(div().flex_1().min_w_0().min_h(super::room(view, state, window)).pt(px(16.)).pl(px(24.)).border_l_1().border_color(t::divider()).children(editor(view, state, &entity, window, cx)));
    Frame::new(page_header(Page::Modes).tool(create), body).foot(mode_actions(view, state, cx).map(super::over))
}

/// Name, instructions and files of the mode that is open, and how to delete one's own.
fn editor(view: &WorkspaceView, state: &AppState, entity: &Entity<WorkspaceView>, window: &Window, cx: &App) -> Option<Div> {
    let ps = &view.page_state;
    let custom_id = ps.editing_mode.clone()?;
    let mode = ps.previewing_mode.as_ref().and_then(|id| state.modes.iter().find(|m| &m.id == id));
    let title = mode.map(|m| m.title.clone()).unwrap_or_else(|| "New mode".into());
    let description = mode.and_then(|m| m.description.clone()).unwrap_or_else(|| "Choose the instructions and files Commit Bird should use in this mode.".into());
    // A mode that comes with the app stays as it is.
    let hint = (mode.is_some() && custom_id.is_none()).then(|| kit::help("Editing a built-in mode creates a personal copy."));
    let in_use = mode.is_some_and(|m| m.id == state.selected_mode);
    let more = custom_id.map(|id| {
        let e = entity.clone();
        let delete = std::rc::Rc::new(kit::confirm("Delete this custom mode?", move |cx| {
            e.update(cx, |v, cx| {
                Store::dispatch(&v.store, Action::DeleteMode(id.clone()), cx);
                v.page_state.editing_mode = None;
                cx.notify();
            })
        }));
        kit::icon_button("mode-more", icons::MORE, "More").probe("modeMore").menu(move |_, _| {
            let delete = delete.clone();
            vec![kit::menu_row("Delete mode").icon(icons::DELETE).danger().probe("modeDelete").on_pick(move |window, cx| delete(&ClickEvent::default(), window, cx)).into()]
        })
    });
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(
                kit::section_intro(mode.map(sign).unwrap_or(icons::MODE_OWN), title, description)
                    .when(in_use, |d| d.child(kit::icon_tag(icons::CHECK, "In use", kit::Tone::Good)))
                    .children(more),
            )
            .children(hint)
            .child(kit::text_field(&ps.mode_name).label("Mode name").probe("modeName"))
            .child(kit::labelled("Meeting context", kit::grow_area(&ps.mode_instructions, "modeInstructions", window, cx)))
            .child(kit::divider())
            .child(references_fieldset(state, ps, entity)),
    )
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
        format!("{} reference file{} added. Save the mode to use your selection.", imported.len(), if imported.len() == 1 { "" } else { "s" })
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
        .child(div().child(kit::section_title("Files")).child(kit::help(super::context::KINDS)))
        .child(
            div().flex().child(kit::button("mode-add-files", "Add reference files").icon(icons::ATTACH).on_click(move |_, _, cx| {
                e_add.update(cx, |v, cx| {
                    v.page_state.mode_edited = true;
                    v.page_state.mode_import_from = Some(v.store.read(cx).state.context_files.iter().map(|f| f.id.clone()).collect());
                    Store::dispatch(&v.store, Action::AddContext, cx);
                })
            })),
        )
        .children(state.context_reading.iter().map(|file| div().flex().items_center().gap(px(8.)).text_color(t::help()).child(kit::spinner(16.)).child(div().min_w_0().cut().type_label().child(format!("Reading {}", file.name)))))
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
                // The same step as between the choice above and the first file.
                div().flex().flex_col().gap(px(12.)).children(files).into_any_element()
            })
        })
}

/// The mode editor's actions at the foot of the page. With changes they lie in the bar that says so.
fn mode_actions(view: &WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Option<Div> {
    let (store, entity, ps) = (&view.store, cx.entity(), &view.page_state);
    ps.editing_mode.as_ref()?;
    let mode = ps.previewing_mode.as_ref().and_then(|id| state.modes.iter().find(|m| &m.id == id));
    let is_active = mode.is_some_and(|m| m.id == state.selected_mode);
    let (e_save, e_cancel) = (entity.clone(), entity);
    let own_in_use = is_active && mode.is_some_and(|m| !m.built_in);
    // As long as nothing is changed, using a mode that comes with the app is what one came for.
    let save = kit::button("mode-save", if own_in_use { "Save changes" } else { "Save and use" });
    let template = mode.is_some_and(|m| m.built_in) && !ps.mode_edited;
    let save = if template { save.raised() } else { save.save() };
    let bar = if ps.mode_edited { kit::unsaved_bar("You have unsaved changes.").h(t::COMPOSER) } else { kit::composer().child(div().flex_1()) };
    Some(
        bar.child(kit::button("mode-cancel", "Cancel").link().probe("modeCancel").on_click(move |_, _, cx| {
            e_cancel.update(cx, |v, cx| {
                v.page_state.editing_mode = None;
                cx.notify()
            })
        }))
        .when_some(mode.filter(|m| m.built_in && !ps.mode_edited).map(|m| m.id.clone()), |d, id| {
            let using = kit::button("mode-use-template", if is_active { "In use" } else { "Use this mode" }).disabled(is_active);
            d.child(if is_active { using.raised() } else { using.primary() }.probe("modeUse").on_click(act(store, Action::ChooseMode(id))))
        })
        .child(save.disabled(state.busy).probe("modeSave").on_click(move |_, _, cx| e_save.update(cx, save_mode))),
    )
}
