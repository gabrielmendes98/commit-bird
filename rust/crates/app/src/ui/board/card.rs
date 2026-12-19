//! A ticket on the Board: who has it, what it is about, where it belongs, and what can be done
//! with it. The buttons that move it lie over its upper edge while the pointer or the keyboard
//! is on the card.
use copilot_core::workbench::{RepoPurpose, Ticket, TicketStatus};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::ticket::open_ticket;
use super::{act, column_name, is_draft, on_github};
use crate::controller::Store;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, MenuEntry, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::shared;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, WorkbenchState, neighbours, one_line};

/// Who has a shared ticket: the picture and the name. `None` for a draft.
pub(super) fn owner_of(ticket: &Ticket, size: f32) -> Option<(kit::Avatar, String)> {
    let remote = ticket.remote.as_ref()?;
    Some(match remote.owner.as_deref() {
        Some(owner) => (kit::avatar(one_line(owner), size), one_line(owner)),
        None => (kit::avatar("", size).icon(icons::PERSON), "No owner yet".into()),
    })
}

pub(super) fn approval_tag(approved: bool) -> Div {
    if approved { kit::icon_tag(icons::CHECK, "Approved", Tone::Good) } else { kit::icon_tag(icons::WARNING, "Needs approval", Tone::Warn) }
}

/// The project as a chip; a long name ends in dots.
pub(super) fn project_chip(name: &str) -> Div {
    let name = one_line(name);
    kit::chip(if name.chars().count() > 24 { format!("{}…", name.chars().take(23).collect::<String>()) } else { name })
}

/// The repositories of a card: the first one, how many more there are, and all of them in words:
/// "Changes checkout-api. Reads payments-sdk."
fn repositories_of(ticket: &Ticket, w: &WorkbenchState) -> Option<(String, usize, String)> {
    let names = |purpose: RepoPurpose| {
        let names: Vec<String> =
            ticket.repositories.iter().filter(|r| r.purpose == purpose).map(|r| w.repository_name(&r.repository_id).map(one_line).unwrap_or_else(|| "removed repository".into())).collect();
        names
    };
    let (change, reference) = (names(RepoPurpose::Change), names(RepoPurpose::Reference));
    let first = change.first().or(reference.first())?.clone();
    let words = [("Changes", &change), ("Reads", &reference)].into_iter().filter(|(_, names)| !names.is_empty()).map(|(verb, names)| format!("{verb} {}.", names.join(", ")));
    Some((first, change.len() + reference.len() - 1, words.collect::<Vec<_>>().join(" ")))
}

/// A small icon and a line beside it.
fn line(name: IconName, text: String) -> Div {
    div().flex().items_center().gap(px(6.)).type_small().text_color(t::muted()).child(kit::icon(name, 14.).flex_none()).child(div().flex_1().cut().child(text))
}

/// "checkout-api +1", with all of them in the tooltip.
fn repositories_line(ticket: &Ticket, w: &WorkbenchState) -> AnyElement {
    let Some((first, more, all)) = repositories_of(ticket, w) else { return line(icons::PROJECTS, "No repositories".into()).into_any_element() };
    let id = SharedString::from(format!("card-repositories-{}", ticket.id));
    let name = div().min_w_0().cut().child(first);
    let words = div().id(id.clone()).flex().items_center().gap(px(6.)).type_small().text_color(t::muted()).child(kit::icon(icons::PROJECTS, 14.).flex_none()).child(name);
    kit::with_tip(words.when(more > 0, |d| d.child(div().flex_none().child(format!("+{more}")))), id, all).into_any_element()
}

fn card_id(ticket: &Ticket) -> ElementId {
    SharedString::from(format!("ticket-{}", ticket.id)).into()
}

/// The keyboard is on the card or on one of its buttons.
pub(super) fn has_keyboard(ticket: &Ticket, window: &mut Window, cx: &mut App) -> bool {
    window.last_input_was_keyboard() && kit::focus_of(&card_id(ticket), window, cx).contains_focused(window, cx)
}

