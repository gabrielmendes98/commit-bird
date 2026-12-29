//! A ticket on the Board: who has it, what it is about, where it belongs, and what can be done
//! with it. The buttons that move it lie over its upper edge while the pointer or the keyboard
//! is on the card.
use commit_bird_core::workbench::{RepoPurpose, Ticket, TicketStatus};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::near::Shape;
use super::ticket::{Need, lead_to, need_of, open_ticket};
use super::{act, column_name, is_draft, on_github};
use crate::controller::Store;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, MenuEntry, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, WorkbenchState, neighbours, one_line};

/// Who has a shared ticket: the picture and the name. `None` for a draft.
pub(super) fn owner_of(ticket: &Ticket, size: f32) -> Option<(kit::Avatar, String)> {
    let remote = ticket.remote.as_ref()?;
    Some(match remote.owner.as_deref() {
        Some(owner) => (kit::avatar(one_line(owner), size).github(), one_line(owner)),
        None => no_owner(size),
    })
}

/// Nobody has it yet.
/// Who took the work in the meeting, until the ticket has an owner.
pub(super) fn suggested_owner(ticket: &Ticket) -> Option<String> {
    ticket.suggested_owner.as_deref().filter(|_| ticket.remote.as_ref().is_none_or(|r| r.owner.is_none())).map(one_line)
}

fn no_owner(size: f32) -> (kit::Avatar, String) {
    (kit::avatar("", size).icon(icons::PERSON), "No owner yet".into())
}

pub(super) fn approval_tag(approved: bool) -> Div {
    if approved { kit::tag("Approved", Tone::Good) } else { kit::tag("To approve", Tone::Warn) }
}

