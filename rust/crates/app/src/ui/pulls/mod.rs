//! The Pull requests page: the list, one pull request with its files and reviews, and the two
//! dialogs that write to GitHub. The dialogs lie over every page, because the Board and the Code
//! page open them too.
//!
//! The page shows `state.workbench.pulls` and sends [`PullAction`]s. What only the page knows
//! (which part is open, the chosen file, what is being typed) is kept in [`PullsView`], which
//! follows the state once per frame. Every text here comes from GitHub, from commits or from an AI
//! tool, so it is only ever shown as plain text.
use commit_bird_core::workbench::TicketStatus;
use commit_bird_core::workbench::pulls::{Checks, ChecksState, PullRef, PullState};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme as t;
use crate::ui::fields;
use crate::ui::kit::{self, Tone, icons};
use crate::ui::shell::Frame;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::pulls::{PullRow, pull_label};
use crate::workbench::{PullAction, PullsState, WorkbenchAction, WorkbenchState, now_ms};

mod create;
mod files;
mod list;
mod open;
mod review;

use files::FilesView;

/// What is shown of an open pull request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Part {
    /// Its text, its checks and what people said.
    #[default]
    Overview,
    Files,
    /// Auto-review.
    Review,
}

/// What is open on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Opened {
    /// `owner/name` and number.
    Pull(String, u64),
    /// Ticket and repository: committed work without a pull request.
    Changes(String, String),
}

/// What the page remembers between frames.
pub struct PullsView {
    store: Entity<Store>,
    opened: Option<Opened>,
    part: Part,
    files: FilesView,
    /// The list of files is folded away. It stays so in every pull request, until it is asked for.
    folded: bool,
    /// A finding that was pressed while another pull request was open: where to go in its files.
    jump: Option<(Opened, String, Option<u32>)>,
    /// Where the list was scrolled to when something was opened.
    list_at: Point<Pixels>,
    create: Option<create::Fields>,
    post: Entity<TextareaState>,
    /// The last press on "Read" of the Code page that was followed.
    read_review: u64,
    /// The time of a running review is being counted.
    ticking: bool,
    _post: Subscription,
}

/// The view of the window that is open now.
struct Shown {
    owner: EntityId,
    view: Entity<PullsView>,
}

impl Global for Shown {}