/// `first` is the card at the top of a column: nothing shows above it.
pub(super) fn card(ticket: &Ticket, first: bool, w: &WorkbenchState, store: &Entity<Store>, entity: &Entity<WorkspaceView>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let id = card_id(ticket);
    let group = SharedString::from(format!("card-{}", ticket.id));
    let focus = kit::focus_of(&id, window, cx);
    let ringed = kit::rings(&focus, kit::Look::Rest, window);
    let held = has_keyboard(ticket, window, cx) || kit::menu_is_open(&menu_id(ticket), cx);
    let approved = ticket.approved();
    let selected = w.shared.selected.contains(&ticket.id);
    let open = {
        let (e, id) = (entity.clone(), ticket.id.clone());
        move |window: &mut Window, cx: &mut App| e.update(cx, |v, cx| open_ticket(v, &id, window, cx))
    };
    let owner = owner_of(ticket, 20.);
    // Beside the number when no name is there, so that it takes no row of its own.
    let asks_above = !approved && owner.is_none();
    let mut tags: Vec<Div> = w.project_of(ticket).into_iter().map(|p| project_chip(&p.name)).collect();
    tags.extend((!approved && !asks_above).then(|| approval_tag(false)));
    // Everywhere but in To do it goes without saying.
    tags.extend((approved && ticket.status == TicketStatus::Todo).then(|| approval_tag(true)));
    tags.extend(shared::state_marks(ticket).into_iter().map(|mark| kit::icon_tag(icons::WARNING, mark, Tone::Warn)));
    tags.extend(selected.then(|| kit::icon_tag(icons::CHECK, "Selected", Tone::Info)));
    let place = match ticket.remote.as_ref() {
        Some(remote) => Some((icons::GITHUB, format!("Shared as #{}", remote.number))),
        None => on_github(w).then(|| (icons::DESKTOP, "Only on this PC".to_string())),
    };
    // What the card waits for, always in view. A ticket without a repository to change cannot be
    // approved yet: it opens, to name one.
    let waits = (!approved).then(|| {
        let button = if ticket.can_approve() {
            kit::button(SharedString::from(format!("approve-{}", ticket.id)), "Approve").probe(format!("approve{}", ticket.number)).on_click(act(store, WorkbenchAction::ApproveTicket(ticket.id.clone())))
        } else {
            let open = open.clone();
            kit::button(SharedString::from(format!("review-{}", ticket.id)), "Open").on_click(move |_, window, cx| open(window, cx))
        };
        own_press(div().mt_auto()).child(button.raised().full())
    });
    div()
        .id(id)
        .group(group.clone())
        .relative()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(11.))
        .rounded(t::RADIUS_8)
        .bg(t::card())
        .border_1()
        .border_color(if selected { t::brand() } else { t::border_panel() })
        .cursor_pointer()
        .track_focus(&focus)
        .hover(|s| s.bg(t::toast()))
        .on_click(move |_, window, cx| open(window, cx))
        .child(probe(format!("card{}", ticket.number)))
        .child(
            div()
                .h(px(20.))
                .flex()
                .items_center()
                .gap(px(6.))
                .when_some(owner, |d, (picture, name)| d.child(picture).child(div().cut().type_small().text_color(t::text()).child(name)))
                .child(kit::small(format!("#{}", ticket.number)).flex_none())
                .when(asks_above, |d| d.child(div().flex_1()).child(approval_tag(false))),
        )
        .child(div().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).line_clamp(3).text_ellipsis().child(one_line(&ticket.title)))
        .when(!tags.is_empty(), |d| d.child(div().flex().flex_wrap().items_center().gap(px(6.)).children(tags)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(repositories_line(ticket, w))
                .when(!ticket.meeting_title.is_empty(), |d| d.child(line(icons::MEETING, one_line(&ticket.meeting_title))))
                .children(place.map(|(icon, text)| line(icon, text))),
        )
        .children(waits)
        .child(
            own_press(div())
                .absolute()
                .top(px(if first { -7. } else { -15. }))
                .right(px(7.))
                .when(!held, |d| d.invisible().group_hover(group, |s| s.visible()))
                .child(tools(ticket, w, store)),
        )
        .when(ringed, |d| d.child(kit::ring(t::RADIUS_8, false)))
}

