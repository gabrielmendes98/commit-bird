//! Context library: the notes that are always sent, and the files as rows. Files can be dropped
//! anywhere on the page.
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::act;
use crate::controller::{Action, Store};
use crate::model::{AppState, ContextFile, Page, ReadingFile};
use crate::theme as t;
use crate::ui::fields;
use crate::ui::kit::{self, icons};
use crate::ui::probe::probe;
use crate::ui::shell::{Frame, page_header};
use crate::ui::workspace::WorkspaceView;

/// What can be added. The rest is said at the file it is about.
pub(super) const KINDS: &str = "PDF, Word, PowerPoint, text or code, up to 20 MB each";
/// A list of files is read from the left; wider rows would part a name from its button.
const LIST: Pixels = px(720.);

pub fn context(view: &WorkspaceView, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let (store, ps) = (&view.store, &view.page_state);
    let text = fields::textarea_value(&ps.context_text, cx);
    let dirty = text != state.context_text;
    let saved = !dirty && !text.trim().is_empty();

    let none = state.context_files.is_empty() && state.context_reading.is_empty();
    let files = if none {
        kit::empty_state(icons::CONTEXT, "Drop reference files here", "Choose files from your computer or drag them onto this page.")
            .border_1()
            .border_dashed()
            .border_color(t::wash_border(t::brand()))
            .bg(t::panel())
            .rounded(t::RADIUS_12)
            .child(kit::button("add-context-empty", "Choose files").icon(icons::ATTACH).primary().disabled(state.busy).probe("chooseFiles").on_click(act(store, Action::AddContext)))
    } else {
        let rows = state.context_files.iter().enumerate().map(|(n, file)| row(n, file, act(store, Action::RemoveContext(file.id.clone()))));
        let reading = state.context_reading.iter().enumerate().map(|(n, file)| reading(n, file, act(store, Action::StopReading(file.id))));
        let line = || div().mx(px(8.)).h(px(1.)).bg(t::divider());
        let rows = rows.chain(reading).enumerate().map(|(n, row)| div().when(n > 0, |d| d.child(line())).child(row));
        div().relative().p(px(8.)).rounded(t::RADIUS_12).border_1().border_color(t::border_panel())
            .bg(t::panel()).flex().flex_col().children(rows).child(probe("contextFiles"))
    };
    let add = kit::button("add-context", "Add files").primary().icon(icons::ADD).disabled(state.busy).probe("addContext").on_click(act(store, Action::AddContext));
    let count = state.context_files.len();
    let body = div()
        .w_full()
        .max_w(LIST)
        .mx_auto()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(kit::icon(icons::FILE_NOTES, 18.).text_color(t::brand()))
                .child(div().flex_1().child(kit::section_title("Your notes")))
                .when(saved, |d| d.child(div().relative().flex().items_center().gap(px(4.)).text_color(t::green_text()).child(kit::icon(icons::CHECK, 12.)).child(kit::small("Saved")).child(probe("contextSaved")))),
        )
        .child(kit::help("Commit Bird uses these notes across meeting modes.").mt(px(4.)))
        .child(div().mt(px(10.)).child(kit::grow_area(&ps.context_text, "contextText", window, cx)))
        .child(
            div()
                .mt(px(24.))
                .mb(px(8.))
                .min_h(t::BUTTON)
                .flex()
                .items_center()
                .gap(px(8.))
                .child(kit::icon(icons::ATTACH, 18.).flex_none().text_color(t::brand()))
                .child(div().flex_none().child(kit::section_title("Documents")))
                .when(count > 0, |d| d.child(kit::count(count)))
                .child(div().flex_1())
                .when(!none, |d| d.child(add)),
        )
        .child(kit::help(KINDS).mb(px(12.)))
        .child(files);

    let unsaved = dirty.then(|| {
        let (entity, saved) = (cx.entity(), state.context_text.clone());
        kit::unsaved_bar("Your notes have unsaved changes.")
            .h(t::COMPOSER)
            .child(kit::button("reset-context-text", "Reset").link().probe("resetContext").on_click(move |_, window, cx| {
                let saved = saved.clone();
                entity.update(cx, |v, cx| v.page_state.context_text.update(cx, |i, cx| i.set_value(saved, window, cx)))
            }))
            .child(kit::button("save-context-text", "Save text").save().probe("saveContext").on_click(act(store, Action::SaveContextText(text))))
    });
    Frame::new(page_header(Page::Context), body).foot(unsaved.map(super::over))
}

