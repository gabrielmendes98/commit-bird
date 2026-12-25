//! A read-only view over the draft. Keep both the draft editor and any diff
//! on the Pulls page intact when returning from this dialog.
use super::*;
use crate::ui::probe::probe;
use commit_bird_core::workbench::pulls::Diff;
use std::sync::Arc;

pub(super) struct Files {
    diff: Arc<Diff>,
    select: SelectBox,
    index: usize,
    rows: Arc<kit::DiffRows>,
    scroll: kit::DiffScroll,
    _picked: Subscription,
}

impl Files {
    fn show(&mut self, index: usize) {
        if let Some(file) = self.diff.files.get(index) {
            self.index = index;
            self.rows = kit::diff_rows(file);
            self.scroll = kit::DiffScroll::default();
        }
    }
}

pub(super) fn follow(fields: &mut Fields, dialog: &CreateDialog, window: &mut Window, cx: &mut Context<PullsView>) {
    let Some(diff) = dialog.preview.as_ref().and_then(|p| p.read.as_ref()).and_then(|result| result.as_ref().ok()).filter(|d| !d.files.is_empty()) else {
        fields.preview = None;
        return;
    };
    if fields.preview.as_ref().is_some_and(|f| Arc::ptr_eq(diff, &f.diff)) {
        return;
    }
    let options = diff.files.iter().enumerate().map(|(index, file)| Opt::new(index.to_string(), file.path.clone())).collect();
    let select = fields::new_select(options, "0", window, cx);
    let picked = cx.subscribe(&select, |view, select, _: &fields::Picked, cx| {
        if let Some(files) = view.create.as_mut().and_then(|f| f.preview.as_mut())
            && files.select == select
            && let Ok(index) = fields::select_value(&select, cx).parse()
        {
            files.show(index);
            cx.notify();
        }
    });
    fields.preview = Some(Files {
        diff: diff.clone(),
        select,
        index: 0,
        rows: kit::diff_rows(&diff.files[0]),
        scroll: kit::DiffScroll::default(),
        _picked: picked,
    });
}

fn contents(view: &Entity<PullsView>, files: &Files, height: Pixels) -> Div {
    let file = &files.diff.files[files.index];
    let count = files.diff.files.len();
    let go = |forward: bool| {
        let view = view.clone();
        let (id, icon, label, disabled) = if forward {
            ("draftNext", icons::DOWN, "Next file", files.index + 1 == count)
        } else {
            ("draftPrevious", icons::UP, "Previous file", files.index == 0)
        };
        kit::icon_button(id, icon, label).probe(id).disabled(disabled).on_click(move |_, window, cx| {
            view.update(cx, |p, cx| {
                let Some(f) = p.create.as_mut().and_then(|f| f.preview.as_mut()) else { return };
                let next = if forward { f.index + 1 } else { f.index.saturating_sub(1) };
                if next < f.diff.files.len() {
                    f.show(next);
                    fields::set_select(&f.select, None, &next.to_string(), window, cx);
                    cx.notify();
                }
            });
        })
    };
    let toolbar = div().flex().items_center().gap(px(8.))
        .child(div().flex_1().min_w_0().child(kit::select(&files.select).compact().probe("draftFile")))
        .child(kit::small(format!("{}/{}", files.index + 1, count)))
        .child(go(false)).child(go(true));
    let from = file.old_path.as_ref().filter(|old| **old != file.path).map(|old| format!("from {old}"));
    div().flex().flex_col().gap(px(8.))
        .child(toolbar)
        .child(div().flex().items_center().gap(px(8.))
            .children(super::super::files::change_tag(file))
            .child(div().flex_1().min_w_0().cut().type_small().text_color(t::muted()).children(from))
            .child(kit::line_counts(file.additions, file.deletions)))
        .when(files.diff.cut, |d| d.child(kit::banner(Tone::Warn, "Partial preview. Check the full changes in Git before sending.")))
        .child(div().relative().w_full().h(height).child(kit::diff_view("draft-diff", &files.rows, &files.scroll))
            .child(probe(format!("draftShown-{}", files.index))))
}

pub(super) fn dialog(view: Entity<PullsView>, window: &mut Window, cx: &mut App) {
    kit::dialog_when(true, "draft-preview", window, cx, move |window, cx| {
        let current = view.read(cx);
        let store = current.store.clone();
        let Some(preview) = store.read(cx).state.workbench.pulls.create.as_ref().and_then(|d| d.preview.as_ref()) else {
            return kit::dialog("Committed changes");
        };
        let height = (window.viewport_size().height - px(380.)).clamp(px(140.), px(620.));
        let body = match &preview.read {
            None => div().flex().items_center().gap(px(8.)).child(kit::spinner(20.)).child(kit::help("Reading the committed changes…")),
            Some(Err(error)) => div().child(kit::banner(Tone::Bad, error.clone())),
            Some(Ok(diff)) if diff.files.is_empty() && diff.cut => div().child(kit::banner(Tone::Warn, "This patch is too large to preview. Review it in Git.")),
            Some(Ok(_)) => match current.create.as_ref().and_then(|f| f.preview.as_ref()) {
                Some(files) => contents(&view, files, height),
                None => kit::help("There are no file changes between these commits."),
            }
        };
        let title = format!("Committed changes · {}", preview.repository);
        let range = format!("Local comparison · {}. Uncommitted changes are excluded.", preview.range);
        kit::dialog(title).sentence(range).width(960.).body(body).cancel("Back to draft")
            .on_close(move |_, cx| send(&store, PullAction::ClosePreview, cx))
    });
}