fn shown(v: &WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Entity<PullsView> {
    let owner = cx.entity_id();
    if let Some(shown) = cx.try_global::<Shown>().filter(|shown| shown.owner == owner) {
        return shown.view.clone();
    }
    let store = v.store.clone();
    let view = cx.new(|cx| PullsView::new(store, window, cx));
    cx.observe(&view, |_, _, cx| cx.notify()).detach();
    cx.set_global(Shown { owner, view: view.clone() });
    view
}

/// Called for every frame, on every page: follows the state, and shows the dialogs.
pub fn begin_frame(v: &WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let s = &state.workbench.pulls;
    if state.page != Page::Pulls && s.create.is_none() && s.post.is_none() && !cx.has_global::<Shown>() {
        return;
    }
    let view = shown(v, window, cx);
    // Every page scrolls with the same handle, and the Code page shows changes of its own: what is
    // open is only followed while this page is shown.
    let at = (state.page == Page::Pulls).then(|| v.main_scroll.offset());
    if let Some(to) = view.update(cx, |p, cx| p.follow(&state.workbench, at, window, cx)) {
        v.main_scroll.set_offset(to);
    }
    create::dialog(&view, state, window, cx);
    review::dialog(&view, state, window, cx);
}

/// The page: what is open, or the list.
pub fn page(v: &WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let view = shown(v, window, cx);
    match view.read(cx).opened.clone() {
        Some(opened) => open::page(&view, &opened, state, window, cx),
        None => list::page(&view, state, window, cx),
    }
}

/// The keys of the files: N for the next one, P for the one before. Nothing is typed on this page
/// but in a dialog, which keeps its keys.
pub fn key_down(v: &WorkspaceView, event: &KeyDownEvent, cx: &mut Context<WorkspaceView>) {
    let state = &v.store.read(cx).state;
    if state.page != Page::Pulls || state.focus_active() || event.keystroke.modifiers.modified() || kit::dialog_is_open(cx) {
        return;
    }
    let forward = match event.keystroke.key.as_str() {
        key if key.eq_ignore_ascii_case(files::NEXT) => true,
        key if key.eq_ignore_ascii_case(files::BEFORE) => false,
        _ => return,
    };
    let Some(view) = cx.try_global::<Shown>().filter(|shown| shown.owner == cx.entity_id()).map(|shown| shown.view.clone()) else { return };
    view.update(cx, |p, cx| {
        if p.opened.is_some() && p.part == Part::Files && p.files.step(forward) {
            cx.notify();
        }
    });
}

impl PullsView {
    fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let post = fields::new_textarea("", "", window, cx);
        let typed = cx.subscribe(&post, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let text = fields::textarea_value(&input, cx);
                send(&this.store, PullAction::SetPostText(text), cx);
            }
        });
        Self { store, opened: None, part: Part::default(), files: FilesView::default(), folded: false, jump: None, list_at: Point::default(), create: None, post, read_review: 0, ticking: false, _post: typed }
    }

    /// Takes over what changed in the state. `at` is where the page is scrolled to, while it is the
    /// one that is shown. Returns where it has to be scrolled to, when something else is open now.
    fn follow(&mut self, w: &WorkbenchState, at: Option<Point<Pixels>>, window: &mut Window, cx: &mut Context<Self>) -> Option<Point<Pixels>> {
        let s = &w.pulls;
        let scroll = at.and_then(|at| self.follow_opened(s, at));
        create::follow(self, s.create.as_ref(), window, cx);
        if let Some(dialog) = &s.post
            && typed(&fields::textarea_value(&self.post, cx)) != dialog.text
        {
            self.post.update(cx, |input, cx| input.set_value(dialog.text.clone(), window, cx));
        }
        if s.review_run.is_some() && !self.ticking {
            self.count_time(cx);
        }
        scroll
    }

    /// The pull request or the changes that are open, and their files.
    fn follow_opened(&mut self, s: &PullsState, at: Point<Pixels>) -> Option<Point<Pixels>> {
        let opened = match (&s.open, &s.changes) {
            (Some((repository, number)), _) => Some(Opened::Pull(repository.clone(), *number)),
            (None, Some(changes)) => Some(Opened::Changes(changes.ticket.clone(), changes.repository.clone())),
            (None, None) => None,
        };
        let mut scroll = None;
        if opened != self.opened {
            if self.opened.is_none() {
                self.list_at = at;
            }
            scroll = Some(if opened.is_some() { Point::default() } else { self.list_at });
            self.files = FilesView::default();
            self.part = first_part(opened.as_ref(), s);
            self.opened = opened;
            // A still of the files shows the one with the most in it.
            if crate::shots::active() && self.part == Part::Files {
                let most = s.details.as_ref().and_then(|view| view.diff.files.iter().max_by_key(|f| f.additions + f.deletions));
                self.jump = self.opened.clone().zip(most).map(|(here, file)| (here, file.path.clone(), None));
            }
        }
        if self.opened.is_some() && self.read_review != s.read_review {
            (self.read_review, self.part) = (s.read_review, Part::Review);
        }
        let diff = match &self.opened {
            Some(Opened::Pull(..)) => s.details.as_ref().map(|view| view.diff.clone()),
            Some(Opened::Changes(..)) => s.changes.as_ref().and_then(|changes| changes.read.as_ref()).map(|read| read.diff.clone()),
            None => None,
        };
        self.files.set_diff(diff);
        if self.files.is_read() && self.jump.as_ref().is_some_and(|(to, ..)| self.opened.as_ref() == Some(to)) {
            let (_, path, line) = self.jump.take().expect("checked above");
            self.part = Part::Files;
            self.files.show(&path, line);
        }
        scroll
    }

    /// Draws the time of a running review anew every second, until it ends.
    fn count_time(&mut self, cx: &mut Context<Self>) {
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                let goes_on = this.update(cx, |this, cx| {
                    this.ticking = this.store.read(cx).state.workbench.pulls.review_run.is_some();
                    cx.notify();
                    this.ticking
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }
}

/// The part something opens with. A still opens the one it is about.
fn first_part(opened: Option<&Opened>, s: &PullsState) -> Part {
    match opened {
        Some(Opened::Changes(..)) => Part::Files,
        Some(Opened::Pull(..)) if crate::shots::active() => if s.last_review.is_some() { Part::Review } else { Part::Files },
        _ => Part::Overview,
    }
}

/// How many pull requests wait for a look.
pub fn waiting(s: &PullsState) -> usize {
    s.list.iter().filter(|row| waits(row)).count()
}

/// Somebody has to look at it: it is open, and its checks failed or a person asked for changes.
fn waits(row: &PullRow) -> bool {
    let failed = row.checks.is_some_and(|checks| checks.state() == ChecksState::Failed);
    row.pull.state == PullState::Open && (failed || row.review == Some(CHANGES_REQUESTED))
}

/// What `review_line` says when a person asked for changes.
const CHANGES_REQUESTED: &str = "Changes requested";

fn send(store: &Entity<Store>, action: PullAction, cx: &mut App) {
    Store::dispatch(store, Action::Workbench(WorkbenchAction::Pull(action)), cx);
}

/// What a press on a button does: one action.
fn act(store: &Entity<Store>, action: PullAction) -> kit::Click {
    let store = store.clone();
    Box::new(move |_, _, cx| send(&store, action.clone(), cx))
}

/// Text as the state keeps it, to tell what is typed from what was set by something else.
fn typed(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").chars().filter(|c| matches!(c, '\n' | '\t') || !c.is_control()).collect()
}

// ---------- words and tags that more than one part shows ----------

/// Its state in the colour that GitHub has for it.
/// The sign of a state and its tone.
fn state_sign(pull: &PullRef) -> (IconName, Tone) {
    match (pull.state, pull.draft) {
        (PullState::Open, true) => (icons::EDIT, Tone::Plain),
        (PullState::Open, false) => (icons::PULL_REQUEST, Tone::Good),
        (PullState::Merged, _) => (icons::DONE, Tone::Plain),
        (PullState::Closed, _) => (icons::CLOSE, Tone::Plain),
    }
}

fn state_tag(pull: &PullRef) -> Div {
    let (icon, tone) = state_sign(pull);
    let tag = kit::icon_tag(icon, pull_label(pull), tone);
    // No tone is violet. The theme has that colour for the words of a language.
    if pull.state == PullState::Merged { tag.bg(t::tag(t::code_keyword())).text_color(t::code_keyword()) } else { tag }
}

/// Something that is known about a pull request: a sign, words and a tone. The list shows it
/// without a surface, one under the other, and the page of the pull request as a tag.
struct Said {
    sign: IconName,
    words: String,
    tone: Tone,
}

impl Said {
    fn new(sign: IconName, words: impl Into<String>, tone: Tone) -> Self {
        Self { sign, words: words.into(), tone }
    }
    fn quiet(self) -> Div {
        kit::quiet_state(Some(self.sign), self.words, self.tone)
    }
    fn tag(self) -> Div {
        kit::icon_tag(self.sign, self.words, self.tone)
    }
}

/// What the checks say: in the list only what counts, on the page of the pull request every number.
fn checks_said(checks: &Checks, every: bool) -> Said {
    let text = |short: String| if every { format!("Checks: {}", checks.text()) } else { short };
    match checks.state() {
        ChecksState::None => Said::new(icons::NOT_CHOSEN, checks.text(), Tone::Plain),
        ChecksState::Passed => Said::new(icons::DONE, text("Checks passed".into()), Tone::Good),
        ChecksState::Failed => Said::new(icons::ERROR, text(format!("{} failed", plural(checks.failed as usize, "check", "checks"))), Tone::Bad),
        ChecksState::Running => Said::new(icons::CLOCK, text(format!("{} running", plural(checks.running as usize, "check", "checks"))), Tone::Warn),
        ChecksState::Unknown => Said::new(icons::WARNING, checks.text(), Tone::Warn),
    }
}

/// What people on GitHub said, from `review_line`.
fn people_said(said: &'static str) -> Said {
    match said {
        CHANGES_REQUESTED => Said::new(icons::WARNING, said, Tone::Warn),
        "Approved" => Said::new(icons::CHECK, said, Tone::Good),
        "Commented" => Said::new(icons::MEETING, said, Tone::Plain),
        _ => Said::new(icons::NOT_CHOSEN, said, Tone::Plain),
    }
}

/// "5 min ago", "3 days ago", and the date after a month.
fn age(then: i64) -> String {
    age_at(now_ms(), then.max(0) as u64)
}

fn age_at(now: u64, then: u64) -> String {
    const DAY: u64 = 86_400_000;
    match now.saturating_sub(then) / DAY {
        0 => crate::ui::shared::ago(now, then),
        1 => "yesterday".into(),
        days @ 2..=30 => format!("{days} days ago"),
        _ => chrono::DateTime::from_timestamp_millis(then as i64).map(|at| at.with_timezone(&chrono::Local).format("%b %-d, %Y").to_string()).unwrap_or_default(),
    }
}

/// "1 file", "3 files".
fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// What a column of the Board is called on the pages.
fn column_name(status: TicketStatus) -> &'static str {
    match status {
        TicketStatus::Todo => "To do",
        TicketStatus::InProgress => "In progress",
        TicketStatus::Review => "Review",
        TicketStatus::Done => "Done",
    }
}

