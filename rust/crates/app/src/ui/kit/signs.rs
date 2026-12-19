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
