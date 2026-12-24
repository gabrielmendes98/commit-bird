//! The list: one post for each pull request of the tickets of this workspace, then the work that
//! has none yet.
use std::collections::BTreeSet;

use commit_bird_core::workbench::pulls::PullState;
use commit_bird_core::workbench::{PullRef, RepoPurpose, Ticket};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{PullsView, act, age, checks_said, people_said, send, state_sign, state_tag, step_banner, waits};
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Tip, Tone, icons, menu_row};
use crate::ui::shell::{Frame, page_header};
use crate::workbench::pulls::{PullFilter, PullRow, PullSpot, PullWork};
use crate::workbench::{PullAction, WorkbenchState, one_line};

/// Work on a ticket in repositories that have no pull request yet.
struct Ahead {
    ticket: Ticket,
    /// By the names they have in the session.
    repositories: Vec<String>,
}

/// The tickets of this workspace with such work, newest first.
fn ahead(w: &WorkbenchState) -> Vec<Ahead> {
    let mut all: Vec<Ahead> = w
        .tickets
        .iter()
        .filter_map(|ticket| {
            let session = w.code.sessions.iter().filter(|s| s.ticket_id == ticket.id && !s.closed).max_by_key(|s| s.created_at)?;
            let changes = |id: &str| ticket.repositories.iter().any(|r| r.repository_id == id && r.purpose == RepoPurpose::Change);
            // As `tree_names` of the workbench: a name that is there twice gets a number.
            let mut taken = BTreeSet::new();
            let names: Vec<(String, bool)> = session
                .worktrees
                .iter()
                .filter(|tree| (changes(&tree.repository_id) || tree.pull.is_some()) && !(tree.no_change && tree.pull.is_none()))
                .map(|tree| {
                    let name = one_line(&tree.name);
                    let unique = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name} {n}") }).find(|name| taken.insert(name.to_lowercase())).unwrap_or_default();
                    (unique, tree.pull.is_none())
                })
                .collect();
            let repositories: Vec<String> = names.into_iter().filter(|(_, without)| *without).map(|(name, _)| name).collect();
            (!repositories.is_empty()).then(|| Ahead { ticket: ticket.clone(), repositories })
        })
        .collect();
    all.sort_by(|a, b| b.ticket.number.cmp(&a.ticket.number));
    all
}

/// What waits for somebody first, then open, draft, merged and closed; the newest first in each.
fn in_order(mut rows: Vec<&PullRow>) -> Vec<&PullRow> {
    let group = |row: &PullRow| match (row.pull.state, row.pull.draft) {
        _ if waits(row) => 0,
        (PullState::Open, false) => 1,
        (PullState::Open, true) => 2,
        (PullState::Merged, _) => 3,
        (PullState::Closed, _) => 4,
    };
    rows.sort_by_key(|row| (group(row), std::cmp::Reverse((row.opened_at, row.pull.number))));
    rows
}

