//! What only the settings view and its lists need: the round way out, rows with a picture, and a
//! card with a head.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{focus_of, icon, icons, ring, rings};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::probe::probe;

/// The round button that leaves a view over the whole window, with its key under it.
///
/// `kit::way_out("settings-close", "Esc").on_click(close)`
pub fn way_out(id: impl Into<ElementId>, key: &'static str) -> WayOut {
    WayOut { id: id.into(), key, probe: None, click: None }
}

#[derive(IntoElement)]
pub struct WayOut {
    id: ElementId,
    key: &'static str,
    probe: Option<String>,
    click: Option<super::Click>,
}

impl WayOut {
    pub fn probe(mut self, name: impl Into<String>) -> Self {
        self.probe = Some(name.into());
        self
    }
    pub fn on_click(mut self, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Box::new(click));
        self
    }
}

impl RenderOnce for WayOut {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_of(&self.id, window, cx);
        let ringed = rings(&focus, super::Look::Rest, window);
        let group: SharedString = format!("way-out-{}", self.id).into();
        let circle = div()
            .relative()
            .size(px(36.))
            .rounded_full()
            .border_2()
            .border_color(t::help())
            .flex()
            .items_center()
            .justify_center()
            .group_hover(group.clone(), |s| s.bg(t::hover()).border_color(t::strong()).text_color(t::strong()))
            .child(icon(icons::CLOSE, 20.))
            .when(ringed, |d| d.child(ring(px(18.), false)));
        div()
            .id(self.id)
            .group(group)
            .relative()
            .flex_none()
            .w(px(36.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .track_focus(&focus)
            .text_color(t::help())
            .child(circle)
            .child(div().type_small().font_weight(t::WEIGHT_NAME).child(self.key))
            .when_some(self.click, |d, click| d.on_click(click))
            .when_some(self.probe, |d, name| d.child(probe(name)))
    }
}

/// Somebody or something with a picture, its name and one line; what is added goes to the right.
///
/// `kit::person_row(kit::avatar("bob", 32.), "bob", "Member").child(button)`
pub fn person_row(picture: impl IntoElement, name: impl Into<SharedString>, line: impl Into<SharedString>) -> Div {
    let line: SharedString = line.into();
    div()
        .w_full()
        .min_h(t::TABLE_ROW - px(1.))
        .py(px(8.))
        .flex()
        .items_center()
        .gap(px(12.))
        .child(picture)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().cut().type_heading().font_weight(t::WEIGHT_ROW).text_color(t::text()).child(name.into()))
                .when(!line.is_empty(), |d| d.child(super::help(line))),
        )
}

/// The name of a few rows that belong together: 12/16, grey. `kit::group_name("Screenshots")`
pub fn group_name(text: impl Into<SharedString>) -> Div {
    div().type_small().font_weight(t::WEIGHT_NAME).text_color(t::muted()).child(text.into())
}

/// A line under an entry of a list.
pub fn listed(entry: Div) -> Div {
    entry.border_b_1().border_color(t::divider())
}

/// A command to run in a terminal, beside a button of the page that copies it and says so.
pub fn command_line(text: impl Into<SharedString>, copy: impl IntoElement) -> Div {
    let text = div().flex_1().min_w_0().px(px(12.)).py(px(10.)).rounded(t::RADIUS_8).bg(t::code()).border_1().border_color(t::code_border()).type_code().text_color(t::text()).child(text.into());
    div().flex().items_center().gap(px(8.)).child(text).child(copy)
}

/// A card for one thing with a lighter head, like a connected app: `kit::head_card(head, rows)`.
pub fn head_card(head: impl IntoElement, body: impl IntoElement) -> Div {
    div()
        .w_full()
        .rounded(t::RADIUS_8)
        .bg(t::card())
        .border_1()
        .border_color(t::border_panel())
        .child(div().w_full().px(px(16.)).rounded_t(t::RADIUS_8).bg(t::secondary_raised()).child(head))
        .child(div().w_full().px(px(16.)).child(body))
}
