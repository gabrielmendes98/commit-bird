//! The changes of a file: one column, the line numbers of both sides, a sign and a colour.
//!
//! `copilot_core::workbench::pulls` reads a diff, from git and from GitHub alike. [`diff_rows`]
//! puts one file of it into rows, once, when the file is opened, and [`diff_view`] draws them.
//! Only the rows that can be seen are laid out, so a file of any length scrolls the same.
//!
//! ```ignore
//! self.rows = kit::diff_rows(&diff.files[n]);
//! div().h(px(400.)).child(kit::diff_view("diff", &self.rows, &self.diff_scroll))
//! ```
use std::sync::Arc;

use copilot_core::workbench::pulls::{FileContent, FileDiff, LineKind};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Tone, icon, icons, scrollbar, scrollbar_sideways};
use crate::theme::{self as t, TypeStyles as _};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKind {
    /// Where a group of lines begins.
    Place,
    Line(LineKind),
    /// Words about the file, not a line of it.
    Note,
}

#[derive(Debug)]
struct DiffRow {
    kind: RowKind,
    /// The number of the line before the change, and after it.
    old: Option<u32>,
    new: Option<u32>,
    text: SharedString,
}

/// One file of a diff, ready to be drawn.
#[derive(Debug, Default)]
pub struct DiffRows {
    rows: Vec<DiffRow>,
    /// The row with the most letters, and the digits of the highest number: they set the widths.
    widest: usize,
    digits: usize,
}

const TAB: usize = 4;

/// The rows of a file. Call it when the file is opened and keep the result.
pub fn diff_rows(file: &FileDiff) -> Arc<DiffRows> {
    let words = |kind, text: SharedString| DiffRow { kind, old: None, new: None, text };
    let mut rows = vec![];
    if let FileContent::Text { hunks, .. } = &file.content {
        for hunk in hunks {
            let place = format!("Line {}   {}", hunk.new_start.max(1), hunk.heading);
            rows.push(words(RowKind::Place, place.trim_end().to_string().into()));
            for line in &hunk.lines {
                rows.push(DiffRow { kind: RowKind::Line(line.kind), old: line.old, new: line.new, text: spaced(&line.text) });
                if line.no_newline {
                    rows.push(words(RowKind::Note, "The file ends without a new line.".into()));
                }
            }
        }
    }
    rows.extend(file.content.note().map(|note| words(RowKind::Note, note.into())));
    let widest = (0..rows.len()).max_by_key(|n| rows[*n].text.chars().count()).unwrap_or(0);
    let highest = rows.iter().filter_map(|row| row.old.max(row.new)).max().unwrap_or(0);
    Arc::new(DiffRows { widest, digits: highest.max(1).ilog10() as usize + 1, rows })
}

/// Tabs as spaces, up to the next stop.
fn spaced(text: &str) -> SharedString {
    if !text.contains('\t') {
        return text.to_string().into();
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut letters = 0;
    for letter in text.chars() {
        let step = if letter == '\t' { TAB - letters % TAB } else { 1 };
        if letter == '\t' { out.extend(std::iter::repeat_n(' ', step)) } else { out.push(letter) }
        letters += step;
    }
    out.into()
}

impl DiffRows {
    /// The row that shows a line of the file as it is after the change, or the nearest one above.
    pub fn row_of(&self, line: u32) -> Option<usize> {
        self.rows.iter().rposition(|row| row.new.is_some_and(|n| n <= line)).or_else(|| self.rows.iter().position(|row| row.new.is_some()))
    }
}

// ---------- the view ----------

const ROW: f32 = 20.;

/// Where a diff is scrolled to. Keep one for each place that shows a diff, and make a new one for
/// another file.
#[derive(Clone, Default)]
pub struct DiffScroll(UniformListScrollHandle);

impl DiffScroll {
    /// Brings a line of the file into the middle of the view, for a finding or a link.
    pub fn show_line(&self, rows: &DiffRows, line: u32) {
        if let Some(row) = rows.row_of(line) {
            self.0.scroll_to_item_strict(row, ScrollStrategy::Center);
        }
    }
}

/// The lines of one file on their own dark surface. It fills its parent, which needs a height.
///
/// `kit::diff_view("diff", &rows, &self.diff_scroll).line(Some(12))`
pub fn diff_view(id: impl Into<ElementId>, rows: &Arc<DiffRows>, scroll: &DiffScroll) -> DiffView {
    DiffView { id: id.into(), rows: rows.clone(), scroll: scroll.clone(), line: None }
}

#[derive(IntoElement)]
pub struct DiffView {
    id: ElementId,
    rows: Arc<DiffRows>,
    scroll: DiffScroll,
    line: Option<u32>,
}

impl DiffView {
    /// A line of the changed file that is marked, for a finding.
    pub fn line(mut self, line: Option<u32>) -> Self {
        self.line = line;
        self
    }
}

impl RenderOnce for DiffView {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Self { id, rows, scroll, line } = self;
        let numbers = px(rows.digits.max(2) as f32 * 8. + 16.);
        let marked = line.and_then(|line| rows.row_of(line));
        let (count, widest) = (rows.rows.len(), rows.widest);
        let list = uniform_list(ElementId::from((id.clone(), "lines")), count, move |range, _, _| {
            range.map(|n| diff_row(&rows.rows[n], numbers, marked == Some(n))).collect::<Vec<_>>()
        })
        .size_full()
        .with_width_from_item(Some(widest))
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&scroll.0);
        let sideways = scroll.0.0.borrow().base_handle.clone();
        div()
            .relative()
            .size_full()
            .min_h_0()
            .py(px(4.))
            .rounded(t::RADIUS_8)
            .bg(t::chrome())
            .border_1()
            .border_color(t::border())
            .child(list)
            .child(scrollbar(ElementId::from((id.clone(), "down")), &scroll.0))
            .child(scrollbar_sideways(ElementId::from((id, "across")), &sideways))
    }
}

