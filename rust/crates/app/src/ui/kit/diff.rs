//! The changes of a file: one column, the line numbers of both sides, a sign and a colour.
//!
//! [`parse_diff`] reads what git writes, once and not while drawing. [`diff_view`] draws one file of
//! it. Only the lines that can be seen are laid out, so a file of any length scrolls the same.
use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Tone, icon, icons, scrollbar, scrollbar_sideways};
use crate::theme::{self as t, TypeStyles as _};

/// What happened to a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileMark {
    #[default]
    Changed,
    Added,
    Deleted,
    Renamed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineMark {
    /// Where a group of lines begins: `@@ -1,3 +1,4 @@`.
    Place,
    Same,
    Added,
    Removed,
    /// Words about the file, not a line of it.
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub mark: LineMark,
    /// The number of the line before the change, and after it.
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: SharedString,
}

/// One file of a diff.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileDiff {
    pub path: String,
    /// The name it had, when that was another one.
    pub was: Option<String>,
    pub mark: FileMark,
    pub binary: bool,
    pub added: usize,
    pub removed: usize,
    pub lines: Vec<DiffLine>,
    /// The line with the most letters, and the digits of the highest number: they set the widths.
    widest: usize,
    digits: usize,
}

/// More of one line is never laid out: a file without line breaks would stop the window.
const LETTERS_MAX: usize = 2_000;
const TAB: usize = 4;

/// Reads a diff as git writes it (`git diff`, or the patch of one file from GitHub, which begins
/// at `@@`). `cut` says that the text ends in the middle: its last line is then left out, and the
/// last file says so.
pub fn parse_diff(text: &str, cut: bool) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = vec![];
    // How many lines of the group are still to come, before and after the change. While there are
    // any, a line is content, whatever it looks like: `--- a` can be a removed line.
    let (mut old_left, mut new_left) = (0u32, 0u32);
    let (mut old, mut new) = (0u32, 0u32);
    let text = if cut { text.rsplit_once('\n').map_or("", |(whole, _)| whole) } else { text };
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if old_left > 0 || new_left > 0 {
            let Some(file) = files.last_mut() else { break };
            let (sign, rest) = raw.split_at_checked(1).unwrap_or((" ", ""));
            let line = match sign {
                "+" => {
                    file.added += 1;
                    DiffLine { mark: LineMark::Added, old: None, new: Some(new), text: shown(rest) }
                }
                "-" => {
                    file.removed += 1;
                    DiffLine { mark: LineMark::Removed, old: Some(old), new: None, text: shown(rest) }
                }
                "\\" => {
                    file.lines.push(no_line_end());
                    continue;
                }
                _ => DiffLine { mark: LineMark::Same, old: Some(old), new: Some(new), text: shown(rest) },
            };
            if line.old.is_some() {
                (old, old_left) = (old + 1, old_left.saturating_sub(1));
            }
            if line.new.is_some() {
                (new, new_left) = (new + 1, new_left.saturating_sub(1));
            }
            file.lines.push(line);
            continue;
        }
        if let Some(names) = raw.strip_prefix("diff --git ") {
            files.push(FileDiff { path: same_name(names), ..Default::default() });
            continue;
        }
        if let Some([(old_at, old_count), (new_at, new_count)]) = place(raw) {
            if files.is_empty() {
                files.push(FileDiff::default());
            }
            (old, old_left, new, new_left) = (old_at, old_count, new_at, new_count);
            files.last_mut().unwrap().lines.push(DiffLine { mark: LineMark::Place, old: None, new: None, text: shown(raw) });
            continue;
        }
        let Some(file) = files.last_mut() else { continue };
        if raw.starts_with('\\') {
            file.lines.push(no_line_end());
        } else if raw.starts_with("new file mode") {
            file.mark = FileMark::Added;
        } else if raw.starts_with("deleted file mode") {
            file.mark = FileMark::Deleted;
        } else if let Some(name) = raw.strip_prefix("rename from ") {
            file.was = Some(plain(name));
        } else if let Some(name) = raw.strip_prefix("rename to ") {
            (file.path, file.mark) = (plain(name), FileMark::Renamed);
        } else if raw.starts_with("Binary files ") || raw == "GIT binary patch" {
            file.binary = true;
        } else if let Some(name) = raw.strip_prefix("+++ ").or_else(|| raw.strip_prefix("--- ")) {
            let name = plain(name);
            if let Some(name) = name.strip_prefix("a/").or_else(|| name.strip_prefix("b/")) {
                file.path = name.to_string();
            }
        }
    }
    let last = files.len().saturating_sub(1);
    for (n, file) in files.iter_mut().enumerate() {
        if file.binary {
            file.lines = vec![note("This file is not text, so its changes are not shown.")];
        } else if file.lines.is_empty() && !(cut && n == last) {
            file.lines.push(note(match file.mark {
                FileMark::Renamed => "Only the name of this file changed.",
                FileMark::Added => "This new file is empty.",
                FileMark::Deleted => "This file was empty and is deleted.",
                FileMark::Changed => "No line of this file changed.",
            }));
        }
        if cut && n == last {
            file.lines.push(note("The diff is longer. Only its start is shown."));
        }
        file.widest = (0..file.lines.len()).max_by_key(|n| file.lines[*n].text.chars().count()).unwrap_or(0);
        let highest = file.lines.iter().filter_map(|line| line.old.max(line.new)).max().unwrap_or(0);
        file.digits = highest.max(1).ilog10() as usize + 1;
    }
    files
}

