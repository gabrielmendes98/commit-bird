//! One pull request, or the committed work of a ticket that has none yet: title and tags, then one
//! of its parts.
use commit_bird_core::workbench::pulls::{PullRef, PullReview, ReviewState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Opened, Part, PullsView, act, age, checks_said, files, people_said, plural, review, state_tag, step_banner};
use crate::controller::Store;
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::shell::{Frame, Header};
use crate::workbench::pulls::{PullSpot, PullWork, uncommitted_text};
use crate::workbench::{PullAction, PullsState, WorkbenchState, one_line};

/// What every part of the page needs to know about what is open.
pub(super) struct Subject {
    /// The id of the ticket.
    pub ticket: String,
    pub number: u64,
    /// The name of the repository in the session, as reviews use it.
    pub name: String,
    pub pull: Option<PullRef>,
    title: String,
    line: String,
}

fn subject(opened: &Opened, w: &WorkbenchState) -> Subject {
    let s = &w.pulls;
    match opened {
        Opened::Pull(repository, number) => {
            let row = s.row(repository, *number);
            let details = s.details.as_ref().map(|view| &view.details);
            let branch = details.map(|d| d.branch.clone()).filter(|b| !b.is_empty()).or_else(|| row.map(|r| r.branch.clone())).unwrap_or_default();
            // The branch it goes into first: the other one is long, and gives way.
            let into = details.map(|d| format!("{} ← ", d.base)).unwrap_or_default();
            Subject {
                ticket: row.map(|r| r.ticket.clone()).unwrap_or_default(),
                number: row.map(|r| r.ticket_number).unwrap_or_default(),
                name: row.map(|r| r.name.clone()).unwrap_or_else(|| repository.clone()),
                pull: details.map(|d| d.pull.clone()).or_else(|| row.map(|r| r.pull.clone())),
                title: details.map(|d| d.title.clone()).filter(|t| !t.is_empty()).or_else(|| row.map(|r| r.title.clone())).map(|t| one_line(&t)).unwrap_or_else(|| format!("{repository} #{number}")),
                line: format!("{into}{branch}"),
            }
        }
        Opened::Changes(id, name) => {
            let ticket = w.all_tickets.iter().find(|t| &t.id == id);
            Subject {
                ticket: id.clone(),
                number: ticket.map(|t| t.number).unwrap_or_default(),
                name: name.clone(),
                pull: None,
                title: ticket.map(|t| one_line(&t.title)).unwrap_or_else(|| "Changes".into()),
                line: s.changes.as_ref().map(|c| c.branch.clone()).unwrap_or_default(),
            }
        }
    }
}

