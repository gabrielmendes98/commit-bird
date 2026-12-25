//! The changed files: a tree at the left, the lines of one file at the right.
use std::collections::BTreeSet;
use std::sync::Arc;

use commit_bird_core::workbench::pulls::{Diff, FileChange, FileDiff};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::PullsView;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, DiffRows, DiffScroll, LineColumns, Tone, icons};
use crate::ui::probe::probe;

/// The keys of the two buttons above the lines.
pub(super) const BEFORE: &str = "P";
pub(super) const NEXT: &str = "N";

/// The width of the list, and the two signs of the button that folds it away.
const LIST: Pixels = px(200.);
const FOLD: IconName = IconName::PanelLeftClose;
const UNFOLD: IconName = IconName::PanelLeftOpen;

/// A line of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
enum TreeRow {
    /// Its path, and the name with the folders that hold nothing but it.
    Folder { path: String, name: String, depth: usize },
    File { index: usize, name: String, depth: usize },
}

#[derive(Default)]
pub(super) struct FilesView {
    diff: Option<Arc<Diff>>,
    tree: Arc<Vec<TreeRow>>,
    /// Every file in the order of the tree, those in closed folders too.
    order: Vec<usize>,
    /// The folders that are closed, by path.
    closed: Arc<BTreeSet<String>>,
    /// The file that is shown, its rows and where they are scrolled to.
    file: Option<usize>,
    rows: Option<Arc<DiffRows>>,
    scroll: DiffScroll,
    /// The line a finding is about.
    line: Option<u32>,
    list: UniformListScrollHandle,
}

impl FilesView {
    pub fn is_read(&self) -> bool {
        self.diff.is_some()
    }

    pub fn count(&self) -> Option<usize> {
        self.diff.as_ref().map(|diff| diff.files.len())
    }

    /// Takes a diff that was read. The open file stays, where it is, when it is still there.
    pub fn set_diff(&mut self, diff: Option<Arc<Diff>>) {
        let same = match (&self.diff, &diff) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let Some(diff) = diff else { return *self = Self::default() };
        let before = self.shown().cloned();
        self.order = tree(&diff.files, &BTreeSet::new()).into_iter().filter_map(|row| if let TreeRow::File { index, .. } = row { Some(index) } else { None }).collect();
        self.diff = Some(diff.clone());
        self.grow();
        match before.as_ref().and_then(|file| diff.files.iter().position(|f| f.path == file.path)) {
            Some(index) => {
                self.file = Some(index);
                if before.as_ref() != diff.files.get(index) {
                    self.rows = Some(kit::diff_rows(&diff.files[index]));
                }
            }
            None => {
                (self.file, self.rows, self.line) = (None, None, None);
                if let Some(index) = self.order.first().copied() {
                    self.open(index);
                }
            }
        }
    }

    fn shown(&self) -> Option<&FileDiff> {
        self.diff.as_ref()?.files.get(self.file?)
    }

    fn open(&mut self, index: usize) {
        let Some(file) = self.diff.as_ref().and_then(|diff| diff.files.get(index)) else { return };
        if self.file != Some(index) {
            (self.rows, self.scroll) = (Some(kit::diff_rows(file)), DiffScroll::default());
        }
        (self.file, self.line) = (Some(index), None);
    }

    /// Opens the file a finding is about, at its line.
    pub fn show(&mut self, path: &str, line: Option<u32>) {
        let Some(diff) = &self.diff else { return };
        let Some(index) = diff.files.iter().position(|f| f.path == path).or_else(|| diff.files.iter().position(|f| f.old_path.as_deref() == Some(path))) else { return };
        self.open(index);
        self.line = line;
        if let (Some(line), Some(rows)) = (line, &self.rows) {
            self.scroll.show_line(rows, line);
        }
        self.reveal(index);
    }

    /// The file before or after the one that is shown.
    fn beside(&self, forward: bool) -> Option<usize> {
        let at = self.order.iter().position(|index| Some(*index) == self.file)?;
        let to = if forward { at + 1 } else { at.checked_sub(1)? };
        self.order.get(to).copied()
    }

    /// Goes there. Says whether there was one.
    pub fn step(&mut self, forward: bool) -> bool {
        let Some(index) = self.beside(forward) else { return false };
        self.open(index);
        self.reveal(index);
        true
    }