fn note(text: &'static str) -> DiffLine {
    DiffLine { mark: LineMark::Note, old: None, new: None, text: text.into() }
}

fn no_line_end() -> DiffLine {
    note("The file ends without a new line.")
}

/// The text of a line as it is drawn: tabs as spaces, and no more than fits into a layout.
fn shown(text: &str) -> SharedString {
    if !text.contains('\t') && text.len() <= LETTERS_MAX {
        return text.to_string().into();
    }
    let mut out = String::with_capacity(text.len().min(LETTERS_MAX) + 16);
    let mut letters = 0;
    for letter in text.chars() {
        if letters >= LETTERS_MAX {
            out.push('…');
            break;
        }
        if letter == '\t' {
            let step = TAB - letters % TAB;
            out.extend(std::iter::repeat_n(' ', step));
            letters += step;
        } else {
            out.push(letter);
            letters += 1;
        }
    }
    out.into()
}

/// `@@ -12,3 +12,4 @@ fn name`: where the group is before and after, and how many lines it has.
fn place(line: &str) -> Option<[(u32, u32); 2]> {
    let (ranges, _) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let range = |text: &str| match text.split_once(',') {
        Some((at, count)) => Some((at.parse().ok()?, count.parse().ok()?)),
        None => Some((text.parse().ok()?, 1)),
    };
    Some([range(old)?, range(new)?])
}

/// The name in `a/name b/name`, when both sides are the same. For a file without `+++`.
fn same_name(names: &str) -> String {
    if names.starts_with('"') {
        return names.split_once("\" ").map(|(first, _)| plain(&format!("{first}\""))).and_then(|name| name.strip_prefix("a/").map(str::to_string)).unwrap_or_default();
    }
    let half = names.len().saturating_sub(1) / 2;
    match (names.get(..half), names.get(half + 1..)) {
        (Some(a), Some(b)) if a.strip_prefix("a/").is_some() && a.strip_prefix("a/") == b.strip_prefix("b/") => a[2..].to_string(),
        _ => names.split_once(" b/").map(|(_, name)| name.to_string()).unwrap_or_default(),
    }
}

