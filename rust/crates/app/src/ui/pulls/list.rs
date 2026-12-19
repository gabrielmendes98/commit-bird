//! The list: one post for each pull request of the tickets of this workspace, then the work that
//! has none yet.
use std::collections::BTreeSet;

use copilot_core::workbench::{RepoPurpose, Ticket};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{PullsView, act, age, checks_tag, people_tag, send, state_tag, step_banner};
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, MenuEntry, Tone, icons, menu_row};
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

pub(super) fn page(view: &Entity<PullsView>, state: &AppState, cx: &App) -> Frame {
    let store = view.read(cx).store.clone();
    let w = &state.workbench;
    let s = &w.pulls;
    let reading = s.work.contains(&PullWork::List);
    let ahead = ahead(w);
    let header = page_header(Page::Pulls)
        .tool(kit::icon_button("pulls-refresh", icons::REFRESH, "Refresh").working(reading).probe("pullsRefresh").on_click(act(&store, PullAction::Refresh)))
        .tool(create_button(&store, &ahead));
    let error = s.errors.get(&PullSpot::List).map(|text| {
        let again = kit::button("pulls-again", "Try again").raised().working(reading).probe("pullsAgain").on_click(act(&store, PullAction::Refresh));
        kit::banner(Tone::Bad, text.clone()).title("The pull requests could not be read").action(again)
    });
    // A failed "Create pull request" without a dialog: the reason stays here.
    let create = s.errors.get(&PullSpot::Create).filter(|_| s.create.is_none()).map(|text| kit::banner(Tone::Bad, text.clone()));
    let steps = w.tickets.iter().filter_map(|ticket| step_banner(&store, w, &ticket.id));
    let body = div().flex().flex_col().gap(px(16.)).children(error).children(create).children(steps);
    let shown = s.shown();
    if s.list.is_empty() && ahead.is_empty() {
        return Frame::new(header, body.child(nothing(&store, reading && s.read_at.is_none(), state)));
    }
    let read = match s.read_at {
        _ if reading => Some("Reading".to_string()),
        Some(at) => Some(format!("Last read {}", age(at as i64))),
        None => None,
    };
    let chips = div().flex().flex_wrap().items_center().gap(px(8.)).children(PullFilter::ALL.map(|filter| {
        let id = filter.label().to_lowercase();
        kit::filter_chip(SharedString::from(format!("filter-{id}")), filter.label())
            .count(s.count(filter))
            .on(s.filter == filter)
            .probe(format!("pullsFilter{}", filter.label()))
            .on_click(act(&store, PullAction::SetFilter(filter)))
    }));
    let body = body
        .child(div().flex().items_center().gap(px(16.)).child(chips.flex_1()).children(read.map(|text| kit::small(text).flex_none())))
        .child(match shown.is_empty() {
            true => none_of(&store, s.filter).into_any_element(),
            false => div().flex().flex_col().gap(px(8.)).children(shown.into_iter().map(|row| post(&store, row))).into_any_element(),
        })
        .when(s.more, |d| d.child(kit::help("Only the newest repositories were read. Close sessions you do not need any more to see the older ones.")))
        .when(s.filter == PullFilter::All && !ahead.is_empty(), |d| d.child(work_ahead(&store, w, ahead)));
    Frame::new(header, body)
}

/// Which ticket: directly when there is one, from a menu when there are more.
fn create_button(store: &Entity<Store>, ahead: &[Ahead]) -> kit::Button {
    let button = kit::button("pulls-create", "Create pull request").primary().probe("pullsCreate");
    match ahead {
        [] => button.blocked(Some("No ticket has work that waits for a pull request. Start the work in Code first.")),
        [one] => button.on_click(act(store, PullAction::OpenCreate(one.ticket.id.clone()))),
        more => {
            let tickets: Vec<(String, u64, String)> = more.iter().map(|a| (a.ticket.id.clone(), a.ticket.number, one_line(&a.ticket.title))).collect();
            let store = store.clone();
            button.menu(move |_, _| {
                let row = |(id, number, title): &(String, u64, String)| {
                    let (store, id) = (store.clone(), id.clone());
                    menu_row(format!("#{number} {title}")).probe(format!("pullsCreate{number}")).on_pick(move |_, cx| send(&store, PullAction::OpenCreate(id.clone()), cx)).into()
                };
                std::iter::once(MenuEntry::Heading("For which ticket?".into())).chain(tickets.iter().map(row)).collect()
            })
        }
    }
}