/// The step the pull requests of a ticket lead to, with the button that takes it.
fn step_banner(store: &Entity<Store>, w: &WorkbenchState, ticket: &str) -> Option<kit::Banner> {
    let about = w.pulls.tickets.get(ticket)?;
    let to = about.offer?;
    let ticket = w.all_tickets.iter().find(|t| t.id == ticket)?;
    let said = if to == TicketStatus::Done { "Every pull request is merged." } else { "Every repository has its pull request." };
    let rest = match (about.moving, ticket.is_shared()) {
        (true, _) => " The ticket moves as soon as the Board is done with GitHub.",
        (_, true) => " Moving the ticket changes its issue on GitHub.",
        _ => "",
    };
    let button = kit::button(SharedString::from(format!("step-{}", ticket.id)), format!("Move to {}", column_name(to)))
        .raised()
        .working(about.moving)
        .probe(format!("pullStep{}", ticket.number))
        .on_click(act(store, PullAction::AcceptDone(ticket.id.clone())));
    Some(kit::banner(Tone::Good, format!("{said}{rest}")).title(format!("Ticket #{}: {}", ticket.number, crate::workbench::one_line(&ticket.title))).action(button))
}

#[cfg(test)]
mod tests {
    use super::*;
    use commit_bird_core::workbench::pulls::{PullReview, ReviewState};
    use core::prelude::v1::test;

