//! Small things that keep a card short: a sign instead of a line, and a name that ends in dots
//! where it has no room. Both say the rest in their tooltip.
use gpui_kit::assets::IconName;
use gpui_kit::*;

use super::display::tag_box;
use super::{Tip, Tone, icon, with_tip};
use crate::theme::{self as t, TypeStyles as _};

/// An icon that stands for a few words: `kit::sign("place", icons::GITHUB, "Shared as #14")`
pub fn sign(id: impl Into<ElementId>, name: IconName, tip: impl Into<Tip>) -> Stateful<Div> {
    let id = id.into();
    with_tip(div().id(id.clone()).flex_none().size(px(16.)).flex().items_center().justify_center().text_color(t::muted()).child(icon(name, 14.)), id, tip)
}

/// A tag with a name that somebody gave. It gives way to the tags beside it.
pub fn name_tag(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Stateful<Div> {
    let (id, name) = (id.into(), name.into());
    with_tip(tag_box(Tone::Plain).flex_shrink(1.).min_w_0().child(div().min_w_0().cut().child(name.clone())).id(id.clone()), id, name)
}

/// The dot before one of several sentences, in line with 16 px text.
pub fn bullet() -> Div {
    div().flex_none().size(px(16.)).flex().items_center().justify_center().child(div().mt(px(3.)).size(px(5.)).rounded_full().bg(t::help()))
}

/// Words with some of them marked, by their places in the text. The mark is the one of a warning.
///
/// `kit::marked("Alert on duplicate charges", vec![0..8])`
pub fn marked(text: impl Into<SharedString>, marks: Vec<std::ops::Range<usize>>) -> StyledText {
    let style = HighlightStyle { background_color: Some(t::tag(t::yellow()).into()), color: Some(t::strong().into()), ..Default::default() };
    StyledText::new(text).with_highlights(marks.into_iter().map(move |place| (place, style)))
}

/// A tag that only informs, beside words that matter more: `kit::quiet_tag("Private")`
pub fn quiet_tag(text: impl Into<SharedString>) -> Div {
    tag_box(Tone::Plain).bg(t::hover()).text_color(t::help()).child(text.into())
}