/// One pull request, as a post of a forum.
fn post(store: &Entity<Store>, row: &PullRow) -> impl IntoElement + use<> {
    let words = [Some(format!("#{}", row.pull.number)), Some(format!("Ticket #{}", row.ticket_number)), row.opened_at.map(age)];
    let open = PullAction::Open { repository: row.pull.repository.clone(), number: row.pull.number };
    kit::post(SharedString::from(format!("pull-{}-{}", row.pull.repository, row.pull.number)))
        .probe(format!("pull-{}-{}", row.name, row.pull.number))
        .on_click(act(store, open))
        .child(kit::avatar(row.name.clone(), 40.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().cut().type_heading().text_color(t::strong()).child(one_line(&row.title)))
                .child(
                    div()
                        .mt(px(2.))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .type_label()
                        .text_color(t::help())
                        // A long name gives way: the numbers and the age are always there.
                        .child(div().flex_none().max_w(px(260.)).cut().child(row.name.clone()))
                        .child(div().flex_none().child(words.into_iter().flatten().collect::<Vec<_>>().join("  ·  ")))
                        .child(div().flex_none().mx(px(4.)).text_color(t::muted()).child("·"))
                        .child(div().flex_1().cut().text_color(t::muted()).child(row.branch.clone())),
                )
                .child(div().mt(px(10.)).flex().flex_wrap().gap(px(6.)).child(state_tag(&row.pull)).children(row.checks.as_ref().map(checks_tag)).children(row.review.map(people_tag)))
                .children(row.problem.clone().map(|text| {
                    div().mt(px(8.)).flex().gap(px(6.)).type_label().text_color(t::red_text()).child(kit::icon(icons::ERROR, 16.).flex_none().mt(px(1.))).child(div().min_w_0().child(text))
                })),
        )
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
        let create = kit::button(SharedString::from(format!("create-{}", ticket.id)), "Create pull request").raised().probe(format!("pullsCreateFor{number}")).on_click(act(store, PullAction::OpenCreate(ticket.id.clone())));
        kit::card().flex().items_center().gap(px(16.)).bg(t::panel()).child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().cut().type_heading().text_color(t::strong()).child(format!("#{number}  {}", one_line(&ticket.title))))
                .child(kit::help(notes)),
        )
        .child(div().flex_none().flex().gap(px(8.)).child(changes).child(create))
    });
    div().mt(px(8.)).flex().flex_col().gap(px(8.)).child(kit::section_title("Work without a pull request")).children(rows)
}

/// What the page is for while there is nothing to list.
fn nothing(store: &Entity<Store>, first_read: bool, state: &AppState) -> Div {
    if first_read {
        return kit::empty_state(icons::PULL_REQUEST, "Reading the pull requests", "They come from GitHub, with their checks and reviews.").child(kit::spinner(20.));
    }
    let started = state.workbench.code.sessions.iter().any(|s| s.workspace == state.workbench.active().id);
    let (page, label) = if started { (Page::Code, "Open Code") } else { (Page::Board, "Open Board") };
    let store = store.clone();
    kit::empty_state(icons::PULL_REQUEST, "No pull requests yet", "Start the work on an approved ticket and commit it. Its pull requests are created and followed here.")
        .child(kit::button("pulls-first", label).primary().probe("pullsFirst").on_click(move |_, _, cx| Store::dispatch(&store, Action::OpenPage(page), cx)))
}

/// The chosen chip leaves nothing.
fn none_of(store: &Entity<Store>, filter: PullFilter) -> Div {
    let title = if filter == PullFilter::All { "No pull requests yet".to_string() } else { format!("No {} pull requests", filter.label().to_lowercase()) };
    let empty = kit::empty_state(icons::PULL_REQUEST, title, if filter == PullFilter::All { "The work below still needs one." } else { "Choose another chip to see the rest." });
    empty.when(filter != PullFilter::All, |d| d.child(kit::button("pulls-all", "Show all").probe("pullsShowAll").on_click(act(store, PullAction::SetFilter(PullFilter::All)))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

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
