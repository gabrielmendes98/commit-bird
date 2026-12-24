//! The changes of a file: one column, the line numbers of both sides, a sign and a colour.
//!
//! `commit_bird_core::workbench::pulls` reads a diff, from git and from GitHub alike. [`diff_rows`]
//! puts one file of it into rows, once, when the file is opened, and [`diff_view`] draws them.
//! Only the rows that can be seen are laid out, so a file of any length scrolls the same. The
//! numbers stay where they are when the code is moved sideways, and both bars have room of their own.
//!
//! ```ignore
//! self.rows = kit::diff_rows(&diff.files[n]);
//! div().h(px(400.)).child(kit::diff_view("diff", &self.rows, &self.diff_scroll))
//! ```
use std::sync::Arc;

use commit_bird_core::workbench::pulls::{FileContent, FileDiff, Hunk, LineKind};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Tone, code_runs, icon, icons, scrollbar, scrollbar_sideways};
use crate::theme::{self as t, TypeStyles as _};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKind {
    /// Where a group of lines begins: which lines, and in `context` what they lie in.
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
    context: SharedString,
}

/// One file of a diff, ready to be drawn.
#[derive(Debug, Default)]
pub struct DiffRows {
    /// The path of the file, for the colours of its code.
    path: String,
    rows: Vec<DiffRow>,
    /// The line with the most letters, and the digits of the highest number: they set the widths.
    widest: usize,
    digits: usize,
}

const TAB: usize = 4;

/// The rows of a file. Call it when the file is opened and keep the result.
pub fn diff_rows(file: &FileDiff) -> Arc<DiffRows> {
    let words = |kind, text: SharedString| DiffRow { kind, old: None, new: None, text, context: SharedString::default() };
    let mut rows = vec![];
    if let FileContent::Text { hunks, .. } = &file.content {
        for hunk in hunks {
            rows.push(DiffRow { context: hunk.heading.trim().to_string().into(), ..words(RowKind::Place, place_of(hunk).into()) });
            for line in &hunk.lines {
                rows.push(DiffRow { kind: RowKind::Line(line.kind), old: line.old, new: line.new, text: spaced(&line.text), context: SharedString::default() });
                if line.no_newline {
                    rows.push(words(RowKind::Note, "The file ends without a new line.".into()));
                }
            }
        }
    }
    rows.extend(file.content.note().map(|note| words(RowKind::Note, note.into())));
    // Only lines move sideways: the words between them are cut instead.
    let widest = (0..rows.len()).filter(|n| matches!(rows[*n].kind, RowKind::Line(_))).max_by_key(|n| rows[*n].text.chars().count()).unwrap_or(0);
    let highest = rows.iter().filter_map(|row| row.old.max(row.new)).max().unwrap_or(0);
    Arc::new(DiffRows { path: file.path.clone(), widest, digits: highest.max(1).ilog10() as usize + 1, rows })
}

