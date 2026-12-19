//! Parts of a conversation beside the message itself: more words of the same person, fields
//! without a frame, and the plate under a button that floats over a list.
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::floating;
use crate::theme::{self as t, TypeStyles as _};

/// More of what the same person said: under the words of the message before, without picture and
/// name. The time shows at the left while the pointer is on it.
///
/// `kit::message_more("heard-3", Some(time)).child(words)`
pub fn message_more(id: impl Into<ElementId>, time: Option<SharedString>) -> Stateful<Div> {
    let id = id.into();
    let group: SharedString = format!("more-{id}").into();
    div()
        .id(id)
        .group(group.clone())
        .relative()
        .w_full()
        .pl(px(72.))
        .pr(px(48.))
        .py(px(2.))
        .type_body()
        .text_color(t::text())
        .hover(|s| s.bg(t::message_hover()))
        .when_some(time, |d, time| {
            d.child(div().absolute().left_0().top(px(5.)).w(px(64.)).flex().justify_end().invisible().group_hover(group, |s| s.visible()).child(super::small(time)))
        })
}

/// The picture of a message when it is neither a person nor an icon: a circle of 40 around it.
pub fn picture_of(content: impl IntoElement) -> Div {
    div().size(px(40.)).rounded_full().flex().items_center().justify_center().bg(t::secondary_raised()).child(content)
}

/// A field for a few lines without a frame, for [`super::composer`]. It grows with its words, as
/// far as its state was made to with `auto_grow`.
pub fn bare_area(input: &Entity<TextareaState>) -> Textarea {
    Textarea::new(input).appearance(false).bordered(false).p(px(0.)).text_size(px(16.)).text_color(t::text())
}

/// One line without a frame, in the size of a title: the name of what is open, to change in place.
pub fn bare_title(input: &Entity<InputState>) -> Input {
    Input::new(input).appearance(false).bordered(false).p(px(0.)).text_size(px(24.)).font_weight(t::WEIGHT_NAME).text_color(t::strong())
}

/// What lies under a control that floats over a list, so that the words behind it do not shine
/// through.
pub fn floating_panel() -> Div {
    div().rounded(t::RADIUS_8).bg(t::toast()).shadow(floating())
}
