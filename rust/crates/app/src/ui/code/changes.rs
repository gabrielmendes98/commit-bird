//! The column beside the terminals: what the work changed in every repository, and the changes of
//! one file in a dialog.
use std::sync::Arc;

use copilot_core::workbench::sessions::CodeSession;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::page::code;
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, DiffRows, DiffScroll, Tip, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::WorkbenchAction;
use crate::workbench::code::{CodeAction, TreeRead, WorkFile, WorkRead};
use crate::workbench::pulls::{PullAction, PullSpot};

/// So many files of a repository are listed until the person asks for all.
const FILES_SHOWN: usize = 30;

/// What the column remembers.
#[derive(Default)]
pub struct Changes {
    /// In a narrow window the column takes the place of the terminal.
    pub(super) instead: bool,
    /// The repository whose files are all listed.
    all_of: Option<String>,
    open: Option<OpenFile>,
    scroll: ScrollHandle,
}

/// The file in the dialog.
struct OpenFile {
    ticket: String,
    repository: String,
    path: String,
    rows: Option<Arc<DiffRows>>,
    scroll: DiffScroll,
}

impl Changes {
    /// Shows the changes of this file. They are read by [`PullAction::OpenChanges`].
    pub fn show_file(&mut self, ticket: &str, repository: &str, path: &str) {
        self.open = Some(OpenFile { ticket: ticket.into(), repository: repository.into(), path: path.into(), rows: None, scroll: DiffScroll::default() });
    }
}

fn pull(action: PullAction) -> Action {
    Action::Workbench(WorkbenchAction::Pull(action))
}

pub(super) fn column(view: &WorkspaceView, state: &AppState, session: &CodeSession, cx: &mut Context<WorkspaceView>) -> Div {
    let none = WorkRead::default();
    let work = state.workbench.code.work.get(&session.id).unwrap_or(&none);
    let refresh = kit::icon_button("code-refresh", icons::REFRESH, "Refresh").disabled(work.loading).probe("codeRefresh").on_click(view.act(code(CodeAction::RefreshWork(session.id.clone()))));
    let read = if work.loading { "Reading…".to_string() } else { clock(work.at).map_or_else(String::new, |at| format!("Read at {at}")) };
    let words = div().flex_1().min_w_0().flex().items_baseline().gap(px(8.)).child(kit::section_title("Changes")).child(kit::small(read));
    let head = div().flex_none().pl(px(16.)).pr(px(8.)).pt(px(12.)).pb(px(8.)).flex().items_center().child(words).child(refresh);
    let no_work = !work.trees.is_empty() && work.trees.iter().all(|t| t.no_change);
    let create = kit::button("code-pull", "Create pull request")
        .primary()
        .full()
        .blocked(no_work.then_some("No repository of this ticket needs a change."))
        .probe("codeCreatePull")
        .on_click(view.act(pull(PullAction::OpenCreate(session.ticket_id.clone()))));
    let trees = work.trees.iter().enumerate().map(|(n, tree)| repository(view, session, n, tree, cx)).collect::<Vec<_>>();
    let list = div().px(px(16.)).pb(px(16.)).flex().flex_col().gap(px(16.)).children(work.error.clone().map(|e| kit::banner(Tone::Bad, e))).children(trees);
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .child(probe("codeChanges"))
        .child(head)
        .child(div().flex_1().min_h_0().child(kit::scroll_area("code-changes", &view.code.changes.scroll, list)))
        .child(div().flex_none().p(px(16.)).border_t_1().border_color(t::divider()).child(create))
}

/// "14:05", of milliseconds since 1970.
fn clock(at: u64) -> Option<String> {
    let at = chrono::DateTime::from_timestamp_millis(i64::try_from(at).ok().filter(|at| *at > 0)?)?;
    Some(at.with_timezone(&chrono::Local).format("%H:%M").to_string())
}