    /// Opens the folders of the file that is shown, and brings its row into view.
    fn reveal(&mut self, index: usize) {
        let path = self.shown().map(|file| file.path.clone()).unwrap_or_default();
        let around = |folder: &String| path.strip_prefix(folder.as_str()).is_some_and(|rest| rest.starts_with('/'));
        if self.closed.iter().any(around) {
            Arc::make_mut(&mut self.closed).retain(|folder| !around(folder));
            self.grow();
        }
        if let Some(at) = self.tree.iter().position(|row| matches!(row, TreeRow::File { index: n, .. } if *n == index)) {
            self.list.scroll_to_item(at, ScrollStrategy::Center);
        }
    }

    fn fold(&mut self, folder: &str) {
        let closed = Arc::make_mut(&mut self.closed);
        if !closed.remove(folder) {
            closed.insert(folder.to_string());
        }
        self.grow();
    }

    fn grow(&mut self) {
        self.tree = Arc::new(self.diff.as_ref().map(|diff| tree(&diff.files, &self.closed)).unwrap_or_default());
    }
}

/// A file by its place in the diff, with what is left of its path.
type Item<'a> = (usize, Vec<&'a str>);

/// The files in their folders: folders first, each by name. A folder that only holds another one
/// is on one line with it. What lies in a closed folder is left out.
fn tree(files: &[FileDiff], closed: &BTreeSet<String>) -> Vec<TreeRow> {
    let mut out = Vec::new();
    walk(files.iter().enumerate().map(|(n, file)| (n, file.path.split('/').collect())).collect(), "", 0, closed, &mut out);
    out
}

fn walk(items: Vec<Item>, above: &str, depth: usize, closed: &BTreeSet<String>, out: &mut Vec<TreeRow>) {
    let (folders, mut here): (Vec<Item>, Vec<Item>) = items.into_iter().partition(|(_, parts)| parts.len() > 1);
    let mut names: Vec<&str> = folders.iter().map(|(_, parts)| parts[0]).collect();
    names.sort_unstable_by_key(|name| (name.to_lowercase(), *name));
    names.dedup();
    for first in names {
        let mut inside: Vec<Item> = folders.iter().filter(|(_, parts)| parts[0] == first).map(|(n, parts)| (*n, parts[1..].to_vec())).collect();
        let mut name = first.to_string();
        while let Some(next) = only_folder(&inside) {
            name = format!("{name}/{next}");
            for (_, parts) in &mut inside {
                parts.remove(0);
            }
        }
        let path = format!("{above}{name}");
        out.push(TreeRow::Folder { path: path.clone(), name, depth });
        if !closed.contains(&path) {
            walk(inside, &format!("{path}/"), depth + 1, closed, out);
        }
    }
    here.sort_by_key(|(_, parts)| parts[0].to_lowercase());
    out.extend(here.into_iter().map(|(index, parts)| TreeRow::File { index, name: parts[0].to_string(), depth }));
}

/// The folder that holds all of them, if there is one.
fn only_folder<'a>(inside: &[Item<'a>]) -> Option<&'a str> {
    let next = *inside.first().filter(|(_, parts)| parts.len() > 1)?.1.first()?;
    inside.iter().all(|(_, parts)| parts.len() > 1 && parts[0] == next).then_some(next)
}

pub(super) fn body(view: &Entity<PullsView>, height: Pixels, reading: bool, cx: &App) -> AnyElement {
    let (f, folded) = (&view.read(cx).files, view.read(cx).folded);
    let Some(diff) = f.diff.as_ref() else {
        let text = if reading { "Reading the changes" } else { "The changes were not read. Refresh reads them again." };
        return div().h(height).flex().items_center().justify_center().gap(px(8.)).type_label().text_color(t::help()).when(reading, |d| d.child(kit::spinner(20.))).child(text).into_any_element();
    };
    if diff.files.is_empty() {
        return kit::empty_state(icons::FILE, "No changed files", "Nothing is committed on this branch yet.").into_any_element();
    }
    let side = || {
        let list = div().flex_none().w(LIST).h_full().flex().flex_col().gap(px(8.)).child(files(view, f, diff.clone()));
        list.when(diff.cut, |d| d.child(kit::small("There are more changes than are shown here. The rest is on GitHub.")))
    };
    let lines = f.rows.as_ref().map(|rows| div().flex_1().min_h_0().child(kit::diff_view("pull-diff", rows, &f.scroll).line(f.line)));
    let shown = div().flex_1().min_w_0().h_full().flex().flex_col().children(f.shown().map(|file| head(view, f, file, folded))).children(lines);
    div().h(height).flex().gap(px(12.)).children((!folded).then(side)).child(shown).into_any_element()
}