pub(super) fn page(view: &Entity<PullsView>, opened: &Opened, state: &AppState, window: &mut Window, cx: &mut App) -> Frame {
    let w = &state.workbench;
    let s = &w.pulls;
    let about = subject(opened, w);
    let (store, part) = (view.read(cx).store.clone(), view.read(cx).part);
    let reading = s.work.contains(&PullWork::Details) || s.work.contains(&PullWork::Changes);
    let name = match &about.pull {
        Some(pull) => format!("{} #{}", about.name, pull.number),
        None => about.name.clone(),
    };
    let back = kit::icon_button("pull-back", icons::BACK, "All pull requests").probe("pullBack").on_click(act(&store, PullAction::CloseOpen));
    let mut header = Header::new(icons::PULL_REQUEST, name, about.line.clone()).back(back);
    header = match opened {
        Opened::Pull(repository, number) => {
            let link = PullAction::CopyLink { repository: repository.clone(), number: *number };
            header
                .tool(kit::icon_button("pull-link", icons::COPY, "Copy link").probe("pullLink").on_click(act(&store, link)))
                .tool(kit::icon_button("pull-refresh", icons::REFRESH, "Refresh").working(reading || s.work.contains(&PullWork::List)).probe("pullRefresh").on_click(act(&store, PullAction::Refresh)))
                .tool(review::button(view, &store, s, &about))
        }
        Opened::Changes(ticket, repository) => {
            let again = PullAction::OpenChanges { ticket: ticket.clone(), repository: repository.clone() };
            header
                .tool(kit::icon_button("pull-refresh", icons::REFRESH, "Read again").working(reading).probe("pullRefresh").on_click(act(&store, again)))
                .tool(review::button(view, &store, s, &about))
                .tool(kit::button("pull-create", "Create pull request").primary().probe("pullCreate").on_click(act(&store, PullAction::OpenCreate(ticket.clone()))))
        }
    };
    let error = s.errors.get(&PullSpot::Details).map(|text| kit::banner(Tone::Bad, text.clone()));
    // An answer that could not be read is said on every part, not only where the reviews are.
    let review = s.review_error(&about.ticket).map(|text| kit::banner(Tone::Bad, text.clone()).title("The review did not work"));
    let uncommitted = s.changes.as_ref().filter(|_| about.pull.is_none()).and_then(|c| c.read.as_ref()).and_then(|read| uncommitted_text(read.uncommitted)).map(|text| kit::banner(Tone::Warn, text).title("Not everything is committed"));
    let banners: Vec<kit::Banner> = [error, review, uncommitted, step_banner(&store, w, &about.ticket)].into_iter().flatten().collect();
    let above = banners.len();
    let body = div()
        .flex()
        .flex_col()
        .children(banners.into_iter().map(|banner| div().mb(px(12.)).child(banner)))
        .child(div().h(px(TITLE)).cut().type_display().text_color(t::strong()).child(about.title.clone()))
        .child(tags(s, &about))
        .child(parts(view, s, &about, part, cx))
        .child(match part {
            Part::Overview => overview(&store, w, &about, reading).into_any_element(),
            Part::Files => {
                // The files fill what is left of the window, so that only they scroll.
                let used = crate::ui::desktop::title() + t::HEADER + px(16. + TITLE + TAGS + PARTS + 26.) + px(BANNER) * above as f32;
                let height = (window.viewport_size().height - used).max(px(320.));
                files::body(view, height, reading, cx)
            }
            Part::Review => review::body(view, &store, w, &about).into_any_element(),
        });
    Frame::new(header, body)
}

/// With its title, one line of text and the gap under it.
const BANNER: f32 = 66.;
const TITLE: f32 = 30.;
const TAGS: f32 = 36.;
const PARTS: f32 = 52.;
/// Between two things in the line of the tags.
const GAP: Pixels = px(8.);

/// Under the title: the state, what the checks and people say as tags, then the facts. All of it has
/// one size and one gap, so that it stands on one line.
fn tags(s: &PullsState, about: &Subject) -> Div {
    let row = about.pull.as_ref().and_then(|pull| s.row(&pull.repository, pull.number));
    let details = s.details.as_ref().filter(|_| about.pull.is_some()).map(|view| &view.details);
    let checks = details.map(|d| d.checks).or_else(|| row.and_then(|r| r.checks));
    let size = match details {
        Some(d) => Some((d.additions, d.deletions, d.changed_files as usize)),
        None => s.changes.as_ref().and_then(|c| c.read.as_ref()).map(|read| {
            let files = &read.diff.files;
            (files.iter().map(|f| f.additions).sum(), files.iter().map(|f| f.deletions).sum(), files.len())
        }),
    };
    let commits = details.map(|details| plural(details.commits as usize, "commit", "commits"));
    let ticket = (about.number > 0).then(|| format!("Ticket #{}", about.number));
    let mut facts: Vec<Div> = vec![];
    if let Some((added, removed, count)) = size {
        facts.extend([kit::line_counts(added, removed).gap(GAP), div().flex_none().child(format!("in {}", plural(count, "file", "files")))]);
    }
    for word in [commits, ticket].into_iter().flatten() {
        if !facts.is_empty() {
            facts.push(div().flex_none().text_color(t::muted()).child("·"));
        }
        facts.push(div().flex_none().child(word));
    }
    // The last one gives way when there is no room.
    let last = facts.pop().map(|fact| fact.flex_1().cut());
    div()
        .h(px(TAGS))
        .pt(px(8.))
        .flex()
        .items_center()
        .gap(GAP)
        .overflow_hidden()
        .whitespace_nowrap()
        .type_small()
        .text_color(t::help())
        .child(about.pull.as_ref().map_or_else(|| kit::tag("No pull request yet", Tone::Plain), state_tag))
        .children(checks.as_ref().map(|checks| checks_said(checks, true).tag()))
        .children(row.and_then(|r| r.review).map(|said| people_said(said).tag()))
        .children(facts)
        .children(last)
}