fn count(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// The last part of a path, also of a folder that ends in a slash.
fn name_of(path: &str) -> String {
    path.rsplit('/').find(|part| !part.is_empty()).unwrap_or(path).to_string()
}

fn repository(view: &WorkspaceView, session: &CodeSession, n: usize, tree: &TreeRead, cx: &mut Context<WorkspaceView>) -> Div {
    let copy = code(CodeAction::CopyBranch { session: session.id.clone(), repository: tree.repository.clone() });
    let words = div().id(("code-branch", n)).flex_1().min_w_0().child(kit::small(tree.branch.clone()).cut());
    let branch = div()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(kit::with_tip(words, ("code-branch", n), tree.branch.clone()))
        .child(kit::icon_button(("code-copy-branch", n), icons::COPY, "Copy branch").size(24., 16.).probe(format!("codeCopyBranch{n}")).on_click(view.act(copy)));
    let files = tree.files.len() + tree.more_files;
    let summary = if tree.ahead == 0 { "No commits yet".to_string() } else { format!("{}, {}", count(tree.ahead, "commit"), count(files, "file")) };
    let unchanged = {
        let (store, session, repository) = (view.store.clone(), session.id.clone(), tree.repository.clone());
        let set = move |on: bool, _: &mut Window, cx: &mut App| Store::dispatch(&store, code(CodeAction::SetNoChange { session: session.clone(), repository: repository.clone(), on }), cx);
        kit::switch(("code-no-change", n), tree.no_change).probe(format!("codeNoChange{n}")).on_change(set)
    };
    let all = view.code.changes.all_of.as_ref() == Some(&tree.repository);
    let shown = if all { tree.files.len() } else { tree.files.len().min(FILES_SHOWN) };
    let hidden = tree.files.len() - shown;
    let open = tree.open_files.len() + tree.more_open_files;
    let rest = open - tree.open_files.len().min(FILES_SHOWN);
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .when(n > 0, |d| d.child(kit::divider().mb(px(12.))))
        .child(div().flex().items_center().gap(px(8.)).child(div().flex_1().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(tree.name.clone())).child(kit::small(summary).flex_none()))
        .child(branch)
        .children(tree.error.clone().map(|error| {
            div().flex().gap(px(8.)).type_small().text_color(t::red_text()).child(kit::icon(icons::ERROR, 16.).flex_none()).child(div().flex_1().min_w_0().child(error))
        }))
        .children(tree.files.iter().take(shown).enumerate().map(|(at, file)| changed(session, n, at, tree, file, cx)))
        .when(hidden > 0, |d| {
            let (entity, repository) = (cx.entity(), tree.repository.clone());
            let all = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                entity.update(cx, |v, cx| {
                    v.code.changes.all_of = Some(repository.clone());
                    cx.notify();
                })
            };
            d.child(div().flex().child(kit::button(("code-all-files", n), format!("Show {hidden} more")).link().probe(format!("codeAllFiles{n}")).on_click(all)))
        })
        .when(all && tree.more_files > 0, |d| d.child(kit::small(format!("{} more are not listed.", tree.more_files))))
        .when(open > 0, |d| {
            d.child(kit::small(format!("Not committed ({open})")).mt(px(8.)))
                .children(tree.open_files.iter().take(FILES_SHOWN).enumerate().map(|(at, path)| {
                    let id = SharedString::from(format!("code-open-{n}-{at}"));
                    let words = div().id(id.clone()).h(px(24.)).pl(px(8.)).flex().items_center().type_label().text_color(t::muted()).child(div().cut().child(name_of(path)));
                    kit::with_tip(words, id, path.clone())
                }))
                .when(rest > 0, |d| d.child(kit::small(format!("and {rest} more")).pl(px(8.))))
        })
        .child(div().mt(px(8.)).flex().items_center().gap(px(8.)).child(kit::help("No change needed here").flex_1()).child(unchanged))
}

