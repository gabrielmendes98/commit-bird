//! The column beside the terminals: what the work changed in every repository, and the changes of
//! one file in a dialog.
use std::sync::Arc;
use std::time::{Duration, Instant};

use commit_bird_core::workbench::pulls::{PullRef, PullState};
use commit_bird_core::workbench::sessions::CodeSession;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::page::code;
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, DiffRows, DiffScroll, LineColumns, Tip, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::WorkbenchAction;
use crate::workbench::code::{CodeAction, TreeRead, WorkFile, WorkRead};
use crate::workbench::pulls::{PullAction, PullSpot};

/// So many files of a repository are listed until the person asks for all.
const FILES_SHOWN: usize = 30;
/// A press whose end the window was never told does not hold the list for longer.
const HELD: Duration = Duration::from_secs(10);

/// What the column remembers.
#[derive(Default)]
pub struct Changes {
    /// In a narrow window the column takes the place of the terminal.
    pub(super) instead: bool,
    /// The repository whose files are all listed.
    all_of: Option<String>,
    open: Option<OpenFile>,
    scroll: ScrollHandle,
    /// What the column showed when a button of the mouse went down on it, by session. It shows
    /// that until the button is up: a read that ends meanwhile would move the rows, and what is
    /// not under the pointer any more gets no click.
    held: Option<(Instant, String, WorkRead)>,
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

/// `beside`: it stands at the right of the terminal, down to the end of the window.
pub(super) fn column(view: &WorkspaceView, state: &AppState, session: &CodeSession, beside: bool, cx: &mut Context<WorkspaceView>) -> Div {
    let none = WorkRead::default();
    let held = view.code.changes.held.as_ref().filter(|(since, id, _)| *id == session.id && since.elapsed() < HELD).map(|(_, _, work)| work);
    let work = held.or_else(|| state.workbench.code.work.get(&session.id)).unwrap_or(&none);
    let (entity, id, shown) = (cx.entity(), session.id.clone(), work.clone());
    let hold = move |_: &MouseDownEvent, _: &mut Window, cx: &mut App| entity.update(cx, |v, _| v.code.changes.held = Some((Instant::now(), id.clone(), shown.clone())));
    let let_go = |v: &mut WorkspaceView, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<WorkspaceView>| {
        if v.code.changes.held.take().is_some() {
            cx.notify();
        }
    };
    // Not off during a read: a press then reads once more after it.
    let refresh = kit::icon_button("code-refresh", icons::REFRESH, "Refresh").size(24., 16.).probe("codeRefresh").on_click(view.act(code(CodeAction::RefreshWork(session.id.clone()))));
    let read = if work.loading { "Reading…".to_string() } else { clock(work.at).map_or_else(String::new, |at| format!("Read at {at}")) };
    let words = div().flex_1().min_w_0().flex().items_baseline().gap(px(8.)).child(kit::section_title("Changes")).child(kit::small(read));
    let head = div().flex_none().px(px(16.)).pt(px(12.)).pb(px(8.)).flex().items_center().child(words).child(to_the_edge(refresh));
    let goes_in = goes_in(work);
    let create = || pull(PullAction::OpenCreate(session.ticket_id.clone()));
    let (says, label, why_not, press) = match next(session, work) {
        Next::Create => (in_words(goes_in.clone()), "Create pull request", goes_in.err(), create()),
        Next::Push => (in_words(Ok(("New commits".into(), "are not in the pull request.".into()))), "Push the new commits", None, create()),
        Next::Open(pulls) => {
            let (label, to) = match pulls.as_slice() {
                [one] => ("Open pull request", pull(PullAction::Open { repository: one.repository.clone(), number: one.number })),
                _ => ("Open pull requests", Action::OpenPage(Page::Pulls)),
            };
            (in_words(Ok((state_of(&pulls), String::new()))), label, None, to)
        }
    };
    let button = kit::button("code-pull", label).primary().full().blocked(why_not).probe("codeCreatePull").on_click(view.act(press));
    let trees = work.trees.iter().enumerate().map(|(n, tree)| repository(view, session, n, tree, cx)).collect::<Vec<_>>();
    let list = div().px(px(16.)).pb(px(16.)).flex().flex_col().gap(px(16.)).children(work.error.clone().map(|e| kit::banner(Tone::Bad, e))).children(trees);
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .capture_any_mouse_down(hold)
        .capture_any_mouse_up(cx.listener(let_go))
        .on_mouse_up_out(MouseButton::Left, cx.listener(let_go))
        .child(probe("codeChanges"))
        .child(head)
        .child(div().flex_1().min_h_0().child(kit::scroll_area("code-changes", &view.code.changes.scroll, list)))
        .child(
            div()
                .flex_none()
                .px(px(16.))
                .pt(px(12.))
                .pb(if beside { t::FLOAT } else { px(0.) })
                .border_t_1()
                .border_color(t::divider())
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().relative().flex().flex_col().child(probe("codeGoesIn")).child(says).children(stays_out(work).map(|text| kit::quiet_state(Some(icons::WARNING), text, Tone::Warn).text_color(Tone::Warn.ink()))))
                .child(button),
        )
}