fn diff_row(line: &DiffRow, numbers: Pixels, marked: bool) -> Div {
    let row = div().relative().w_full().h(px(ROW)).flex().items_center().whitespace_nowrap().type_code();
    let number = |n: Option<u32>| div().flex_none().w(numbers).pr(px(8.)).text_right().text_color(t::muted()).children(n.map(|n| n.to_string()));
    let (tone, sign) = match line.kind {
        RowKind::Place => return row.bg(t::code()).text_color(t::help()).child(div().flex_none().pl(px(12.)).pr(px(16.)).child(line.text.clone())),
        RowKind::Note => {
            return row.text_color(t::help()).child(div().flex_none().pl(px(12.)).pr(px(16.)).flex().items_center().gap(px(8.)).font_family(t::FONT).child(icon(icons::INFO, 16.)).child(line.text.clone()));
        }
        RowKind::Line(LineKind::Context) => (None, " "),
        RowKind::Line(LineKind::Added) => (Some(Tone::Good), "+"),
        RowKind::Line(LineKind::Removed) => (Some(Tone::Bad), "-"),
    };
    row.when_some(tone, |d, tone| d.bg(t::wash(tone.accent())))
        .when(marked, |d| d.bg(t::tag(Tone::Warn.accent())).child(div().absolute().left_0().top_0().w(px(3.)).h_full().bg(Tone::Warn.accent())))
        .child(number(line.old))
        .child(number(line.new))
        .child(div().flex_none().w(px(20.)).text_center().text_color(tone.map_or(t::muted(), Tone::ink)).child(sign))
        .child(div().flex_none().pr(px(16.)).text_color(if tone.is_some() { t::strong() } else { t::text() }).child(line.text.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use copilot_core::workbench::pulls::parse_diff;
    use core::prelude::v1::test;

    fn rows(patch: &str) -> Arc<DiffRows> {
        diff_rows(&parse_diff(format!("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n{patch}").as_bytes()).files[0])
    }

    /// The sign, both numbers and the text, as short as it can be read in a test.
    fn said(rows: &DiffRows) -> Vec<String> {
        let number = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
        let sign = |kind| match kind {
            RowKind::Place => "@",
            RowKind::Line(LineKind::Context) => "=",
            RowKind::Line(LineKind::Added) => "+",
            RowKind::Line(LineKind::Removed) => "-",
            RowKind::Note => "!",
        };
        rows.rows.iter().map(|r| format!("{}{}:{} {}", sign(r.kind), number(r.old), number(r.new), r.text)).collect()
    }

    #[test]
    fn rows_have_the_numbers_of_both_sides() {
        let rows = rows("@@ -10,3 +10,4 @@ fn pay()\n a\n-b\n+c\n+d\n e\n@@ -40 +41 @@\n-x\n+y\n\\ No newline at end of file\n");
        assert_eq!(said(&rows), ["@: Line 10   fn pay()", "=10:10 a", "-11: b", "+:11 c", "+:12 d", "=12:13 e", "@: Line 41", "-40: x", "+:41 y", "!: The file ends without a new line."]);
        assert_eq!((rows.digits, rows.widest), (2, 9));
        assert_eq!([1, 10, 11, 12, 900].map(|line| rows.row_of(line)), [Some(1), Some(1), Some(3), Some(4), Some(8)]);
    }

    #[test]
    fn a_file_without_lines_says_why() {
        let file = &parse_diff(b"diff --git a/logo.png b/logo.png\nindex 1..2 100644\nBinary files a/logo.png and b/logo.png differ\n").files[0];
        let rows = diff_rows(file);
        assert_eq!(said(&rows).len(), 1);
        assert_eq!((rows.rows[0].kind, rows.row_of(3)), (RowKind::Note, None));
    }

    #[test]
    fn tabs_go_to_the_next_stop() {
        assert_eq!(&spaced("\tif a\t{")[..], "    if a    {");
        assert_eq!(&spaced("\u{e9}\tb")[..], "\u{e9}   b");
    }
}
