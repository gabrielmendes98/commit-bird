//! A page with nothing in it yet, and the end of one that scrolls above a bar.
use gpui_kit::assets::IconName;
use gpui_kit::*;

use super::{Button, icon};
use crate::theme::{self as t, TypeStyles as _};

/// What a whole page is for while it is empty, in the middle of it, with what to do next: at most
/// two buttons, the main one first. Give it the height of the page with `min_h`.
///
/// `kit::empty_page(icons::BOARD, "No tickets yet", "They come from your meetings.", vec![button])`
pub fn empty_page(name: IconName, title: impl Into<SharedString>, sentence: impl Into<SharedString>, buttons: Vec<Button>) -> Div {
    div()
        .flex_1()
        .pb(px(40.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(div().mb(px(16.)).size(px(64.)).rounded_full().bg(t::hover()).flex().items_center().justify_center().child(icon(name, 32.).text_color(t::help())))
        .child(div().type_display().text_color(t::strong()).text_center().child(title.into()))
        .child(div().mt(px(8.)).max_w(px(440.)).type_body().text_color(t::help()).text_center().child(sentence.into()))
        .child(div().mt(px(20.)).flex().gap(px(16.)).children(buttons.into_iter().map(|button| button.large())))
}

/// What scrolls above the bar at the foot of a page fades out before it gets there, so that the
/// bar cuts no line in half. The first child of the foot, which must be `relative()`.
///
/// `div().relative().child(kit::fade_above()).child(kit::composer())`
pub fn fade_above() -> Div {
    fade_of(px(40.))
}

/// The same with another height: what ends right above the bar must not lie in it at rest.
pub fn fade_of(height: Pixels) -> Div {
    let page = t::page();
    // As wide as the page but for its scrollbar.
    div().absolute().top(-height).h(height).left(-t::FLOAT).right(px(12.) - t::FLOAT).bg(linear_gradient(180., linear_color_stop(Rgba { a: 0., ..page }, 0.), linear_color_stop(page, 0.5)))
}
