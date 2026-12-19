//! A page with nothing in it yet.
use gpui_kit::assets::IconName;
use gpui_kit::*;

use super::{Button, icon};
use crate::theme::{self as t, TypeStyles as _};

/// What a whole page is for while it is empty, in the middle of it, with what to do next: at most
/// two buttons, the main one last. Give it the height of the page with `min_h`.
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