/// A changed file: its name, what was added and removed, and a press that shows it.
fn changed(session: &CodeSession, n: usize, at: usize, tree: &TreeRead, file: &WorkFile, cx: &mut Context<WorkspaceView>) -> kit::Row {
    let lines = if file.added.is_none() && file.removed.is_none() {
        div().child(kit::small("binary"))
    } else {
        let part = |sign: &str, n: Option<u64>, tone: Tone| n.filter(|n| *n > 0).map(|n| div().text_color(tone.ink()).child(format!("{sign}{n}")));
        div().flex().gap(px(6.)).type_small().children(part("+", file.added, Tone::Good)).children(part("-", file.removed, Tone::Bad))
    };
    let id = SharedString::from(format!("code-file-{n}-{at}"));
    let row = kit::row(id, name_of(&file.path)).icon(icons::FILE).trailing(lines.flex_none()).tip(Tip::new(file.path.clone())).probe(format!("codeFile{n}-{at}"));
    // What needs no change has no part in the pull request, and its changes are not read.
    if tree.no_change {
        return row.disabled(true);
    }
    let (entity, ticket, repository, path) = (cx.entity(), session.ticket_id.clone(), tree.name.clone(), file.path.clone());
    row.on_click(move |_, _, cx| {
        let read = PullAction::OpenChanges { ticket: ticket.clone(), repository: repository.clone() };
        let store = entity.update(cx, |v, cx| {
            v.code.changes.show_file(&ticket, &repository, &path);
            cx.notify();
            v.store.clone()
        });
        Store::dispatch(&store, pull(read), cx);
    })
}

/// The changes of the file that was pressed. They are put into rows once, when they came.
pub(super) fn file_dialog(view: &mut WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let pulls = &state.workbench.pulls;
    if state.page != Page::Code || state.focus_active() {
        view.code.changes.open = None;
    }
    let Some(open) = view.code.changes.open.as_mut() else { return };
    let read = pulls.changes.as_ref().filter(|c| c.ticket == open.ticket && c.repository == open.repository);
    let file = read.and_then(|c| c.read.as_ref()).map(|read| read.diff.files.iter().find(|f| f.path == open.path));
    if let (None, Some(Some(file))) = (&open.rows, &file) {
        open.rows = Some(kit::diff_rows(file));
    }
    let says: SharedString = match (&file, read) {
        (Some(None), _) => "This file has no committed changes any more. Press Refresh to read the list again.".into(),
        (_, None) => pulls.errors.get(&PullSpot::Details).cloned().unwrap_or_else(|| "The changes could not be read.".into()).into(),
        _ => "Reading the changes…".into(),
    };
    let (rows, scroll, path, repository) = (open.rows.clone(), open.scroll.clone(), open.path.clone(), open.repository.clone());
    let (entity, store) = (cx.entity(), view.store.clone());
    kit::dialog_when(true, "code-file", window, cx, move |window, _| {
        let (entity, store) = (entity.clone(), store.clone());
        let height = (f32::from(window.viewport_size().height) - 280.).clamp(200., 640.);
        let body = match &rows {
            Some(rows) => div().relative().w_full().h(px(height)).child(kit::diff_view("code-diff", rows, &scroll)).child(probe("codeDiff")),
            None => kit::help(says.clone()),
        };
        kit::dialog(name_of(&path)).sentence(format!("{repository}/{path}")).body(body).width(960.).cancel("Close").on_close(move |_, cx| {
            entity.update(cx, |v, cx| {
                v.code.changes.open = None;
                cx.notify();
            });
            Store::dispatch(&store, pull(PullAction::CloseOpen), cx);
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn names_and_counts_read_like_words() {
        assert_eq!(["src/pay/retry.rs", "README.md", "new folder/"].map(name_of), ["retry.rs", "README.md", "new folder"]);
        assert_eq!((count(1, "commit"), count(3, "file")), ("1 commit".to_string(), "3 files".to_string()));
        assert_eq!(clock(0), None);
        assert_eq!(clock(1_700_000_000_000).map(|at| at.len()), Some(5));
    }
}
