//! A shared ticket that was changed here and on GitHub: both versions next to each other, and
//! a button under each that keeps it.
use copilot_core::workbench::Ticket;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::act;
use super::card::owner_of;
use crate::controller::Store;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Tone, icons};
use crate::workbench::shared::conflict_diffs;
use crate::workbench::{WorkbenchAction, one_line};

/// A field value, cut: the whole text is on the ticket below and on GitHub.
fn short(text: &str) -> String {
    let one = one_line(text);
    if one.is_empty() {
        return "(empty)".into();
    }
    if one.chars().count() > 160 { format!("{}…", one.chars().take(159).collect::<String>()) } else { one }
}

/// The comparison, or nothing when there is no conflict.
pub(super) fn panel(ticket: &Ticket, store: &Entity<Store>) -> Option<Div> {
    ticket.remote.as_ref()?.theirs.as_ref()?;
    let diffs = conflict_diffs(ticket);
    let side = |picture: kit::Avatar, name: &'static str, line: String, mine: bool, button: kit::Button| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .rounded(t::RADIUS_8)
            .bg(t::card())
            .border_1()
            .border_color(t::border())
            .child(
                div()
                    .h(px(56.))
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .border_b_1()
                    .border_color(t::divider())
                    .child(picture)
                    .child(div().flex_1().min_w_0().child(div().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(name)).child(kit::small(line).cut())),
            )
            .child(div().flex_1().p(px(16.)).flex().flex_col().gap(px(16.)).children(diffs.iter().map(|d| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(kit::small(d.field))
                    .child(div().type_label().text_color(t::text()).child(short(if mine { &d.mine } else { &d.theirs })))
            })))
            .child(div().px(px(16.)).pb(px(16.)).child(button.raised().full()))
    };
    let resolve = |take_theirs: bool| act(store, WorkbenchAction::ResolveConflict { id: ticket.id.clone(), take_theirs });
    let who = owner_of(ticket, 32.).map(|(_, name)| name).filter(|_| ticket.remote.as_ref().is_some_and(|r| r.owner.is_some()));
    let mine = side(kit::avatar("", 32.).icon(icons::DESKTOP), "Your version", "On this PC".into(), true, kit::button("conflict-keep", "Keep mine").probe("conflictKeep").on_click(resolve(false)));
    let theirs = side(
        kit::avatar("", 32.).icon(icons::GITHUB),
        "Their version",
        match who {
            Some(owner) => format!("On GitHub, {owner} has it"),
            None => "On GitHub".into(),
        },
        false,
        kit::button("conflict-theirs", "Take theirs").probe("conflictTheirs").on_click(resolve(true)),
    );
    Some(
        div()
            .mb(px(24.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(kit::banner(Tone::Warn, "Choose which version to keep. The other one is replaced.").title("This ticket was changed here and on GitHub"))
            .child(div().flex().gap(px(8.)).child(mine).child(theirs))
            .when(diffs.is_empty(), |d| d.child(kit::help("Both versions have the same text now. Either choice settles it."))),
    )
}
