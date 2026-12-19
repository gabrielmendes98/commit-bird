//! Context library: the notes that are always sent, and the files as cards.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::act;
use crate::controller::Action;
use crate::model::{AppState, ContextFile, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields;
use crate::ui::kit::{self, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::shell::{Frame, body_width, page_header};
use crate::ui::workspace::WorkspaceView;

/// Context library: the notes that are always sent, and the files.
pub fn context(view: &WorkspaceView, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let (store, ps) = (&view.store, &view.page_state);
    let text = fields::textarea_value(&ps.context_text, cx);
    let dirty = text != state.context_text;
    let hint = if state.context_text.trim().is_empty() { "Save text to include it with your documents." } else { "Saved text is included with your documents." };

    let columns = (f32::from(body_width(window)) / 380.).floor().clamp(1., 3.) as u16;
    let files = if state.context_files.is_empty() {
        kit::empty_state(icons::FILE, "Add your reference documents", "Choose multiple files, including different formats, to use together. Removing a document leaves the original file intact.")
            .border_1()
            .border_dashed()
            .border_color(t::border())
            .rounded(t::RADIUS_8)
            .child(kit::button("add-context-empty", "Choose files").disabled(state.busy).probe("chooseFiles").on_click(act(store, Action::AddContext)))
    } else {
        let cards = state.context_files.iter().map(|file| card(file, act(store, Action::RemoveContext(file.id.clone()))));
        div().relative().grid().grid_cols(columns).gap(px(12.)).children(cards).child(probe("contextFiles"))
    };
    let body = div()
        .child(
            kit::banner(Tone::Info, "Ready documents and saved text provide background for live AI requests. Edit a custom mode to select which documents it uses.").title("Your references, working together"),
        )
        .child(kit::section_title("Direct context").mt(px(24.)))
        .child(kit::help("Paste background information, project details, or meeting preparation notes.").mt(px(4.)).mb(px(12.)))
        .child(kit::text_area(&ps.context_text, 170.).label("Your notes").help(hint).probe("contextText"))
        .child(div().mt(px(28.)).flex().items_center().gap(px(8.)).child(kit::section_title("Documents")).when(!state.context_files.is_empty(), |d| d.child(kit::count(state.context_files.len()))))
        .child(
            kit::help("PDF, DOCX, PowerPoint (.pptx), text, Markdown, CSV, JSON, and source code, up to 20 MB per file and 120,000 characters across all context. Readable text is saved locally at import. Remove and re-add a document to update it. PowerPoint imports slide text in presentation order; images and speaker notes are excluded. Scanned PDFs require OCR.")
                .mt(px(4.))
                .mb(px(12.)),
        )
        .child(files);

    let unsaved = dirty.then(|| {
        let (entity, saved) = (cx.entity(), state.context_text.clone());
        kit::unsaved_bar("Unsaved changes. Save to use this text with your documents.")
            .child(kit::button("reset-context-text", "Reset").link().probe("resetContext").on_click(move |_, window, cx| {
                let saved = saved.clone();
                entity.update(cx, |v, cx| v.page_state.context_text.update(cx, |i, cx| i.set_value(saved, window, cx)))
            }))
            .child(kit::button("save-context-text", "Save text").save().probe("saveContext").on_click(act(store, Action::SaveContextText(text))))
    });
    let add = kit::button("add-context", "Add files").primary().icon(icons::ADD).disabled(state.busy).probe("addContext").on_click(act(store, Action::AddContext));
    Frame::new(page_header(Page::Context).tool(add), body).foot(unsaved)
}

/// A document: what it is, if it goes with the questions, and how to take it out.
fn card(file: &ContextFile, remove: kit::Click) -> Div {
    let kind = file.name.rsplit_once('.').map(|(_, end)| end.to_uppercase()).unwrap_or_default();
    let size = if file.size < 1024 { format!("{} B", file.size) } else { format!("{} KB", file.size.div_ceil(1024)) };
    let added = chrono::DateTime::parse_from_rfc3339(&file.added_at).map(|d| d.with_timezone(&chrono::Local).format("Added %b %-d, %Y").to_string()).unwrap_or_default();
    kit::card()
        .min_w_0()
        .flex()
        .gap(px(12.))
        .child(kit::icon_tile(icons::FILE))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(file.name.clone()))
                .child(match &file.error {
                    Some(error) => div().type_small().text_color(t::red_text()).child(error.clone()),
                    None => div().cut().type_small().text_color(t::help()).child(added),
                })
                .child(
                    div()
                        .mt(px(10.))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .child(if file.available { kit::tag("Ready", Tone::Good) } else { kit::tag("Not included", Tone::Bad) })
                        .when(!kind.is_empty(), |d| d.child(kit::small(kind)))
                        .child(kit::small(size)),
                ),
        )
        .child(
            div().flex_none().child(kit::icon_button(SharedString::from(format!("remove-{}", file.id)), icons::DELETE, "Remove").line("The original file stays.").danger().on_click(remove)),
        )
}