/// The whole page of the Context library, with its header and foot, takes files that are dragged
/// onto it, and says so while they are over it.
pub fn takes_files(page: Div, view: &WorkspaceView, state: &AppState) -> AnyElement {
    if state.page != Page::Context {
        return page.into_any_element();
    }
    let store = view.store.clone();
    let note = div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .p(px(16.))
        .when(!crate::shots::files_over_the_page(), |d| d.invisible().group_drag_over::<ExternalPaths>("drop-files", |s| s.visible()))
        .child(kit::drop_note(icons::CONTEXT, "Drop to add to the Context library", KINDS));
    page.id("drop-files")
        .group("drop-files")
        .relative()
        .child(note)
        .on_drop::<ExternalPaths>(move |paths, _, cx| Store::dispatch_paths(&store, paths.paths().to_vec(), cx))
        .into_any_element()
}

fn sign(name: &str) -> IconName {
    match ending(name).as_str() {
        "pdf" | "" => icons::FILE,
        "docx" => icons::FILE_WORD,
        "pptx" => icons::FILE_SLIDES,
        "csv" | "tsv" => icons::FILE_TABLE,
        "json" | "jsonl" | "yaml" | "yml" | "toml" | "xml" => icons::FILE_DATA,
        "txt" | "md" | "markdown" | "rst" | "log" => icons::FILE_NOTES,
        _ => icons::FILE_CODE,
    }
}

fn ending(name: &str) -> String {
    name.rsplit_once('.').map(|(_, end)| end.to_lowercase()).unwrap_or_default()
}

/// "830 B", "243 KB", "1.8 MB".
fn size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KB", bytes.div_ceil(1024)),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.),
    }
}

/// A document: what it is, or why it does not go with the questions, and how to take it out.
fn row(n: usize, file: &ContextFile, remove: kit::Click) -> Div {
    let added = chrono::DateTime::parse_from_rfc3339(&file.added_at).map(|d| d.with_timezone(&chrono::Local).format("added %b %-d, %Y").to_string()).unwrap_or_default();
    let kind = ending(&file.name);
    // What is left out of a file that is used.
    let part = if kind == "pptx" { Some("only the words of the slides") } else { None };
    let line = [Some(size(file.size)), part.map(Into::into), Some(added)].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    let bin = SharedString::from(format!("remove-{}", file.id));
    let button = kit::icon_button(bin, icons::DELETE, "Remove").line("The original file stays.").probe(format!("removeFile{n}")).on_click(remove);
    let error = file.error.clone().or((!file.available).then(|| "Could not read this file.".to_string())).map(|error| format!("Not included. {error}"));
    let row = kit::file_row(SharedString::from(format!("file-{}", file.id)), sign(&file.name), file.name.clone())
        .line(line)
        .error(error)
        .tip(kit::Tip::new(file.name.clone()).line("Its text was kept when it was added. Remove it and add it again to update it."));
    with_button(row, button)
}

/// `kit::file_row` dims its tool until the pointer is on the row, and then it looks as if it could
/// not be pressed. So the row only keeps the room, and the button lies over it.
fn with_button(row: kit::FileRow, button: kit::IconButton) -> Div {
    div().relative().child(row.tool(div().size(t::BUTTON))).child(div().absolute().top_0().bottom_0().right(px(10.)).flex().items_center().child(button))
}

/// A file that is being read, or waits for it.
fn reading(n: usize, file: &ReadingFile, stop: kit::Click) -> Div {
    let bin = SharedString::from(format!("stop-reading-{}", file.id));
    let button = kit::icon_button(bin, icons::CLOSE, "Do not add").probe(format!("stopReading{n}")).on_click(stop);
    with_button(kit::file_row(SharedString::from(format!("reading-{}", file.id)), sign(&file.name), file.name.clone()).line(if n == 0 { "Reading…" } else { "Waiting" }).working(n == 0), button)
}

#[cfg(test)]
mod tests {
    use super::{sign, size};
    use crate::ui::kit::icons;
    use core::prelude::v1::test;

    #[test]
    fn a_file_has_a_size_that_can_be_read_and_a_sign_of_its_kind() {
        assert_eq!([830, 6100, 248_000, 1_048_575, 1_900_000, 20 << 20].map(size), ["830 B", "6 KB", "243 KB", "1024 KB", "1.8 MB", "20.0 MB"]);
        assert!(sign("Q4 plan.PDF") == icons::FILE && sign("a.docx") == icons::FILE_WORD && sign("x.min.ts") == icons::FILE_CODE && sign("README") == icons::FILE);
    }
}