pub(super) fn page(view: &Entity<PullsView>, state: &AppState, window: &Window, cx: &App) -> Frame {
    let store = view.read(cx).store.clone();
    let w = &state.workbench;
    let s = &w.pulls;
    let reading = s.work.contains(&PullWork::List);
    let ahead = ahead(w);
    let read = match s.read_at {
        _ if reading => Some("Reading".to_string()),
        Some(at) => Some(format!("Last read {}", age(at as i64))),
        None => None,
    };
    let header = match read {
        Some(text) => page_header(Page::Pulls).tool(kit::small(text)),
        None => page_header(Page::Pulls),
    };
    let header = header.tool(kit::icon_button("pulls-refresh", icons::REFRESH, "Refresh").working(reading).probe("pullsRefresh").on_click(act(&store, PullAction::Refresh)));
    let error = s.errors.get(&PullSpot::List).map(|text| {
        let again = kit::button("pulls-again", "Try again").raised().working(reading).probe("pullsAgain").on_click(act(&store, PullAction::Refresh));
        kit::banner(Tone::Bad, text.clone()).title("The pull requests could not be read").action(again)
    });
    // A failed "Create pull request" without a dialog: the reason stays here.
    let create = s.errors.get(&PullSpot::Create).filter(|_| s.create.is_none()).map(|text| kit::banner(Tone::Bad, text.clone()));
    let steps = w.tickets.iter().filter_map(|ticket| step_banner(&store, w, &ticket.id));
    let body = div().flex().flex_col().gap(px(16.)).children(error).children(create).children(steps);
    let shown = in_order(s.shown());
    let wide = window.viewport_size().width >= px(1100.);
    if s.list.is_empty() && ahead.is_empty() {
        let height = crate::ui::shell::body_height(window, state);
        return Frame::new(header, body.min_h(height).child(nothing(&store, reading && s.read_at.is_none(), state)));
    }
    let chips = div().flex().flex_wrap().items_center().gap(px(8.)).children(PullFilter::ALL.map(|filter| {
        let id = filter.label().to_lowercase();
        kit::filter_chip(SharedString::from(format!("filter-{id}")), filter.label())
            .count(s.count(filter))
            .on(s.filter == filter)
            .probe(format!("pullsFilter{}", filter.label()))
            .on_click(act(&store, PullAction::SetFilter(filter)))
    }));
    let body = body
        .child(chips)
        .child(match shown.is_empty() {
            true => none_of(&store, s.filter).into_any_element(),
            false => groups(&store, &shown, wide).into_any_element(),
        })
        .when(s.more, |d| d.child(kit::help("Only the newest repositories were read. Close sessions you do not need any more to see the older ones.")))
        .when(s.filter == PullFilter::All && !ahead.is_empty(), |d| d.child(work_ahead(&store, w, ahead)));
    Frame::new(header, body)
}

/// The priority rows are already first in `in_order`. Only show the
/// section labels when a visible pull request needs attention.
fn groups(store: &Entity<Store>, shown: &[&PullRow], wide: bool) -> Div {
    let (attention, rest) = shown.split_at(shown.partition_point(|row| waits(row)));
    let rows = |items: &[&PullRow]| div().flex().flex_col().gap(px(8.)).children(items.iter().map(|row| post(store, row, wide)));
    if attention.is_empty() {
        return rows(rest);
    }
    let heading = |title: &'static str, count| div().flex().items_center().gap(px(8.)).child(kit::section_title(title)).child(kit::count(count));
    div().flex().flex_col().gap(px(10.))
        .child(heading("Needs attention", attention.len()))
        .child(rows(attention))
        .when(!rest.is_empty(), |d| d.child(heading("Other pull requests", rest.len()).mt(px(10.))).child(rows(rest)))
}

