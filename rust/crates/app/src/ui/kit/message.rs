//! A message in a conversation, as in a chat: picture at the left, name and time above the words.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Look, Tone, probed};
use crate::theme::{self as t, TypeStyles as _};

/// Who wrote it, when, and what. Tools show at the upper right while the pointer is on it.
///
/// `kit::message("answer-3", "Commit Bird").tag("App").time("12:37").body(text).tools([copy, retry])`
pub fn message(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Message {
    Message { id: id.into(), name: name.into(), picture: None, tag: None, note: None, time: None, body: vec![], tools: vec![], by_key: false, error: false, look: Look::Rest, probe: None }
}

#[derive(IntoElement)]
pub struct Message {
    id: ElementId,
    name: SharedString,
    picture: Option<AnyElement>,
    tag: Option<SharedString>,
    note: Option<SharedString>,
    time: Option<SharedString>,
    body: Vec<AnyElement>,
    tools: Vec<AnyElement>,
    by_key: bool,
    error: bool,
    look: Look,
    probe: Option<String>,
}

impl Message {
    /// A picture of 40; without one the initials of the name.
    pub fn picture(mut self, el: impl IntoElement) -> Self {
        self.picture = Some(el.into_any_element());
        self
    }
    /// A word after the name: "App", "Claude Code".
    pub fn tag(mut self, text: impl Into<SharedString>) -> Self {
        self.tag = Some(text.into());
        self
    }
    /// A quiet word after the name, for what is only news now and then: the mode of an answer.
    pub fn note(mut self, text: impl Into<SharedString>) -> Self {
        self.note = Some(text.into());
        self
    }
    pub fn time(mut self, text: impl Into<SharedString>) -> Self {
        self.time = Some(text.into());
        self
    }
    /// What it says. Can be called more than once: words, an embed, buttons.
    pub fn body(mut self, el: impl IntoElement) -> Self {
        self.body.push(el.into_any_element());
        self
    }
    /// Icon buttons of the toolbar, left to right.
    pub fn tools<E: IntoElement>(mut self, tools: impl IntoIterator<Item = E>) -> Self {
        self.tools.extend(tools.into_iter().map(IntoElement::into_any_element));
        self
    }
    /// A button of a toolbar that Tab reaches, too: it shows while the keyboard is on it. Who uses
    /// this says with `Look::Hover` that the pointer is on the message.
    pub fn tool(mut self, button: impl IntoElement) -> Self {
        self.by_key = true;
        self.tools.push(button.into_any_element());
        self
    }
    /// It did not work out: the words are red.
    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }
    /// `Look::Hover` shows the toolbar without a pointer.
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
    pub fn probe(mut self, name: impl Into<String>) -> Self {
        self.probe = Some(name.into());
        self
    }
}

impl RenderOnce for Message {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let group: SharedString = format!("message-{}", self.id).into();
        let keys = self.by_key.then(|| super::group_focus(&self.id, window, cx));
        let shown = self.look == Look::Hover || keys.as_ref().is_some_and(|keys| keys.contains_focused(window, cx));
        let picture = self.picture.unwrap_or_else(|| super::avatar(self.name.clone(), 40.).into_any_element());
        let el = div()
            .id(self.id)
            .group(group.clone())
            .relative()
            .w_full()
            .min_h(px(48.))
            .pl(px(72.))
            .pr(px(48.))
            .py(px(2.))
            .hover(|s| s.bg(t::message_hover()))
            .when(shown, |d| d.bg(t::message_hover()))
            .child(div().absolute().left(px(16.)).top(px(4.)).child(picture))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(22.))
                    .child(div().type_body().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(self.name))
                    .when_some(self.tag, |d, tag| {
                        d.child(div().h(px(16.)).px(px(4.)).rounded(t::RADIUS_4).bg(t::brand()).text_color(t::on_brand()).type_small().font_weight(t::WEIGHT_TAG).child(tag))
                    })
                    // On the base line of the name, which is 2 lower than the middle for small letters.
                    .children(self.note.into_iter().chain(self.time).map(|text| super::small(text).relative().top(px(2.)))),
            )
            .child(div().min_w_0().flex().flex_col().gap(px(8.)).type_body().text_color(if self.error { Tone::Bad.ink() } else { t::text() }).children(self.body))
            .when(!self.tools.is_empty(), |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(-16.))
                        .right(px(16.))
                        .p(px(2.))
                        .flex()
                        .gap(px(2.))
                        .rounded(t::RADIUS_8)
                        .bg(t::card())
                        .border_1()
                        .border_color(t::border())
                        .map(|d| match &keys {
                            // What is not painted has no place for Tab, so this one is folded to
                            // nothing instead, where no pointer finds it.
                            Some(keys) => d.track_focus(keys).when(!shown, |d| d.size(px(0.)).p(px(0.)).border_0().overflow_hidden()),
                            None => d.when(!shown, |d| d.invisible().group_hover(group, |s| s.visible())),
                        })
                        .children(self.tools),
                )
            });
        probed(el, self.probe)
    }
}

/// What a message shows beside its words: a ticket, a pull request, a file. Max 520 wide.
///
/// `kit::embed().child(kit::section_title("Retry payments once")).child(kit::help("..."))`
pub fn embed() -> Div {
    div().w_full().max_w(px(520.)).bg(t::card()).border_1().border_color(t::border()).rounded(t::RADIUS_8).p(px(16.)).flex().flex_col().gap(px(8.))
}