/// "Lines 23 to 43": the numbers after the change, or those before it where nothing is left.
fn place_of(hunk: &Hunk) -> String {
    let new = || hunk.lines.iter().filter_map(|line| line.new);
    let old = || hunk.lines.iter().filter_map(|line| line.old);
    match new().min().zip(new().max()).or_else(|| old().min().zip(old().max())) {
        Some((first, last)) if first < last => format!("Lines {first} to {last}"),
        Some((line, _)) => format!("Line {line}"),
        None => format!("Line {}", hunk.new_start.max(1)),
    }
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
/// The room of a scrollbar, at the right and under the last line.
const BAR: f32 = 12.;
const SIGN: f32 = 20.;

/// Where a diff is scrolled to. Keep one for each place that shows a diff, and make a new one for
/// another file.
#[derive(Clone, Default)]
pub struct DiffScroll(UniformListScrollHandle);

impl DiffScroll {
    /// Brings a line of the file into the middle of the view, for a finding or a link. Whole rows
    /// lie above it, so that none is cut.
    pub fn show_line(&self, rows: &DiffRows, line: u32) {
        if let Some(row) = rows.row_of(line) {
            let seen = f32::from(self.0.0.borrow().base_handle.bounds().size.height) / ROW;
            let above = if seen > 1. { (seen / 2.) as usize } else { 7 };
            self.0.scroll_to_item_strict_with_offset(row, ScrollStrategy::Top, above);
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
        let at = scroll.0.0.borrow().base_handle.clone();
        let across = scrollbar_sideways(ElementId::from((id.clone(), "across")), &at);
        // `rest` is what is left at the right of the last whole letter.
        let lines = move |rest: Pixels| {
            let list = uniform_list(ElementId::from((id.clone(), "lines")), count, move |range, _, _| {
                let at = at.offset();
                // Only the first row that is seen can lie in the round corners of the panel.
                let cut = |n: usize| (-at.y - px(n as f32 * ROW)).max(px(0.));
                let first = range.start;
                range.map(|n| diff_row(&rows.path, &rows.rows[n], Place { numbers, rest, aside: -at.x, corner: (n == first).then(|| cut(n)), marked: marked == Some(n) })).collect::<Vec<_>>()
            })
            .size_full()
            .with_width_from_item(Some(widest))
            .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
            .track_scroll(&scroll.0);
            // It starts under the band that says which lines these are.
            div().relative().size_full().child(list).child(scrollbar(ElementId::from((id, "down")), &scroll.0).top(px(ROW)))
        };
        div().size_full().min_h_0().rounded(t::RADIUS_8).bg(t::chrome()).border_1().border_color(t::border()).child(whole_rows(numbers * 2. + px(SIGN), lines, across))
    }
}

/// The lines in as many whole rows and letters as there is room for, so that none is cut, and under
/// them the bar that moves them sideways. `before` is what lies at the left of the code.
fn whole_rows(before: Pixels, lines: impl FnOnce(Pixels) -> Div + 'static, across: Div) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let text = window.text_system();
            // As `type_code` has it.
            let letter = text.ch_advance(text.resolve_font(&font(t::MONO)), px(14.)).unwrap_or(px(8.));
            let rest = px(f32::from(bounds.size.width - before - px(BAR)).max(0.) % f32::from(letter));
            let mut place = |el: Div, height: Pixels| {
                let mut el = el.into_any_element();
                el.layout_as_root(size(AvailableSpace::Definite(bounds.size.width), AvailableSpace::Definite(height)), window, cx);
                el.prepaint_at(bounds.origin, window, cx);
                el
            };
            let rows = (f32::from(bounds.size.height - px(BAR)) / ROW).floor().max(1.);
            [place(lines(rest), px(rows * ROW)), place(div().relative().size_full().child(across), bounds.size.height)]
        },
        |_, parts, window, cx| {
            for mut part in parts {
                part.paint(window, cx);
            }
        },
    )
    .size_full()
}

/// How a row lies in the view.
struct Place {
    /// The width of one column of numbers.
    numbers: Pixels,
    rest: Pixels,
    /// How far the code is moved to the left. A row is as wide as the view and this together.
    aside: Pixels,
    /// For the row in the round corners: how much of it is above the view.
    corner: Option<Pixels>,
    marked: bool,
}

/// The same colour at another strength.
fn tint(colour: Rgba, strength: f32) -> Rgba {
    Rgba { a: strength, ..colour }
}