/// One pull request, as a post of a forum: what it is at the left, how it stands at the right.
fn post(store: &Entity<Store>, row: &PullRow, wide: bool) -> impl IntoElement + use<> {
    let words = [Some(format!("{} #{}", row.name, row.pull.number)), Some(format!("Ticket #{}", row.ticket_number)), row.opened_at.map(age)];
    let open = PullAction::Open { repository: row.pull.repository.clone(), number: row.pull.number };
    let title = div().cut().type_heading().text_color(t::strong()).child(one_line(&row.title));
    // One text, so that it ends in dots wherever there is no more room.
    let about = div().cut().type_label().text_color(t::help()).child(words.into_iter().flatten().collect::<Vec<_>>().join("  ·  "));
    let (people, checks, state) = (row.review.map(|said| people_said(said).quiet()), row.checks.as_ref().map(|checks| checks_said(checks, false).quiet()), state_tag(&row.pull));
    let line = |gap: f32| div().flex().items_center().gap(px(gap));
    let lines = || div().flex_1().min_w_0().flex().flex_col().gap(px(2.));
    let says = if wide {
        // In columns, so that they can be compared down the list.
        let column = |width: f32, el: Option<Div>| div().flex_none().w(px(width)).flex().children(el);
        line(16.).child(lines().child(title).child(about)).child(line(8.).flex_none().child(column(136., people)).child(column(132., checks)).child(column(72., Some(state)).justify_end()))
    } else {
        // Beside both lines they would leave the title too little.
        let end = line(8.).flex_none().children(people).children(checks);
        line(0.).child(lines().child(line(12.).child(title.flex_1()).child(state.flex_none())).child(line(12.).child(about.flex_1()).child(end)))
    };
    let id = SharedString::from(format!("pull-{}-{}", row.pull.repository, row.pull.number));
    let post = kit::post(id.clone())
        .low()
        .probe(format!("pull-{}-{}", row.name, row.pull.number))
        .on_click(act(store, open))
        .child(tile(Some(&row.pull), waits(row)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(says)
                .children(row.problem.clone().map(|text| {
                    div().mt(px(8.)).flex().gap(px(6.)).type_label().text_color(t::red_text()).child(kit::icon(icons::ERROR, 16.).flex_none().mt(px(1.))).child(div().min_w_0().child(text))
                })),
        );
    // The branch is too long for a row of any width.
    let around = div().id(SharedString::from(format!("{id}-branch"))).w_full().child(post);
    if row.branch.is_empty() { around } else { kit::with_tip(around, SharedString::from(format!("{id}-branch")), Tip::new(row.branch.clone())) }
}

/// The picture of a post: the sign of its state, or a repository where there is no pull request. The
/// red mark is the one of the count in the sidebar, on what is in it.
fn tile(pull: Option<&PullRef>, waits: bool) -> Div {
    let (sign, ink) = match pull.map(|pull| (pull.state, state_sign(pull))) {
        Some((PullState::Merged, (sign, _))) => (sign, t::code_keyword()),
        Some((_, (sign, Tone::Plain))) => (sign, t::help()),
        Some((_, (sign, tone))) => (sign, tone.ink()),
        None => (icons::PROJECTS, t::help()),
    };
    let mark = || div().absolute().right(px(-5.)).bottom(px(-5.)).p(px(3.)).rounded_full().bg(t::panel()).child(div().size(px(12.)).rounded_full().bg(t::red()));
    div()
        .relative()
        .flex_none()
        .size(px(40.))
        .rounded(t::RADIUS_8)
        .bg(t::wash(ink))
        .flex()
        .items_center()
        .justify_center()
        .child(kit::icon(sign, 20.).text_color(ink))
        .when(waits, |d| d.child(mark()))
}

/// Tickets with committed work that still needs a pull request.
fn work_ahead(store: &Entity<Store>, w: &WorkbenchState, ahead: Vec<Ahead>) -> impl IntoElement + use<> {
    let rows = ahead.into_iter().map(|Ahead { ticket, repositories }| {
        let number = ticket.number;
        let notes = w.pulls.tickets.get(&ticket.id).map(|about| about.notes.join(" ")).filter(|text| !text.is_empty()).unwrap_or_else(|| format!("No pull request yet: {}.", repositories.join(", ")));
        let changes = kit::button(SharedString::from(format!("changes-{}", ticket.id)), "See changes").raised().probe(format!("pullsChanges{number}"));
        let changes = match repositories.as_slice() {
            [one] => changes.on_click(act(store, PullAction::OpenChanges { ticket: ticket.id.clone(), repository: one.clone() })),
            _ => {
                let (store, ticket, names) = (store.clone(), ticket.id.clone(), repositories.clone());
                changes.menu(move |_, _| {
                    let row = |name: &String| {
                        let (store, action) = (store.clone(), PullAction::OpenChanges { ticket: ticket.clone(), repository: name.clone() });
                        menu_row(name.clone()).probe(format!("pullsChanges-{name}")).on_pick(move |_, cx| send(&store, action.clone(), cx)).into()
                    };
                    names.iter().map(row).collect()
                })
            }
        };
        let create = kit::button(SharedString::from(format!("create-{}", ticket.id)), "Create pull request").primary().probe(format!("pullsCreateFor{number}")).on_click(act(store, PullAction::OpenCreate(ticket.id.clone())));
        kit::post(SharedString::from(format!("ahead-{}", ticket.id)))
            .low()
            .child(tile(None, false))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().cut().type_heading().text_color(t::strong()).child(one_line(&ticket.title)))
                    .child(div().cut().type_label().text_color(t::help()).child(format!("Ticket #{number}  ·  {notes}"))),
            )
            .child(div().flex_none().flex().gap(px(8.)).child(changes).child(create))
    });
    div().mt(px(8.)).flex().flex_col().gap(px(8.)).child(kit::section_title("Work without a pull request")).children(rows)
}