/// A press on what lies in it is not a press on the card.
fn own_press(el: Div) -> Div {
    el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

fn menu_id(ticket: &Ticket) -> ElementId {
    SharedString::from(format!("card-more-{}", ticket.id)).into()
}

/// Back, on, select and everything else: a small bar like the one over a message.
fn tools(ticket: &Ticket, w: &WorkbenchState, store: &Entity<Store>) -> Div {
    let (back, on) = neighbours(ticket.status);
    // A ticket that still needs approval does not leave To do.
    let on = on.filter(|_| ticket.approved() || ticket.status != TicketStatus::Todo);
    let step = |key: &str, icon: IconName, status: TicketStatus| {
        kit::icon_button(SharedString::from(format!("move-{key}-{}", ticket.id)), icon, format!("Move to {}", column_name(status)))
            .size(28., 16.)
            .on_click(act(store, WorkbenchAction::MoveTicket { id: ticket.id.clone(), status }))
    };
    let draft = is_draft(ticket, w);
    let selected = w.shared.selected.contains(&ticket.id);
    let select = draft.then(|| {
        let (icon, name) = if selected { (icons::DONE, "Take out of the selection") } else { (icons::NOT_CHOSEN, "Select to publish") };
        kit::icon_button(SharedString::from(format!("select-{}", ticket.id)), icon, name).size(28., 16.).on(selected).on_click(act(store, WorkbenchAction::ToggleSelect(ticket.id.clone())))
    });
    let (of_menu, menu_store) = (ticket.clone(), store.clone());
    div()
        .p(px(1.))
        .flex()
        .gap(px(2.))
        .rounded(t::RADIUS_8)
        .bg(t::card())
        .border_1()
        .border_color(t::border())
        .children(back.map(|status| step("left", icons::BACK, status)))
        .children(on.map(|status| step("right", icons::FORWARD, status)))
        .children(select)
        .child(kit::icon_button(menu_id(ticket), icons::MORE, "More").size(28., 16.).probe(format!("cardMore{}", ticket.number)).menu(move |_, _| menu(&of_menu, &menu_store, draft)))
}

/// The same with words, and what is needed less often.
fn menu(ticket: &Ticket, store: &Entity<Store>, draft: bool) -> Vec<MenuEntry> {
    let send = |action: WorkbenchAction| {
        let store = store.clone();
        move |_: &mut Window, cx: &mut App| super::send(&store, action.clone(), cx)
    };
    let mut entries = Vec::new();
    if !ticket.approved() {
        let reason = (!ticket.can_approve()).then_some("It needs a title and a repository to change.");
        entries.push(kit::menu_row("Approve").icon(icons::CHECK).blocked(reason).on_pick(send(WorkbenchAction::ApproveTicket(ticket.id.clone()))).into());
        entries.push(kit::menu_separator());
    }
    entries.push(MenuEntry::Heading("Move to".into()));
    entries.extend(move_rows(ticket, store));
    if draft {
        entries.push(kit::menu_separator());
        entries.push(kit::menu_row("Publish to GitHub").icon(icons::PUBLISH).on_pick(send(WorkbenchAction::OpenPublish { ids: vec![ticket.id.clone()] })).into());
    }
    if ticket.is_shared() {
        entries.push(kit::menu_separator());
        entries.push(kit::menu_row("Copy the link").icon(icons::COPY).on_pick(send(WorkbenchAction::CopyIssueLink(ticket.id.clone()))).into());
    }
    entries
}

/// The four columns, with the one the ticket is in.
pub(super) fn move_rows(ticket: &Ticket, store: &Entity<Store>) -> Vec<MenuEntry> {
    TicketStatus::ALL
        .into_iter()
        .map(|status| {
            let here = status == ticket.status;
            let reason = (!here && status != TicketStatus::Todo && !ticket.approved()).then_some("Approve the ticket first.");
            let (store, id) = (store.clone(), ticket.id.clone());
            kit::menu_row(column_name(status))
                .probe(format!("moveTo{status:?}"))
                .checked(here)
                .blocked(reason)
                .on_pick(move |_, cx| {
                    if !here {
                        super::send(&store, WorkbenchAction::MoveTicket { id: id.clone(), status }, cx)
                    }
                })
                .into()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_card_names_one_repository_and_counts_the_others() {
        let w = crate::shots::shot("S20").0.workbench;
        let of = |n: u64| repositories_of(w.tickets.iter().find(|t| t.number == n).unwrap(), &w);
        assert_eq!(of(4), Some(("checkout-api".into(), 1, "Changes checkout-api. Reads payments-sdk.".into())));
        assert_eq!(of(5), Some(("checkout-api".into(), 0, "Changes checkout-api.".into())));
        assert_eq!(of(8), None);
    }
}