    #[test]
    fn the_sidebar_counts_failed_checks_and_wanted_changes() {
        let review = PullReview { author: "bob".into(), state: ReviewState::ChangesRequested, commit: String::new(), body: String::new() };
        assert_eq!(crate::workbench::pulls::review_line(&[review]), CHANGES_REQUESTED);
        let s = crate::shots::shot("S42").0.workbench.pulls;
        let wanted = |row: &&crate::workbench::pulls::PullRow| row.checks.is_some_and(|c| c.failed > 0) || row.review == Some(CHANGES_REQUESTED);
        assert_eq!(waiting(&s), s.list.iter().filter(wanted).filter(|r| r.pull.state == PullState::Open).count());
        assert!(waiting(&s) > 0 && waiting(&s) < s.list.len());
        assert_eq!(waiting(&PullsState::default()), 0);
    }

    #[test]
    fn ages_go_from_minutes_to_a_date() {
        const HOUR: u64 = 3_600_000;
        let now = 1_764_230_400_000;
        assert_eq!([5 * 60_000, 3 * HOUR, 25 * HOUR, 80 * HOUR].map(|ms| age_at(now, now - ms)), ["5 min ago", "3 h ago", "yesterday", "3 days ago"]);
        assert!(age_at(now, now - 1000 * HOUR).ends_with("2025"));
    }

    #[test]
    fn typed_text_is_what_the_state_keeps() {
        assert_eq!(typed("a\r\nb\rc\td\u{7}"), "a\nb\nc\td");
    }
}
