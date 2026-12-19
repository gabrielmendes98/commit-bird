//! Context library: the notes that are always sent, and the files.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::act;
use crate::controller::Action;
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields;
use crate::ui::kit::{self, Tone, icons};
use crate::ui::shell::{Frame, page_header};
use crate::ui::workspace::WorkspaceView;

/// Context library: the notes that are always sent, and the files.
pub fn context(view: &mut WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Frame {
    let store = view.store.clone();
    let ps = &view.page_state;
    let text = fields::textarea_value(&ps.context_text, cx);
    let dirty = text != state.context_text;
    let hint = if dirty {
        "Unsaved changes. Save to use this text with your documents."
    } else if !state.context_text.trim().is_empty() {
        "Saved text is included with your documents."
    } else {
        "Save text to include it with your documents."
    };
    let files = state.context_files.iter().map(|f| {
        let ext = f.name.rsplit('.').next().unwrap_or("").to_uppercase();
        let meta = f.error.clone().unwrap_or_else(|| {
            let size = if f.size < 1024 { format!("{} B", f.size) } else { format!("{} KB", f.size.div_ceil(1024)) };
            let date = chrono::DateTime::parse_from_rfc3339(&f.added_at).map(|d| d.with_timezone(&chrono::Local).format("%b %-d, %Y").to_string()).unwrap_or_default();
            format!("{ext}, {size}, added {date}")
        });
        let color = if f.error.is_some() { t::red_text() } else { t::muted() };
        kit::card()
            .mb(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(kit::icon(icons::FILE, 24.).flex_none().text_color(t::help()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(t::text()).child(f.name.clone()))
                    .child(div().type_small().text_color(color).child(meta)),
            )
            .child(if f.available { kit::tag("Ready", Tone::Good) } else { kit::tag("Not included", Tone::Bad) })
            .child(kit::icon_button(SharedString::from(format!("remove-{}", f.id)), icons::DELETE, "Remove").line("The original file stays.").danger().on_click(act(&store, Action::RemoveContext(f.id.clone()))))
    });
    let add = kit::button("add-context", "Add files").primary().icon(icons::ADD).disabled(state.busy).on_click(act(&store, Action::AddContext));
    let body = div()
        .child(div().mb(px(16.)).child(
            kit::banner(Tone::Info, "Ready documents and saved text provide background for live AI requests. Edit a custom mode to select which documents it uses.").title("Your references, working together"),
        ))
        .child(
            kit::settings_card()
                .child(kit::settings_heading("Direct context", Some("Paste background information, project details, or meeting preparation notes.")))
                .child(kit::text_area(&ps.context_text, 170.).label("Your notes"))
                .child(
                    div()
                        .mt(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(16.))
                        .child(kit::help(hint).flex_1().min_w_0())
                        .child(kit::button("save-context-text", "Save text").save().disabled(!dirty).on_click(act(&store, Action::SaveContextText(text.clone())))),
                ),
        )
        .child(kit::settings_heading(
            "Documents",
            Some("PDF, DOCX, PowerPoint (.pptx), text, Markdown, CSV, JSON, and source code, up to 20 MB per file and 120,000 characters across all context. Readable text is saved locally at import. Remove and re-add a document to update it. PowerPoint imports slide text in presentation order; images and speaker notes are excluded. Scanned PDFs require OCR."),
        ))
        .when(state.context_files.is_empty(), |d| {
            d.child(
                kit::empty_state(icons::FILE, "Add your reference documents", "Choose multiple files, including different formats, to use together. Removing a document leaves the original file intact.")
                    .border_1()
                    .border_dashed()
                    .border_color(t::border())
                    .rounded(t::RADIUS_8)
                    .child(kit::button("add-context-empty", "Choose files").disabled(state.busy).on_click(act(&store, Action::AddContext))),
            )
        })
        .children(files);
    Frame::new(page_header(Page::Context).tool(add), body)
}