/// A name without the quotes git puts around one with special letters.
fn plain(name: &str) -> String {
    let name = name.strip_suffix('\t').unwrap_or(name);
    let Some(quoted) = name.strip_prefix('"').and_then(|n| n.strip_suffix('"')) else { return name.to_string() };
    let mut out = vec![];
    let mut bytes = quoted.bytes().peekable();
    while let Some(byte) = bytes.next() {
        if byte != b'\\' {
            out.push(byte);
            continue;
        }
        match bytes.next() {
            Some(b't') => out.push(b'\t'),
            Some(b'n') => out.push(b'\n'),
            Some(b'r') => out.push(b'\r'),
            Some(digit @ b'0'..=b'7') => {
                let mut value = u32::from(digit - b'0');
                for _ in 0..2 {
                    if let Some(next) = bytes.next_if(|b| (b'0'..=b'7').contains(b)) {
                        value = value * 8 + u32::from(next - b'0');
                    }
                }
                out.push(value as u8);
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl FileDiff {
    /// The row that shows a line of the file as it is after the change, or the nearest one above.
    pub fn row_of(&self, line: u32) -> Option<usize> {
        self.lines.iter().rposition(|l| l.new.is_some_and(|n| n <= line)).or_else(|| self.lines.iter().position(|l| l.new.is_some()))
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
    pub fn show_line(&self, file: &FileDiff, line: u32) {
        if let Some(row) = file.row_of(line) {
            self.0.scroll_to_item_strict(row, ScrollStrategy::Center);
        }
    }
}

/// The lines of one file on their own dark surface. It fills its parent, which needs a height.
///
/// `div().h(px(400.)).child(kit::diff_view("diff", &file, &self.diff_scroll).line(Some(12)))`
pub fn diff_view(id: impl Into<ElementId>, file: &Arc<FileDiff>, scroll: &DiffScroll) -> DiffView {
    DiffView { id: id.into(), file: file.clone(), scroll: scroll.clone(), line: None }
}

#[derive(IntoElement)]
pub struct DiffView {
    id: ElementId,
    file: Arc<FileDiff>,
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
        let Self { id, file, scroll, line } = self;
        let numbers = px(file.digits.max(2) as f32 * 8. + 16.);
        let marked = line.and_then(|line| file.row_of(line));
        let (count, widest) = (file.lines.len(), file.widest);
        let rows = uniform_list(ElementId::from((id.clone(), "lines")), count, move |range, _, _| {
            range.map(|n| diff_row(&file.lines[n], numbers, marked == Some(n))).collect::<Vec<_>>()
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
            .child(rows)
            .child(scrollbar(ElementId::from((id.clone(), "down")), &scroll.0))
            .child(scrollbar_sideways(ElementId::from((id, "across")), &sideways))
    }
}

fn diff_row(line: &DiffLine, numbers: Pixels, marked: bool) -> Div {
    let row = div().relative().w_full().h(px(ROW)).flex().items_center().whitespace_nowrap().type_code();
    let number = |n: Option<u32>| div().flex_none().w(numbers).pr(px(8.)).text_right().text_color(t::muted()).children(n.map(|n| n.to_string()));
    let (tone, sign) = match line.mark {
        LineMark::Place => return row.bg(t::code()).text_color(t::help()).child(div().flex_none().pl(px(12.)).pr(px(16.)).child(line.text.clone())),
        LineMark::Note => {
            return row.text_color(t::help()).child(div().flex_none().pl(px(12.)).pr(px(16.)).flex().items_center().gap(px(8.)).font_family(t::FONT).child(icon(icons::INFO, 16.)).child(line.text.clone()));
        }
        LineMark::Same => (None, " "),
        LineMark::Added => (Some(Tone::Good), "+"),
        LineMark::Removed => (Some(Tone::Bad), "-"),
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
    use core::prelude::v1::test;

    /// "12:13 text" with the sign of the line, as short as it can be read in a test.
    fn rows(file: &FileDiff) -> Vec<String> {
        let number = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
        let sign = |mark| match mark {
            LineMark::Place => "@",
            LineMark::Same => "=",
            LineMark::Added => "+",
            LineMark::Removed => "-",
            LineMark::Note => "!",
        };
        file.lines.iter().map(|l| format!("{}{}:{} {}", sign(l.mark), number(l.old), number(l.new), l.text)).collect()
    }

    #[test]
    fn lines_have_the_numbers_of_both_sides() {
        let text = "diff --git a/src/pay.rs b/src/pay.rs\nindex 1..2 100644\n--- a/src/pay.rs\n+++ b/src/pay.rs\n@@ -10,3 +10,4 @@ fn pay()\n a\n-b\n+c\n+d\n e\n@@ -40 +41 @@\n-x\n+y\n";
        let files = parse_diff(text, false);
        assert_eq!(files.len(), 1);
        assert_eq!((files[0].path.as_str(), files[0].added, files[0].removed), ("src/pay.rs", 3, 2));
        assert_eq!(rows(&files[0]), ["@: @@ -10,3 +10,4 @@ fn pay()", "=10:10 a", "-11: b", "+:11 c", "+:12 d", "=12:13 e", "@: @@ -40 +41 @@", "-40: x", "+:41 y"]);
        assert_eq!(files[0].digits, 2);
    }

    #[test]
    fn a_line_that_looks_like_a_header_is_still_a_line() {
        let text = "diff --git a/q.sql b/q.sql\n--- a/q.sql\n+++ b/q.sql\n@@ -1,3 +1,3 @@\n--- old note\n+++ new note\n diff --git a/x b/x\n-@@ -1 +1 @@\n+z\ndiff --git a/two b/two\n--- a/two\n+++ b/two\n@@ -1 +1 @@\n-1\n+2\n";
        let files = parse_diff(text, false);
        assert_eq!(files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["q.sql", "two"]);
        assert_eq!(rows(&files[0])[1..], ["-1: -- old note", "+:1 ++ new note", "=2:2 diff --git a/x b/x", "-3: @@ -1 +1 @@", "+:3 z"]);
        assert_eq!((files[0].added, files[0].removed), (2, 2));
    }

    #[test]
    fn new_deleted_renamed_and_binary_files_say_so() {
        let text = "diff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+one\n+two\n\\ No newline at end of file\n\
            diff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\n--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-one\n\
            diff --git a/old name.txt b/new name.txt\nsimilarity index 100%\nrename from old name.txt\nrename to new name.txt\n\
            diff --git a/logo one.png b/logo one.png\nindex 1..2 100644\nBinary files a/logo one.png and b/logo one.png differ\n\
            diff --git a/empty b/empty\nnew file mode 100644\nindex 0000000..e69de29\n";
        let files = parse_diff(text, false);
        let said: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.mark, f.binary)).collect();
        assert_eq!(said, [("new.txt", FileMark::Added, false), ("gone.txt", FileMark::Deleted, false), ("new name.txt", FileMark::Renamed, false), ("logo one.png", FileMark::Changed, true), ("empty", FileMark::Added, false)]);
        assert_eq!(files[2].was.as_deref(), Some("old name.txt"));
        assert_eq!(rows(&files[0]).last().unwrap(), "!: The file ends without a new line.");
        assert_eq!(rows(&files[1]), ["@: @@ -1 +0,0 @@", "-1: one"]);
        for n in 2..5 {
            assert_eq!(files[n].lines.iter().map(|l| l.mark).collect::<Vec<_>>(), [LineMark::Note], "{}", files[n].path);
        }
    }

    #[test]
    fn names_with_quotes_tabs_and_accents_are_read() {
        let text = "diff --git \"a/a\\tb.txt\" \"b/a\\tb.txt\"\n--- \"a/a\\tb.txt\"\n+++ \"b/a\\tb.txt\"\n@@ -1 +1 @@\n-1\n+2\ndiff --git a/with space b/with space\n--- a/with space\t\n+++ b/with space\t\n@@ -1 +1 @@\n-1\n+2\n";
        let files = parse_diff(text, false);
        assert_eq!(files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a\tb.txt", "with space"]);
        assert_eq!(plain("\"pre\\303\\247o.txt\""), "preço.txt");
    }

    #[test]
    fn tabs_windows_line_ends_and_endless_lines_can_be_drawn() {
        let long = "é".repeat(50_000);
        let files = parse_diff(&format!("@@ -1,2 +1,2 @@\r\n \tif a\t{{\r\n-x\r\n+{long}\r\n"), false);
        assert_eq!(files[0].path, "");
        assert_eq!(&files[0].lines[1].text[..], "    if a    {");
        assert_eq!(files[0].lines[3].text.chars().count(), LETTERS_MAX + 1);
        assert_eq!(files[0].widest, 3);
    }

    #[test]
    fn a_diff_that_was_cut_says_so_and_drops_the_broken_line() {
        let files = parse_diff("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,9 +1,9 @@\n one\n+tw", true);
        assert_eq!(rows(&files[0])[1..], ["=1:1 one", "!: The diff is longer. Only its start is shown."]);
        assert!(parse_diff("diff --g", true).is_empty());
        assert!(parse_diff("", false).is_empty());
    }

    #[test]
    fn a_line_of_the_file_is_found_again() {
        let file = &parse_diff("@@ -10,3 +10,3 @@\n a\n-b\n+c\n d\n", false)[0];
        assert_eq!([1, 10, 11, 12, 900].map(|line| file.row_of(line)), [Some(1), Some(1), Some(3), Some(4), Some(4)]);
        assert_eq!(FileDiff::default().row_of(3), None);
    }

    #[test]
    fn ten_thousand_lines_are_read_once_and_fast() {
        let body: String = (0..10_000).map(|n| format!("{}let value_{n} = {n};\n", if n % 3 == 0 { "+" } else { " " })).collect();
        let began = std::time::Instant::now();
        let files = parse_diff(&format!("diff --git a/big.rs b/big.rs\n--- a/big.rs\n+++ b/big.rs\n@@ -1,6666 +1,10000 @@\n{body}"), false);
        assert_eq!((files[0].lines.len(), files[0].added, files[0].digits), (10_001, 3_334, 5));
        assert!(began.elapsed().as_millis() < 500, "{:?}", began.elapsed());
    }
}