/// What the button under the list does.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// A repository with commits has no pull request, or only a closed one.
    Create,
    /// Every repository has its pull request, but not with the last commits.
    Push,
    /// Nothing is left to send.
    Open(Vec<PullRef>),
}

fn next(session: &CodeSession, work: &WorkRead) -> Next {
    let (mut pulls, mut new) = (Vec::new(), false);
    for tree in work.trees.iter().filter(|t| !t.no_change) {
        let known = session.worktrees.iter().find(|w| w.repository_id == tree.repository).and_then(|w| w.pull.as_ref());
        match known.filter(|pull| pull.state != PullState::Closed) {
            Some(pull) => {
                // A merged one takes no more commits.
                new |= pull.state == PullState::Open && tree.ahead > 0 && !tree.head.is_empty() && tree.head != pull.head_sha;
                pulls.push(pull.clone());
            }
            None if tree.ahead > 0 => return Next::Create,
            None => {}
        }
    }
    match (pulls.is_empty(), new) {
        (true, _) => Next::Create,
        (false, true) => Next::Push,
        (false, false) => Next::Open(pulls),
    }
}

/// "Pull request #7 is open.", or how many there are.
fn state_of(pulls: &[PullRef]) -> String {
    let merged = pulls.iter().filter(|pull| pull.state == PullState::Merged).count();
    match (pulls, merged) {
        ([one], 0) => format!("Pull request #{} is open.", one.number),
        ([one], _) => format!("Pull request #{} is merged.", one.number),
        (many, 0) => format!("{} pull requests are open.", many.len()),
        (many, n) if n == many.len() => format!("{n} pull requests are merged."),
        (many, n) => format!("{n} of {} pull requests merged.", many.len()),
    }
}

/// What a pull request of this session takes along, as the name that may be cut and the rest. Or
/// why there can be none.
fn goes_in(work: &WorkRead) -> Result<(String, String), &'static str> {
    let ready: Vec<&TreeRead> = work.trees.iter().filter(|t| !t.no_change && t.ahead > 0).collect();
    let commits = count(ready.iter().map(|t| t.ahead).sum(), "commit");
    match ready.as_slice() {
        [one] => Ok((format!("{}:", one.name), commits)),
        [] if work.trees.is_empty() && work.error.is_some() => Err("The work could not be read."),
        [] if work.trees.is_empty() => Err("The work is being read."),
        [] if work.trees.iter().all(|t| t.no_change) => Err("No repository needs a change."),
        [] => Err("There are no commits yet."),
        many => Ok((format!("{} repositories:", many.len()), commits)),
    }
}

fn in_words(goes_in: Result<(String, String), &'static str>) -> Div {
    let line = div().flex().gap(px(4.)).type_small().text_color(t::text());
    match goes_in {
        Ok((name, rest)) => line.child(div().flex_initial().cut().child(name)).child(div().flex_none().child(rest)),
        Err(why) => line.child(why),
    }
}

/// What is on this PC only and would not be in the pull request.
fn stays_out(work: &WorkRead) -> Option<String> {
    match work.trees.iter().filter(|t| !t.no_change).map(open_count).sum::<usize>() {
        0 => None,
        1 => Some("1 file is not committed".into()),
        n => Some(format!("{n} files are not committed")),
    }
}

fn open_count(tree: &TreeRead) -> usize {
    tree.open_files.len() + tree.more_open_files
}

