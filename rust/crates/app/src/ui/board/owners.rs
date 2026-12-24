//! The column at the right of the Board: who has which shared ticket, by how far the work is,
//! and the people of the workspace who have none.
use commit_bird_core::workbench::{Ticket, TicketStatus};
use gpui_kit::*;

use super::card::owner_of;
use super::column_name;
use super::ticket::open_ticket;
use crate::ui::kit;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchState, one_line};

/// What is being worked on comes first, what is finished last.
const ORDER: [TicketStatus; 4] = [TicketStatus::InProgress, TicketStatus::Review, TicketStatus::Todo, TicketStatus::Done];

fn group(name: &str, rows: Vec<kit::Row>) -> Div {
    div().flex().flex_col().gap(px(1.)).child(kit::category(format!("{name} · {}", rows.len()))).children(rows)
}

/// The newest shared ticket of everybody in a column, with how many they have there. The ones
/// without an owner are together, like those of one person.
fn by_owner(w: &WorkbenchState, status: TicketStatus) -> Vec<(&Ticket, usize)> {
    let owner = |t: &Ticket| t.remote.as_ref().and_then(|r| r.owner.as_deref()).map(str::to_lowercase);
    let mut tickets: Vec<&Ticket> = w.tickets.iter().filter(|t| t.status == status && t.is_shared()).collect();
    tickets.sort_by_key(|t| std::cmp::Reverse(t.number));
    let mut people: Vec<(&Ticket, usize)> = Vec::new();
    for ticket in tickets {
        match people.iter_mut().find(|(first, _)| owner(first) == owner(ticket)) {
            Some((_, count)) => *count += 1,
            None => people.push((ticket, 1)),
        }
    }
    people
}

/// The people who were read in Settings and have no ticket that is open.
fn without_a_ticket(w: &WorkbenchState) -> Vec<String> {
    let has = |login: &str| w.tickets.iter().any(|t| t.status != TicketStatus::Done && t.remote.as_ref().and_then(|r| r.owner.as_deref()).is_some_and(|o| o.eq_ignore_ascii_case(login)));
    let people = w.people.people.as_ref().and_then(|p| p.people.as_ref().ok());
    people.into_iter().flat_map(|rows| rows.rows.iter()).map(|p| one_line(&p.login)).filter(|login| !has(login)).collect()
}

pub(super) fn column(view: &WorkspaceView, w: &WorkbenchState, entity: &Entity<WorkspaceView>) -> Div {
    let account = w.active().account.unwrap_or_default();
    let named = |login: String| if login.eq_ignore_ascii_case(&account) { format!("{login} (you)") } else { login };
    // A press opens the ticket, or the newest of several.
    let row = |(newest, count): (&Ticket, usize)| {
        let (picture, name) = owner_of(newest, 32.)?;
        let (entity, id) = (entity.clone(), newest.id.clone());
        Some(
            kit::row(SharedString::from(format!("owner-{}", newest.id)), named(name))
                .leading(picture)
                .line(if count == 1 { format!("#{}  {}", newest.number, one_line(&newest.title)) } else { format!("{count} tickets, the newest is #{}", newest.number) })
                .on_click(move |_, window, cx| entity.update(cx, |v, cx| open_ticket(v, &id, window, cx))),
        )
    };
    let mut groups = Vec::new();
    for status in ORDER {
        let rows: Vec<kit::Row> = by_owner(w, status).into_iter().filter_map(row).collect();
        if !rows.is_empty() {
            groups.push(group(column_name(status), rows));
        }
    }
    let nothing_shared = groups.is_empty();
    let free: Vec<kit::Row> = without_a_ticket(w)
        .into_iter()
        .map(|login| kit::row(SharedString::from(format!("free-{login}")), named(login.clone())).leading(kit::avatar(login, 32.).github()).line("No open ticket"))
        .collect();
    if !free.is_empty() {
        groups.push(group("Without a ticket", free));
    }
    let list = div().px(px(8.)).py(px(16.)).flex().flex_col().gap(px(16.)).children(nothing_shared.then(empty)).children(groups);
    kit::scroll_area("board-people-list", &view.board.people_scroll, list)
}

/// Why there are no names yet.
fn empty() -> Div {
    div()
        .px(px(8.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(kit::section_title("Who has what"))
        .child(kit::help("Nobody has a ticket yet. A shared ticket gets its owner when the work on it starts."))
        .child(kit::small("Select drafts on the Board and publish them to share them."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_person_is_there_once_in_each_column() {
        let mut w = crate::shots::shot("S20").0.workbench;
        let mut tickets = w.tickets.to_vec();
        let mut second = tickets.iter().find(|t| t.number == 4).unwrap().clone();
        (second.id, second.number) = ("t40".into(), 40);
        second.remote.as_mut().unwrap().owner = Some("Bob".into());
        tickets.push(second);
        w.tickets = std::sync::Arc::new(tickets);
        let rows = |status| by_owner(&w, status).iter().map(|(t, n)| (t.number, *n)).collect::<Vec<_>>();
        assert_eq!(rows(TicketStatus::InProgress), [(40, 2)]);
        assert_eq!(rows(TicketStatus::Review), [(7, 1)]);
    }

    #[test]
    fn people_with_an_open_ticket_are_not_free() {
        let w = crate::shots::shot("S20").0.workbench;
        let free = without_a_ticket(&w);
        // alice has one in Review; marco-dias has none.
        assert!(!free.iter().any(|l| l == "alice") && free.iter().any(|l| l == "marco-dias"), "{free:?}");
    }
}