fn diff_row(path: &str, line: &DiffRow, place: Place) -> Div {
    let Place { numbers, rest, aside, corner, marked } = place;
    let fill = |colour: Rgba| div().absolute().left(aside).bottom_0().top(corner.unwrap_or_default()).bg(colour);
    // A coloured line ends where the bar has its room. Only a band goes on to the edge.
    let whole = |colour: Rgba| fill(colour).right(px(BAR)).when(corner.is_some(), |d| d.rounded_tl(px(7.)));
    let band = |colour: Rgba| fill(colour).right_0().when(corner.is_some(), |d| d.rounded_t(px(7.)));
    let row = div().relative().w_full().h(px(ROW)).pl(aside).pr(px(BAR) + rest).flex().items_center().whitespace_nowrap();
    let words = |el: Div| el.flex_1().min_w_0().pl(px(8.)).flex().items_center().type_small().text_color(t::help());
    let (tone, sign) = match line.kind {
        RowKind::Place => {
            let context = div().flex_1().cut().text_color(t::muted()).child(line.context.clone());
            return row.child(band(t::hover())).child(words(div()).gap(px(12.)).child(div().flex_none().child(line.text.clone())).child(context));
        }
        RowKind::Note => return row.child(words(div()).gap(px(6.)).child(icon(icons::INFO, 16.).flex_none()).child(div().flex_1().cut().child(line.text.clone()))),
        RowKind::Line(LineKind::Context) => (None, " "),
        // Red is the darker one, and needs more to be seen as well.
        RowKind::Line(LineKind::Added) => (Some((Tone::Good, 0.18, 0.34)), "+"),
        RowKind::Line(LineKind::Removed) => (Some((Tone::Bad, 0.26, 0.42)), "-"),
    };
    let (ground, side) = match tone {
        _ if marked => (Some(tint(Tone::Warn.accent(), 0.20)), tint(Tone::Warn.accent(), 0.32)),
        Some((tone, line, side)) => (Some(tint(tone.accent(), line)), tint(tone.accent(), side)),
        None => (None, tint(t::scrim(), 0.28)),
    };
    let ink = if marked || tone.is_some() { t::text() } else { t::muted() };
    let number = |n: Option<u32>| div().relative().flex_none().w(numbers).pr(px(8.)).text_right().text_color(ink).children(n.map(|n| n.to_string()));
    let edge = div().relative().flex_none().w(px(SIGN)).text_center().text_color(tone.map_or(t::muted(), |(tone, ..)| tone.ink())).child(sign);
    // Read when it is drawn: only the rows that are seen cost anything, in a file of any length.
    let letters = StyledText::new(line.text.clone()).with_highlights(code_runs(path, &line.text).into_iter().map(|(at, colour)| (at, HighlightStyle::color(colour.into()))));
    // Ends before the bar, and what is moved to the left goes behind the numbers.
    let code = div().relative().flex_auto().min_w_0().overflow_hidden().child(div().flex_none().ml(-aside).pr(px(16.)).text_color(t::text()).child(letters));
    row.type_code()
        .when_some(ground, |d, colour| d.child(whole(colour)))
        .child(fill(side).w(numbers * 2.).when(corner.is_some(), |d| d.rounded_tl(px(7.))))
        .when(marked, |d| d.child(fill(Tone::Warn.accent()).w(px(3.))))
        .child(number(line.old))
        .child(number(line.new))
        .child(edge)
        .child(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use commit_bird_core::workbench::pulls::parse_diff;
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
        rows.rows.iter().map(|r| format!("{}{}:{} {} {}", sign(r.kind), number(r.old), number(r.new), r.text, r.context).trim_end().to_string()).collect()
    }

    #[test]
    fn rows_have_the_numbers_of_both_sides() {
        let rows = rows("@@ -10,3 +10,4 @@ fn pay()\n a\n-b\n+c\n+d\n e\n@@ -40 +41 @@\n-x\n+y\n\\ No newline at end of file\n");
        assert_eq!(said(&rows), ["@: Lines 10 to 13 fn pay()", "=10:10 a", "-11: b", "+:11 c", "+:12 d", "=12:13 e", "@: Line 41", "-40: x", "+:41 y", "!: The file ends without a new line."]);
        assert_eq!(rows.digits, 2);
        // A head or a note is longer than every line here, and still sets no width.
        assert!(matches!(rows.rows[rows.widest].kind, RowKind::Line(_)));
        assert_eq!([1, 10, 11, 12, 900].map(|line| rows.row_of(line)), [Some(1), Some(1), Some(3), Some(4), Some(8)]);
    }

    #[test]
    fn the_head_of_a_group_says_which_lines_it_has() {
        let heads = |patch: &str| said(&rows(patch)).into_iter().filter(|row| row.starts_with('@')).collect::<Vec<_>>();
        // Where nothing is left of it, the numbers are those before the change.
        assert_eq!(heads("@@ -4,3 +3,0 @@ struct A\n-a\n-b\n-c\n"), ["@: Lines 4 to 6 struct A"]);
        assert_eq!(heads("@@ -1 +0,0 @@\n-a\n"), ["@: Line 1"]);
        assert_eq!(heads("@@ -0,0 +1,2 @@\n+a\n+b\n"), ["@: Lines 1 to 2"]);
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