/// What the page is for while there is nothing to list.
fn nothing(store: &Entity<Store>, first_read: bool, state: &AppState) -> Div {
    if first_read {
        return kit::empty_state(icons::PULL_REQUEST, "Loading pull requests", "Checking GitHub for reviews and checks.").flex_1().justify_center().child(kit::spinner(20.));
    }
    let started = state.workbench.code.sessions.iter().any(|s| s.workspace == state.workbench.active().id);
    let (page, label) = if started { (Page::Code, "Open Code") } else { (Page::Board, "Open Board") };
    let store = store.clone();
    let icon = if started { icons::CODE } else { icons::BOARD };
    let open = kit::button("pulls-first", label).icon(icon).primary().probe("pullsFirst")
        .on_click(move |_, _, cx| Store::dispatch(&store, Action::OpenPage(page), cx));
    kit::empty_page(icons::PULL_REQUEST, "No pull requests yet", "Commit changes for a ticket, then open a pull request to track its checks and reviews here.", vec![open])
}

/// The chosen chip leaves nothing.
fn none_of(store: &Entity<Store>, filter: PullFilter) -> Div {
    let title = if filter == PullFilter::All { "No pull requests yet".to_string() } else { format!("No {} pull requests", filter.label().to_lowercase()) };
    let empty = kit::empty_state(icons::PULL_REQUEST, title, if filter == PullFilter::All { "The work below still needs one." } else { "Change the filter to see other pull requests." });
    empty.when(filter != PullFilter::All, |d| d.child(kit::button("pulls-all", "Show all").probe("pullsShowAll").on_click(act(store, PullAction::SetFilter(PullFilter::All)))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn what_waits_for_somebody_stands_first_and_is_what_the_sidebar_counts() {
        let s = crate::shots::shot("S42").0.workbench.pulls;
        let rows = in_order(s.shown());
        assert_eq!(rows.iter().map(|row| row.pull.number).collect::<Vec<_>>(), [211, 58, 214, 206, 341]);
        assert_eq!(rows.iter().take_while(|row| waits(row)).count(), super::super::waiting(&s));
        assert!(!rows.iter().skip(super::super::waiting(&s)).any(|row| waits(row)));
        // The newest first, also where the time is not known.
        let mut two = [rows[1].clone(), rows[1].clone()];
        (two[0].opened_at, two[1].pull.number) = (None, 1);
        assert_eq!(in_order(two.iter().collect()).iter().map(|row| row.pull.number).collect::<Vec<_>>(), [1, 58]);
    }

    #[test]
    fn work_without_a_pull_request_names_its_repositories_once() {
        let mut w = crate::shots::shot("S42").0.workbench;
        let found = ahead(&w);
        assert_eq!(found.iter().map(|a| (a.ticket.number, a.repositories.clone())).collect::<Vec<_>>(), [(5, vec!["checkout-api".to_string()])]);
        // Twice the same name, as the workbench numbers it; and one that needs no change.
        let mut sessions = w.code.sessions.to_vec();
        let session = sessions.iter_mut().find(|s| s.ticket_number == 5).unwrap();
        let mut again = session.worktrees[0].clone();
        session.worktrees.push(again.clone());
        again.no_change = true;
        session.worktrees.push(again);
        w.code.sessions = std::sync::Arc::new(sessions);
        assert_eq!(ahead(&w)[0].repositories, ["checkout-api", "checkout-api 2"]);
    }
}
