//! Parts of a conversation beside the message itself: more words of the same person, fields
//! without a frame, and the plate under a button that floats over a list.
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Click, Look, floating, focus_of, probed, ring, rings, states};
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

/// The icon of a card, on a square of 40: what kind of thing it is. `kit::icon_tile(icons::FILE)`
pub fn icon_tile(name: IconName) -> Div {
    div().flex_none().size(px(40.)).flex().items_center().justify_center().rounded(t::RADIUS_8).bg(t::hover()).child(super::icon(name, 20.).text_color(t::help()))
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

/// One line without a frame, for [`super::composer`].
pub fn bare_field(input: &Entity<InputState>) -> Input {
    Input::new(input).appearance(false).bordered(false).p(px(0.)).text_size(px(16.)).text_color(t::text())
}

/// A line across the page with a word in its middle, where a new part begins.
///
/// `kit::divider_with("Transcript")`
pub fn divider_with(text: impl Into<SharedString>) -> Div {
    let line = || div().flex_1().h(px(1.)).bg(t::divider());
    div().w_full().flex().items_center().gap(px(8.)).child(line()).child(super::small(text).font_weight(t::WEIGHT_NAME)).child(line())
}

/// One thing of many that opens with a press: a card with a title, a line and some chips.
///
/// `kit::post_card("meeting-3", "Weekly product sync").line("Nov 27, 10:00 AM").chips([kit::chip("Notes")]).on_click(open)`
pub fn post_card(id: impl Into<ElementId>, title: impl Into<SharedString>) -> PostCard {
    PostCard { id: id.into(), title: title.into(), line: None, chips: vec![], look: Look::Rest, probe: None, click: None }
}

#[derive(IntoElement)]
pub struct PostCard {
    id: ElementId,
    title: SharedString,
    line: Option<SharedString>,
    chips: Vec<AnyElement>,
    look: Look,
    probe: Option<String>,
    click: Option<Click>,
}

impl PostCard {
    pub fn line(mut self, text: impl Into<SharedString>) -> Self {
        self.line = Some(text.into());
        self
    }
    pub fn chips<E: IntoElement>(mut self, chips: impl IntoIterator<Item = E>) -> Self {
        self.chips.extend(chips.into_iter().map(IntoElement::into_any_element));
        self
    }
    pub fn probe(mut self, name: impl Into<String>) -> Self {
        self.probe = Some(name.into());
        self
    }
    pub fn on_click(mut self, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Box::new(click));
        self
    }
}

impl RenderOnce for PostCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_of(&self.id, window, cx);
        let ringed = rings(&focus, self.look, window);
        let el = super::card().id(self.id).min_w_0().flex().flex_col().gap(px(4.)).cursor_pointer();
        let el = states(el, self.click.is_some(), self.look, |s| s.border_color(t::border()).bg(t::toast()), |s| s.border_color(t::border()).bg(t::panel()))
            .track_focus(&focus)
            .child(div().min_h(px(40.)).line_clamp(2).text_ellipsis().type_heading().text_color(t::strong()).child(self.title))
            .when_some(self.line, |d, line| d.child(div().cut().type_small().text_color(t::help()).child(line)))
            .child(div().mt(px(8.)).flex().flex_wrap().gap(px(6.)).children(self.chips))
            .when(ringed, |d| d.child(ring(t::RADIUS_8, true)))
            .when_some(self.click, |d, click| d.on_click(click));
        probed(el, self.probe)
    }
}
