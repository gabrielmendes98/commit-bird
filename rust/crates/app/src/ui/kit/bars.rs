//! Bars that lie over a page: unsaved changes, a message of the app, the composer's frame.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Tone, icon};
use crate::theme::{self as t, TypeStyles as _};

/// Under what floats (menus, dialogs, messages): 0 12 24 black 24%.
pub(crate) fn floating() -> Vec<BoxShadow> {
    vec![BoxShadow { color: t::shadow().into(), offset: point(px(0.), px(12.)), blur_radius: px(24.), spread_radius: px(0.), inset: false }]
}

/// Says that something is not saved yet, 54 high, with the buttons at the right.
///
/// `kit::unsaved_bar("You have unsaved changes.").child(reset).child(save)`
pub fn unsaved_bar(text: impl Into<SharedString>) -> Div {
    div()
        .w_full()
        .h(t::UNSAVED)
        .pl(px(16.))
        .pr(px(10.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(t::RADIUS_8)
        .bg(t::toast())
        .border_1()
        .border_color(t::border_panel())
        .shadow(floating())
        .child(div().flex_1().min_w_0().cut().text_size(px(16.)).line_height(px(20.)).font_weight(t::WEIGHT_TEXT).text_color(t::text()).child(text.into()))
}

/// A message of the app: one at a time, at the toast place of the shell. An icon for news and
/// errors, a link if there is somewhere to go.
///
/// `kit::toast("Saved.", Tone::Good).child(kit::button("open", "Open Board").link())`
pub fn toast(text: impl Into<SharedString>, tone: Tone) -> Div {
    div()
        .max_w(px(600.))
        .min_h(px(44.))
        .px(px(16.))
        .py(px(8.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(t::RADIUS_12)
        .bg(t::toast())
        .border_1()
        .border_color(t::border())
        .shadow(floating())
        .type_label()
        .text_color(t::text())
        .when(tone != Tone::Plain, |d| d.child(icon(tone.icon(), 20.).flex_none().text_color(tone.ink())))
        .child(div().min_w_0().child(text.into()))
}

/// The frame of the composer and of an action bar: #202024, an edge, radius 8, at least 56 high.
/// The shell puts it 8 from the sides and the bottom.
///
/// `kit::composer().child(buttons).child(field).child(send)`
pub fn composer() -> Div {
    div().w_full().min_h(t::COMPOSER).px(px(12.)).py(px(7.)).flex().items_center().gap(px(12.)).rounded(t::RADIUS_8).bg(t::panel()).border_1().border_color(t::border_panel())
}