/// The tree. Only the rows that are seen are laid out.
fn files(view: &Entity<PullsView>, f: &FilesView, diff: Arc<Diff>) -> Div {
    let (rows, closed, shown, view) = (f.tree.clone(), f.closed.clone(), f.file, view.clone());
    let columns = LineColumns::of(diff.files.iter().map(|file| (file.additions, file.deletions)));
    let list = uniform_list("pull-files", rows.len(), move |range, _, _| {
        range
            .map(|n| {
                let view = view.clone();
                let (depth, row) = match rows[n].clone() {
                    TreeRow::Folder { path, name, depth } => {
                        // The arrows have more air around them than the sign of a file: moved, so that
                        // both start at the same place.
                        let (icon, air) = if closed.contains(&path) { (icons::RIGHT, 3.) } else { (icons::DOWN, 1.) };
                        let row = kit::path_row(("tree", n), div().w(px(16.)).child(kit::icon(icon, 16.).ml(px(-air))), name).probe(format!("folder-{path}")).on_press(move |_, cx| {
                            view.update(cx, |p, cx| {
                                p.files.fold(&path);
                                cx.notify();
                            })
                        });
                        (depth, row)
                    }
                    TreeRow::File { index, name, depth } => {
                        let file = &diff.files[index];
                        let row = kit::path_row(("tree", n), kit::icon(icons::FILE, 16.), name)
                            .selected(shown == Some(index))
                            .trailing(columns.counts(file.additions, file.deletions))
                            .probe(format!("file-{}", file.path))
                            .on_press(move |_, cx| {
                                view.update(cx, |p, cx| {
                                    p.files.open(index);
                                    cx.notify();
                                })
                            });
                        (depth, row)
                    }
                };
                div().w_full().h(t::ROW + t::ROW_GAP).pl(px(12. * depth.min(6) as f32)).child(row)
            })
            .collect::<Vec<_>>()
    })
    .size_full()
    .track_scroll(&f.list);
    div().relative().flex_1().min_h_0().child(list).child(kit::scrollbar("pull-files-bar".into(), &f.list))
}

/// Above the lines: the button of the list, which file it is, what happened to it, and the way to
/// the next one.
fn head(view: &Entity<PullsView>, f: &FilesView, file: &FileDiff, folded: bool) -> Div {
    let list = {
        let view = view.clone();
        let (icon, label) = if folded { (UNFOLD, "Show the list of files") } else { (FOLD, "Hide the list of files") };
        kit::icon_button("filesFold", icon, label).size(24., 16.).probe("filesFold").on_click(move |_, _, cx| {
            view.update(cx, |p, cx| {
                p.folded = !p.folded;
                cx.notify();
            })
        })
    };
    let go = |forward: bool| {
        let (id, icon, label, key) = if forward { ("fileNext", icons::DOWN, "Next file", NEXT) } else { ("fileBefore", icons::UP, "Previous file", BEFORE) };
        let view = view.clone();
        kit::icon_button(id, icon, label).size(24., 16.).shortcut(key).disabled(f.beside(forward).is_none()).probe(id).on_click(move |_, window, cx| {
            view.update(cx, |p, cx| {
                p.files.step(forward);
                // At the end the button can no longer be pressed, and would keep the keys of the page.
                if p.files.beside(forward).is_none() {
                    window.blur(cx);
                }
                cx.notify();
            })
        })
    };
    let (folder, name) = file.path.rsplit_once('/').map_or((String::new(), file.path.clone()), |(folder, name)| (format!("{folder}/"), name.to_string()));
    let change = change_tag(file);
    let from = file.old_path.clone().filter(|old| *old != file.path).map(|old| format!("from {old}"));
    div()
        .flex_none()
        .h(t::ROW)
        .mb(px(8.))
        .flex()
        .items_center()
        .gap(px(8.))
        .type_label()
        // Its picture, not its box, starts on the edge of the lines.
        .child(div().flex_none().ml(px(-4.)).child(list))
        .child(
            // The folder gives way first: the name is what tells files apart.
            div()
                .min_w_0()
                .flex()
                .child(div().min_w_0().cut().text_color(t::muted()).child(folder))
                .child(div().flex_none().max_w(px(360.)).cut().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(name)),
        )
        .children(change)
        .child(div().flex_1().cut().type_small().text_color(t::muted()).children(from))
        .child(kit::line_counts(file.additions, file.deletions))
        .when(f.order.len() > 1, |d| d.child(div().flex_none().flex().child(go(false)).child(go(true))))
        .relative()
        .child(probe(format!("shown-{}", file.path)))
}