/// What a card says about its ticket, in two or three words. The first one counts; the tooltip has
/// all of them.
fn states_of(ticket: &Ticket) -> Vec<(&'static str, Tone, &'static str)> {
    let remote = ticket.remote.as_ref();
    let mut states = Vec::new();
    if remote.is_some_and(|r| r.gone) {
        states.push(("Not on GitHub", Tone::Warn, "Its issue is no longer visible on GitHub."));
    }
    if remote.is_some_and(|r| r.theirs.is_some()) {
        states.push(("Conflict", Tone::Warn, "It was changed here and on GitHub."));
    } else if ticket.changed_here() {
        states.push(("Not saved", Tone::Warn, "Your changes are not on GitHub yet."));
    }
    match need_of(ticket) {
        _ if ticket.approved() => {}
        Some(Need::Title) => states.push(("Needs a title", Tone::Warn, "Without a title it cannot be approved.")),
        Some(Need::Repository) => states.push(("Needs a repository", Tone::Warn, "Without a repository to change it cannot be approved.")),
        None => states.push(("To approve", Tone::Warn, "The work starts after you approve it.")),
    }
    // Everywhere but in To do it goes without saying.
    if ticket.approved() && ticket.status == TicketStatus::Todo {
        states.push(("Approved", Tone::Good, "The work can start."));
    }
    states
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

/// "checkout-api +1" and the meeting it comes from, with everything in the tooltip.
fn from_line(ticket: &Ticket, w: &WorkbenchState) -> Option<Stateful<Div>> {
    let repositories = repositories_of(ticket, w);
    let meeting = Some(one_line(&ticket.meeting_title)).filter(|title| !title.is_empty());
    let from = meeting.as_ref().map(|title| format!("From {title}."));
    let tip = match (&repositories, from) {
        (Some((.., all)), Some(from)) => kit::Tip::new(all.clone()).line(from),
        (Some((.., all)), None) => kit::Tip::new(all.clone()),
        (None, from) => kit::Tip::new(from?),
    };
    let id = SharedString::from(format!("card-from-{}", ticket.id));
    let named = repositories.is_some();
    let sign = |name: IconName| kit::icon(name, 14.).flex_none();
    let line = div()
        .id(id.clone())
        .h(px(16.))
        .flex()
        .items_center()
        .gap(px(6.))
        .type_small()
        .text_color(t::muted())
        .when_some(repositories, |d, (first, more, _)| {
            let name = div().min_w_0().cut().child(first);
            d.child(sign(icons::PROJECTS)).child(name).when(more > 0, |d| d.child(div().flex_none().child(format!("+{more}"))))
        })
        // Beside a repository there is no room for a whole title, and a piece of it says nothing.
        .map(|d| match meeting {
            Some(_) if named => d.child(div().flex_1()).child(sign(icons::MEETING)),
            Some(title) => d.child(sign(icons::MEETING)).child(div().flex_1().min_w_0().cut().child(title)),
            None => d,
        });
    Some(kit::with_tip(line, id, tip))
}

fn card_id(ticket: &Ticket) -> ElementId {
    SharedString::from(format!("ticket-{}", ticket.id)).into()
}

/// The keyboard is on the card or on one of its buttons.
pub(super) fn has_keyboard(ticket: &Ticket, window: &mut Window, cx: &mut App) -> bool {
    window.last_input_was_keyboard() && kit::focus_of(&card_id(ticket), window, cx).contains_focused(window, cx)
}

/// The keyboard or a menu is on the card, so it has to be there even when it is out of view.
pub(super) fn in_use(ticket: &Ticket, window: &mut Window, cx: &mut App) -> bool {
    kit::focus_of(&card_id(ticket), window, cx).contains_focused(window, cx) || kit::menu_is_open(&menu_id(ticket), cx)
}

/// What makes the card as high as it is.
pub(super) fn shape(ticket: &Ticket, w: &WorkbenchState) -> Shape {
    Shape {
        title: one_line(&ticket.title),
        tags: w.project_of(ticket).is_some() || !states_of(ticket).is_empty(),
        from: repositories_of(ticket, w).is_some() || !one_line(&ticket.meeting_title).is_empty(),
        waits: !ticket.approved(),
    }
}

/// The room of a card that is out of view.
pub(super) fn room(ticket: &Ticket, height: Pixels) -> Div {
    div().flex_none().relative().h(height).child(probe(format!("card{}", ticket.number)))
}

pub(super) fn card(ticket: &Ticket, w: &WorkbenchState, store: &Entity<Store>, entity: &Entity<WorkspaceView>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let (context_id, context_store) = (ticket.id.clone(), store.clone());
    let id = card_id(ticket);
    let group = SharedString::from(format!("card-{}", ticket.id));
    let focus = kit::focus_of(&id, window, cx);
    let ringed = kit::rings(&focus, kit::Look::Rest, window);
    let held = has_keyboard(ticket, window, cx) || kit::menu_is_open(&menu_id(ticket), cx);
    let selected = w.shared.selected.contains(&ticket.id);
    let open = {
        let (e, id) = (entity.clone(), ticket.id.clone());
        move |window: &mut Window, cx: &mut App| e.update(cx, |v, cx| open_ticket(v, &id, window, cx))
    };
    let key = |part: &str| SharedString::from(format!("card-{part}-{}", ticket.id));
    // Only a workspace on GitHub has people who can take a ticket.
    let owner = owner_of(ticket, 20.).or_else(|| on_github(w).then(|| no_owner(20.)));
    let place = match ticket.remote.as_ref() {
        Some(remote) => Some((icons::GITHUB, format!("Shared as #{}", remote.number))),
        None => on_github(w).then(|| (icons::DESKTOP, "Only on this PC".to_string())),
    };
    let states = states_of(ticket);
    let state = states.first().map(|(words, tone, _)| {
        let all: Vec<&str> = states.iter().map(|(.., text)| *text).collect();
        kit::with_tip(kit::tag(*words, *tone).font_weight(t::WEIGHT_TEXT).id(key("state")), key("state"), all.join(" "))
    });
    // Only the title of a card is semibold.
    let project = w.project_of(ticket).map(|p| kit::name_tag(key("project"), one_line(&p.name)).font_weight(t::WEIGHT_TEXT));
    // What the card waits for, always in view. What is missing for the approval comes first.
    let waits = (!ticket.approved()).then(|| {
        let button = match need_of(ticket) {
            None => kit::button(key("approve"), "Approve").probe(format!("approve{}", ticket.number)).on_click(act(store, WorkbenchAction::ApproveTicket(ticket.id.clone()))),
            Some(need) => {
                let (e, id) = (entity.clone(), ticket.id.clone());
                kit::button(key("need"), need.button()).probe(format!("need{}", ticket.number)).on_click(move |_, window, cx| {
                    e.update(cx, |v, cx| {
                        open_ticket(v, &id, window, cx);
                        lead_to(v, need, window, cx)
                    })
                })
            }
        };
        own_press(div()).child(button.raised().full())
    });
    div()
        .id(id)
        .group(group.clone())
        .relative()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(11.))
        .rounded(t::RADIUS_8)
        .bg(t::card())
        .border_1()
        .border_color(if selected { t::brand() } else { t::border_panel() })
        .cursor_pointer()
        .track_focus(&focus)
        .hover(|s| s.bg(t::toast()))
        .on_mouse_down(MouseButton::Right, move |_, window, cx| {
            cx.stop_propagation();
            let w = &context_store.read(cx).state.workbench;
            if let Some(t) = w.tickets.iter().find(|t| t.id == context_id) {
                let entries = menu(t, &context_store, is_draft(t, w));
                kit::open_menu(menu_id(t), Some(230.), entries, window, cx);
            }
        })
        .on_click(move |_, window, cx| open(window, cx))
        .child(probe(format!("card{}", ticket.number)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .h(px(20.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .when_some(owner, |d, (picture, name)| d.child(picture).child(div().cut().type_small().text_color(t::text()).child(name)))
                        .child(kit::small(format!("#{}", ticket.number)).flex_none())
                        .child(div().flex_1())
                        .when(selected, |d| d.child(kit::sign(key("selected"), icons::DONE, "Selected to publish").text_color(t::link_button())))
                        .children(place.map(|(icon, text)| kit::sign(key("place"), icon, text))),
                )
                .child(div().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).line_clamp(3).text_ellipsis().child(one_line(&ticket.title))),
        )
        .when(project.is_some() || state.is_some(), |d| d.child(div().flex().items_center().gap(px(6.)).children(project).children(state)))
        .children(from_line(ticket, w))
        .children(suggested_owner(ticket).map(|name| kit::small(format!("Suggested owner: {name}")).cut()))
        .children(waits)
        .child(
            own_press(div())
                .absolute()
                .top(px(-15.))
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

/// S45 uses the actual card menu and the Refresh button in the board header.
pub fn open_menu_for_still(store: &Entity<Store>, number: u64, window: &mut Window, cx: &mut App) {
    let w = &store.read(cx).state.workbench;
    let ticket = w.tickets.iter().find(|t| t.number == number).expect("sample board ticket");
    let entries = menu(ticket, store, is_draft(ticket, w));
    kit::open_menu(menu_id(ticket), Some(220.), entries, window, cx);
    kit::force_tip("board-refresh", cx);
}

/// The same with words, and what is needed less often.
fn menu(ticket: &Ticket, store: &Entity<Store>, draft: bool) -> Vec<MenuEntry> {
    let send = |action: WorkbenchAction| {
        let store = store.clone();
        move |_: &mut Window, cx: &mut App| super::send(&store, action.clone(), cx)
    };
    let open = |editing: bool| {
        let id = ticket.id.clone();
        move |window: &mut Window, cx: &mut App| {
            if let Some(view) = crate::ui::desktop::current(cx) {
                view.update(cx, |v, cx| {
                    if editing { super::ticket::open_for_edit(v, &id, window, cx); }
                    else { open_ticket(v, &id, window, cx); }
                });
            }
        }
    };
    let mut entries = vec![
        kit::menu_row("Open").icon(icons::FORWARD).probe("cardOpen").on_pick(open(false)).into(),
        kit::menu_row("Edit ticket").icon(icons::EDIT).probe("cardEdit").on_pick(open(true)).into(),
        kit::menu_separator(),
    ];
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
    let delete = super::ticket::delete_ticket(ticket, store);
    entries.push(kit::menu_separator());
    entries.push(kit::menu_row("Delete ticket").icon(icons::DELETE).danger().probe("cardDelete")
        .on_pick(move |window, cx| delete(&ClickEvent::default(), window, cx)).into());
    let (store, ticket) = (store.clone(), ticket.clone());
    kit::guarded_menu(entries, move |cx| super::ticket::current_ticket(&store, &ticket, cx))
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
