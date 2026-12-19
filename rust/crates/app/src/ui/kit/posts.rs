//! Posts: the cards of a list that each open something, the chips that filter them, and the card
//! with a coloured bar that says how something went.
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Click, Look, Tone, focus_of, icon, probed, ring, rings, states};
use crate::theme::{self as t, TypeStyles as _};

/// A card that opens what it is about, with a click, Enter or Space. Put buttons beside it, not in it.
///
/// `kit::post("pull-12").child(title).child(tags).on_click(open)`
pub fn post(id: impl Into<ElementId>) -> Post {
    Post { id: id.into(), flat: false, low: false, look: Look::Rest, probe: None, click: None, children: vec![] }
}

#[derive(IntoElement)]
pub struct Post {
    id: ElementId,
    flat: bool,
    low: bool,
    look: Look,
    probe: Option<String>,
    click: Option<Click>,
    children: Vec<AnyElement>,
}

impl Post {
    /// Without a surface of its own until the pointer is on it: for parts of a card.
    pub fn flat(mut self) -> Self {
        self.flat = true;
        self
    }
    /// 64 high, for two lines beside a picture of 40.
    pub fn low(mut self) -> Self {
        self.low = true;
        self
    }
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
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

impl ParentElement for Post {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Post {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_of(&self.id, window, cx);
        let acts = self.click.is_some();
        let ringed = acts && rings(&focus, self.look, window);
        let radius = if self.flat { t::RADIUS_8 } else { t::RADIUS_12 };
        let el = div().id(self.id).relative().flex_none().w_full().flex().rounded(radius).map(|d| match self.flat {
            true => d.px(px(8.)).py(px(8.)).gap(px(12.)),
            false => d.p(px(15.)).gap(px(16.)).bg(t::panel()).border_1().border_color(t::divider()).when(self.low, |d| d.py(px(11.)).items_center()),
        });
        let (hover, pressed): (fn(StyleRefinement) -> StyleRefinement, fn(StyleRefinement) -> StyleRefinement) = match self.flat {
            true => (|s| s.bg(t::hover()), |s| s.bg(t::hover_strong())),
            false => (|s| s.bg(t::menu()).border_color(t::border()), |s| s.bg(t::toast()).border_color(t::border())),
        };
        let mut el = states(el, acts, self.look, hover, pressed).children(self.children).when(ringed, |d| d.child(ring(radius, self.flat)));
        if let Some(click) = self.click {
            el = el.track_focus(&focus).on_click(click);
        }
        probed(el, self.probe)
    }
}

/// One of a few round chips above a list: 32 high, with the number of what it leaves.
///
/// `kit::filter_chip("merged", "Merged").count(3).on(chosen).on_click(choose)`
pub fn filter_chip(id: impl Into<ElementId>, label: impl Into<SharedString>) -> FilterChip {
    FilterChip { id: id.into(), label: label.into(), count: None, on: false, look: Look::Rest, probe: None, click: None }
}

#[derive(IntoElement)]
pub struct FilterChip {
    id: ElementId,
    label: SharedString,
    count: Option<usize>,
    on: bool,
    look: Look,
    probe: Option<String>,
    click: Option<Click>,
}

impl FilterChip {
    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }
    /// The one that is chosen.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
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

impl RenderOnce for FilterChip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_of(&self.id, window, cx);
        let ringed = rings(&focus, self.look, window);
        let el = div()
            .id(self.id)
            .relative()
            .flex_none()
            .h(t::BUTTON)
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded_full()
            .whitespace_nowrap()
            .border_1()
            .type_label()
            .font_weight(t::WEIGHT_BUTTON)
            .map(|d| if self.on { d.bg(t::mention()).border_color(t::brand()).text_color(t::strong()) } else { d.bg(t::secondary()).border_color(t::border_panel()).text_color(t::text()) });
        let (hover, pressed): (fn(StyleRefinement) -> StyleRefinement, fn(StyleRefinement) -> StyleRefinement) = match self.on {
            true => (|s| s.bg(t::mention()), |s| s.bg(t::mention())),
            false => (|s| s.bg(t::secondary_fill_hover()).text_color(t::strong()), |s| s.bg(t::secondary_fill_pressed())),
        };
        let mut el = states(el, true, self.look, hover, pressed)
            .child(self.label)
            .when_some(self.count, |d, count| d.child(div().font_weight(t::WEIGHT_TEXT).text_color(if self.on { t::text() } else { t::muted() }).child(count.to_string())))
            .when(ringed, |d| d.child(ring(px(16.), false)))
            .track_focus(&focus);
        if let Some(click) = self.click {
            el = el.on_click(click);
        }
        probed(el, self.probe)
    }
}

/// A state that needs nobody: words without a surface, with a small sign in its colour if it has one.
/// As high as a tag, to stand beside one.
///
/// `kit::quiet_state(Some(icons::CHECK), "Approved", Tone::Good)`
pub fn quiet_state(name: Option<IconName>, text: impl Into<SharedString>, tone: Tone) -> Div {
    div()
        .flex_none()
        .h(px(20.))
        .flex()
        .items_center()
        .gap(px(4.))
        .whitespace_nowrap()
        .type_small()
        .text_color(t::help())
        .children(name.map(|name| icon(name, 14.).flex_none().text_color(tone.ink())))
        .child(text.into())
}

/// A card with a bar in the colour of what it says, at its left edge. Say it in words as well.
///
/// `kit::barred(Tone::Good).child(kit::section_title("Looks ready"))`
pub fn barred(tone: Tone) -> Div {
    // The bar lies beside the card. It is cut from a wider piece, because corners are never rounder
    // than half of what they belong to.
    let bar = div().absolute().left(px(-4.)).top(px(-1.)).bottom(px(-1.)).w(px(4.)).overflow_hidden().child(div().w(px(16.)).h_full().rounded_l(px(6.)).bg(tone.accent()));
    div()
        .relative()
        .ml(px(4.))
        .bg(t::card())
        .border_t_1()
        .border_r_1()
        .border_b_1()
        .border_color(t::border())
        .rounded_r(t::RADIUS_8)
        .px(px(16.))
        .py(px(16.))
        .flex()
        .flex_col()
        .child(bar)
}

/// The way to a place, after the words that are about it: 13/18 in the colour of links.
///
/// `kit::place("src/pay/retry.ts:28")`
pub fn place(text: impl Into<SharedString>) -> Div {
    div().cut().text_size(px(13.)).line_height(px(18.)).text_color(t::link()).child(text.into())
}