/// Overview, Files and Auto-review, side by side.
fn parts(view: &Entity<PullsView>, s: &PullsState, about: &Subject, part: Part, cx: &App) -> Div {
    let files = view.read(cx).files.count();
    // As many as the page says: the findings of the newest review.
    let found = s.reviews.iter().find(|r| r.ticket_id == about.ticket).map(|r| r.findings.len());
    let all = [(Part::Overview, "Overview", None, "partOverview"), (Part::Files, "Files", files, "partFiles"), (Part::Review, "Auto-review", found.filter(|n| *n > 0), "partReview")];
    let shown = all.into_iter().filter(|(to, ..)| *to != Part::Overview || about.pull.is_some());
    div().h(px(PARTS)).pt(px(8.)).flex().gap(px(4.)).children(shown.map(|(to, label, count, probe)| {
        let view = view.clone();
        let label = count.map_or_else(|| label.to_string(), |count| format!("{label}  {count}"));
        kit::button(probe, label).quiet().on(part == to).probe(probe).on_click(move |_, _, cx| {
            view.update(cx, |p, cx| {
                p.part = to;
                cx.notify();
            })
        })
    }))
}

/// The text, what keeps the ticket from its next step, and what people said on GitHub.
fn overview(store: &Entity<Store>, w: &WorkbenchState, about: &Subject, reading: bool) -> Div {
    let s = &w.pulls;
    let Some(view) = s.details.as_ref() else {
        if !reading && s.errors.contains_key(&PullSpot::Details) {
            return div().flex().child(kit::button("pull-again", "Try again").probe("pullAgain").on_click(act(store, PullAction::Refresh)));
        }
        return div().py(px(40.)).flex().justify_center().items_center().gap(px(8.)).type_label().text_color(t::help()).child(kit::spinner(20.)).child("Reading the pull request");
    };
    let text = if view.body.trim().is_empty() { div().text_color(t::muted()).child("No description.") } else { plain(&view.body) };
    let mut first = author_message("pull-text", &view.details.author).body(text);
    if let Some(at) = view.opened_at {
        first = first.time(age(at));
    }
    let notes = s.tickets.get(&about.ticket).map(|t| t.notes.clone()).unwrap_or_default();
    let line = |note: String| {
        div().flex().gap(px(8.)).type_label().text_color(t::help()).child(kit::icon(icons::CLOCK, 16.).flex_none().mt(px(1.))).child(div().min_w_0().child(note))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(div().mx(px(-16.)).child(first))
        .when(!notes.is_empty(), |d| d.child(kit::card().flex().flex_col().gap(px(8.)).child(kit::section_title(format!("What ticket #{} waits for", about.number))).children(notes.into_iter().map(line))))
        .when(!view.reviews.is_empty(), |d| d.child(kit::divider()).child(div().mx(px(-16.)).flex().flex_col().gap(px(16.)).children(view.reviews.iter().enumerate().map(|(n, said)| person(n, said)))))
}

fn author_message(id: impl Into<ElementId>, login: &str) -> kit::Message {
    let message = kit::message(id, somebody(login));
    if login.is_empty() { message } else { message.picture(kit::avatar(login.to_string(), 40.).github()) }
}

fn somebody(login: &str) -> String {
    if login.is_empty() { "Somebody".into() } else { login.into() }
}

/// What a person said on GitHub. Plain text, as the description.
fn person(n: usize, said: &PullReview) -> impl IntoElement + use<> {
    let (tag, words) = match said.state {
        ReviewState::Approved => (Some(kit::icon_tag(icons::CHECK, "Approved", Tone::Good)), "Approved the changes."),
        ReviewState::ChangesRequested => (Some(kit::icon_tag(icons::WARNING, "Changes requested", Tone::Warn)), "Asked for changes."),
        ReviewState::Dismissed => (Some(kit::tag("Dismissed", Tone::Plain)), "This review was dismissed."),
        ReviewState::Commented | ReviewState::Other => (None, "Left comments on the files."),
    };
    let text = if said.body.trim().is_empty() { div().text_color(t::help()).child(words) } else { plain(&said.body) };
    author_message(("pull-review", n), &said.author).body(div().flex().flex_col().gap(px(6.)).children(tag.map(|tag| div().flex().child(tag))).child(text))
}

/// Text of somebody else with its own lines, and nothing in it has a meaning.
pub(super) fn plain(text: &str) -> Div {
    div().min_w_0().child(text.trim_end().to_string())
}