pub(super) fn change_tag(file: &FileDiff) -> Option<Div> {
    match file.change {
        FileChange::Added => Some(kit::tag("New", Tone::Good)),
        FileChange::Removed => Some(kit::tag("Deleted", Tone::Bad)),
        FileChange::Renamed => Some(kit::tag("Renamed", Tone::Plain)),
        FileChange::Copied => Some(kit::tag("Copied", Tone::Plain)),
        FileChange::Modified => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use commit_bird_core::workbench::pulls::parse_diff;
    use core::prelude::v1::test;

    fn diff(paths: &[&str], line: &str) -> Arc<Diff> {
        Arc::new(parse_diff(paths.iter().map(|p| format!("diff --git a/{p} b/{p}\n--- a/{p}\n+++ b/{p}\n@@ -1 +1 @@\n-a\n+{line}\n")).collect::<String>().as_bytes()))
    }

    fn said(rows: &[TreeRow]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                TreeRow::Folder { name, depth, .. } => format!("{}{name}/", " ".repeat(*depth)),
                TreeRow::File { name, depth, .. } => format!("{}{name}", " ".repeat(*depth)),
            })
            .collect()
    }

    const PATHS: [&str; 5] = ["README.md", "src/payments/retry/key.ts", "src/payments/retry/log.ts", "src/index.ts", "Docs/a.md"];

    #[test]
    fn the_button_of_the_list_has_its_two_signs() {
        for sign in [FOLD, UNFOLD] {
            assert!(icons::AppAssets.load(&sign.path()).ok().flatten().is_some_and(|svg| !svg.is_empty()), "{}", sign.path());
        }
    }

    #[test]
    fn folders_come_first_and_lone_ones_share_a_line() {
        let files = &diff(&PATHS, "b").files;
        assert_eq!(said(&tree(files, &BTreeSet::new())), ["Docs/", " a.md", "src/", " payments/retry/", "  key.ts", "  log.ts", " index.ts", "README.md"]);
        assert_eq!(said(&tree(files, &["src/payments/retry".to_string()].into())), ["Docs/", " a.md", "src/", " payments/retry/", " index.ts", "README.md"]);
        assert!(tree(&[], &BTreeSet::new()).is_empty());
    }

    #[test]
    fn a_new_read_keeps_the_open_file_and_a_finding_opens_its_folder() {
        let mut f = FilesView::default();
        f.set_diff(Some(diff(&PATHS, "b")));
        let path = |f: &FilesView| f.shown().unwrap().path.clone();
        assert_eq!(path(&f), "Docs/a.md");
        f.fold("src");
        assert!(!said(&f.tree).contains(&" index.ts".to_string()));
        f.show("src/payments/retry/log.ts", Some(1));
        assert_eq!((path(&f).as_str(), f.line, f.closed.len()), ("src/payments/retry/log.ts", Some(1), 0));
        // The same file with the same lines keeps its rows, with other lines it gets new ones.
        let rows = f.rows.clone().unwrap();
        f.set_diff(Some(diff(&PATHS[1..], "b")));
        assert!(Arc::ptr_eq(&rows, f.rows.as_ref().unwrap()) && path(&f) == "src/payments/retry/log.ts");
        f.set_diff(Some(diff(&PATHS[1..], "c")));
        assert!(!Arc::ptr_eq(&rows, f.rows.as_ref().unwrap()) && f.line == Some(1));
        // One file after the other, as the tree has them. A closed folder opens on the way.
        assert_eq!(f.order.iter().map(|n| f.diff.as_ref().unwrap().files[*n].path.as_str()).collect::<Vec<_>>(), ["Docs/a.md", "src/payments/retry/key.ts", "src/payments/retry/log.ts", "src/index.ts"]);
        f.fold("src/payments/retry");
        assert!(f.step(false) && path(&f) == "src/payments/retry/key.ts" && f.closed.is_empty());
        assert!(f.step(false) && !f.step(false) && path(&f) == "Docs/a.md");
        assert!(f.step(true) && f.step(true) && f.step(true) && !f.step(true) && path(&f) == "src/index.ts");
        f.show("src/payments/retry/log.ts", None);
        // A path that is not there changes nothing; a file that is gone gives way to the first.
        f.show("gone.ts", None);
        assert_eq!(path(&f), "src/payments/retry/log.ts");
        f.set_diff(Some(diff(&PATHS[..1], "b")));
        assert_eq!((path(&f).as_str(), f.line), ("README.md", None));
        f.set_diff(None);
        assert!(!f.is_read() && f.count().is_none());
    }
}