/// A small button whose picture, not its box, ends on the right edge of the column.
fn to_the_edge(button: impl IntoElement) -> Div {
    div().flex_none().mr(px(-4.)).child(button)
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
    let words = div().id(("code-branch", n)).flex_initial().min_w_0().child(kit::small(tree.branch.clone()).cut());
    let copy = kit::icon_button(("code-copy-branch", n), icons::COPY, "Copy branch").size(20., 14.).probe(format!("codeCopyBranch{n}")).on_click(view.act(copy));
    // Right after the branch, as it is the branch that it copies.
    let branch = div().h(px(20.)).flex().items_center().gap(px(4.)).child(kit::with_tip(words, ("code-branch", n), tree.branch.clone())).child(copy);
    let summary = if tree.ahead == 0 { "No commits yet".to_string() } else { format!("{}, {}", count(tree.ahead, "commit"), count(tree.files.len() + tree.more_files, "file")) };
    let name = div().flex_1().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(tree.name.clone());
    let all = view.code.changes.all_of.as_ref() == Some(&tree.repository);
    let shown = if all { tree.files.len() } else { tree.files.len().min(FILES_SHOWN) };
    let hidden = tree.files.len() - shown;
    let open = open_count(tree);
    let rest = open - tree.open_files.len().min(FILES_SHOWN);
    // The rows reach over the edges with their wash, so that their words do not move in.
    let rows = || div().mx(px(-8.)).flex().flex_col();
    let columns = LineColumns::of(tree.files.iter().take(shown).map(|file| (file.added.unwrap_or(0), file.removed.unwrap_or(0))));
    div()
        .flex()
        .flex_col()
        .when(n > 0, |d| d.child(kit::divider().mb(px(12.))))
        .child(div().h(px(20.)).flex().items_center().gap(px(8.)).child(name).child(kit::small(summary).flex_none()))
        .child(branch)
        .children(tree.error.clone().map(|error| {
            div().mt(px(4.)).flex().gap(px(8.)).type_small().text_color(t::red_text()).child(kit::icon(icons::ERROR, 16.).flex_none()).child(div().flex_1().min_w_0().child(error))
        }))
        .when(shown > 0, |d| d.child(rows().mt(px(4.)).children(tree.files.iter().take(shown).enumerate().map(|(at, file)| changed(session, n, at, tree, file, columns, cx)))))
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
            let file = |(at, path): (usize, &String)| file_row(format!("code-open-{n}-{at}"), path);
            d.child(kit::small(format!("Not committed ({open})")).mt(px(8.)))
                .child(rows().children(tree.open_files.iter().take(FILES_SHOWN).enumerate().map(file)))
                .when(rest > 0, |d| d.child(kit::small(format!("and {rest} more")).pl(px(24.))))
        })
        .children(needed(view, session, n, tree, tree.ahead > 0 || open > 0))
}

/// Whether the repository needs a change at all. The question is there only while nothing was
/// done in it; an answer that does not fit any more says so and can be taken back.
fn needed(view: &WorkspaceView, session: &CodeSession, n: usize, tree: &TreeRead, touched: bool) -> Option<Div> {
    let (store, session, repository) = (view.store.clone(), session.id.clone(), tree.repository.clone());
    let set = move |on: bool, cx: &mut App| Store::dispatch(&store, code(CodeAction::SetNoChange { session: session.clone(), repository: repository.clone(), on }), cx);
    let line = div().mt(px(8.)).flex().items_center().gap(px(8.));
    match (tree.no_change, touched) {
        (false, true) => None,
        (false, false) if tree.error.is_some() => None,
        (on, false) => {
            let switch = kit::switch(("code-no-change", n), on).probe(format!("codeNoChange{n}")).on_change(move |on, _, cx| set(on, cx));
            Some(line.child(kit::help("No change needed here").flex_1()).child(switch))
        }
        (true, true) => {
            let undo = kit::button(("code-needs-change", n), "Undo").link().probe(format!("codeNeedsChange{n}")).on_click(move |_, _, cx| set(false, cx));
            Some(line.child(kit::help("Left out: marked as not needed").flex_1()).child(undo))
        }
    }
}

/// A file by its name, with its whole path in the tip.
fn file_row(id: String, path: &str) -> kit::Row {
    kit::path_row(SharedString::from(id), kit::icon(icons::FILE, 16.), name_of(path)).compact().clear().tip(Tip::new(path.to_string()))
}

/// A changed file: its name, what was added and removed, and a press that shows it.
fn changed(session: &CodeSession, n: usize, at: usize, tree: &TreeRead, file: &WorkFile, columns: LineColumns, cx: &mut Context<WorkspaceView>) -> kit::Row {
    let lines = match (file.added, file.removed) {
        (None, None) => kit::small("binary").flex_none(),
        (added, removed) => columns.counts(added.unwrap_or(0), removed.unwrap_or(0)),
    };
    let row = file_row(format!("code-file-{n}-{at}"), &file.path).trailing(lines).probe(format!("codeFile{n}-{at}"));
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
    fn the_line_above_the_button_says_what_goes_in() {
        let tree = |name: &str, ahead, open: usize, no_change| TreeRead { name: name.into(), ahead, open_files: vec!["a".into(); open], no_change, ..TreeRead::default() };
        let work = |trees: Vec<TreeRead>| WorkRead { trees: trees.into(), ..WorkRead::default() };
        let both = |work: &WorkRead| (goes_in(work).map(|(name, rest)| format!("{name} {rest}")), stays_out(work));
        let says = |text: &str| Ok(text.to_string());
        assert_eq!(both(&work(vec![tree("api", 2, 1, false), tree("web", 0, 0, false)])), (says("api: 2 commits"), Some("1 file is not committed".into())));
        assert_eq!(both(&work(vec![tree("api", 2, 0, false), tree("web", 1, 2, false)])), (says("2 repositories: 3 commits"), Some("2 files are not committed".into())));
        // What was marked as not needed stays out, with all that is in it.
        assert_eq!(both(&work(vec![tree("api", 1, 0, false), tree("web", 4, 3, true)])), (says("api: 1 commit"), None));
        assert_eq!(both(&work(vec![tree("api", 0, 1, false)])), (Err("There are no commits yet."), Some("1 file is not committed".into())));
        assert_eq!(both(&work(vec![tree("api", 0, 0, true)])), (Err("No repository needs a change."), None));
        assert_eq!(both(&work(vec![])), (Err("The work is being read."), None));
        assert_eq!(both(&WorkRead { error: Some("gone".into()), ..WorkRead::default() }), (Err("The work could not be read."), None));
    }

    #[test]
    fn the_button_follows_the_pull_requests_that_are_there() {
        use commit_bird_core::workbench::pulls::PullState::{Closed, Merged, Open};
        let sha = |c: char| c.to_string().repeat(40);
        let pull = |name: &str, number, state| PullRef::new(&format!("acme/{name}"), number, true, state, &sha('a'), 1).unwrap();
        // The session of two repositories with these pull requests, and the work read in them.
        let next = |api: Option<PullRef>, web: Option<PullRef>, work: [(usize, char, bool); 2]| {
            let tree = |name: &str, pull: Option<PullRef>| serde_json::json!({"repositoryId": name, "name": name, "original": "o", "path": "p", "branch": "b", "baseBranch": "main", "baseCommit": sha('0'), "pull": pull});
            let session = serde_json::json!({"id": "s", "ticketId": "t", "ticketNumber": 1, "workspace": "personal", "folder": "f", "worktrees": [tree("api", api), tree("web", web)], "createdAt": 1, "updatedAt": 1});
            let trees = ["api", "web"].into_iter().zip(work).map(|(name, (ahead, head, no_change))| TreeRead { repository: name.into(), ahead, head: sha(head), no_change, ..TreeRead::default() }).collect::<Vec<_>>();
            super::next(&serde_json::from_value(session).unwrap(), &WorkRead { trees: trees.into(), ..WorkRead::default() })
        };
        let (api, web) = (|state| Some(pull("api", 4, state)), |state| Some(pull("web", 9, state)));
        let (one, none, left_out) = ((1, 'a', false), (0, 'a', false), (1, 'a', true));
        // Nothing yet, or one of two: the dialog makes what is missing.
        assert_eq!(next(None, None, [one, one]), Next::Create);
        assert_eq!(next(None, None, [none, none]), Next::Create);
        assert_eq!(next(api(Open), None, [one, one]), Next::Create);
        assert_eq!(next(api(Closed), None, [one, none]), Next::Create);
        // Everything that has commits has its pull request: the button leads there.
        assert_eq!(next(api(Open), web(Open), [one, one]), Next::Open(vec![pull("api", 4, Open), pull("web", 9, Open)]));
        assert_eq!(next(api(Open), None, [one, none]), Next::Open(vec![pull("api", 4, Open)]));
        assert_eq!(next(api(Open), None, [one, left_out]), Next::Open(vec![pull("api", 4, Open)]));
        assert_eq!(next(api(Merged), None, [none, none]), Next::Open(vec![pull("api", 4, Merged)]));
        // Commits after it go into an open one, and not into a merged one.
        assert_eq!(next(api(Open), web(Open), [one, (2, 'b', false)]), Next::Push);
        assert_eq!(next(api(Merged), None, [(2, 'b', false), none]), Next::Open(vec![pull("api", 4, Merged)]));
        assert_eq!(next(api(Open), None, [(2, 'b', false), one]), Next::Create);

        let says = |states: &[PullState]| state_of(&states.iter().zip(4..).map(|(state, n)| pull("api", n, *state)).collect::<Vec<_>>());
        assert_eq!([says(&[Open]), says(&[Merged])], ["Pull request #4 is open.", "Pull request #4 is merged."]);
        assert_eq!([says(&[Open, Open]), says(&[Merged, Merged]), says(&[Open, Merged])], ["2 pull requests are open.", "2 pull requests are merged.", "1 of 2 pull requests merged."]);
    }

    #[test]
    fn names_and_counts_read_like_words() {
        assert_eq!(["src/pay/retry.rs", "README.md", "new folder/"].map(name_of), ["retry.rs", "README.md", "new folder"]);
        assert_eq!((count(1, "commit"), count(3, "file")), ("1 commit".to_string(), "3 files".to_string()));
        assert_eq!(clock(0), None);
        assert_eq!(clock(1_700_000_000_000).map(|at| at.len()), Some(5));
    }
}
