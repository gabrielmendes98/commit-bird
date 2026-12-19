//! Switch, checkbox and radio rows.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Look, Tip, focus_of, icon, icons, probed, ring, rings, states, with_tip};
use crate::theme::{self as t, TypeStyles as _};

type Change = std::rc::Rc<dyn Fn(bool, &mut Window, &mut App) + 'static>;

/// A switch, 48 x 24: acts at once. In a form that is saved later it works the same.
///
/// `kit::switch("protect", on).on_change(|on, _, cx| ..)`
pub fn switch(id: impl Into<ElementId>, on: bool) -> Switch {
    Switch { id: id.into(), on, label: None, disabled: false, look: Look::Rest, tip: None, probe: None, change: None }
}

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    on: bool,
    label: Option<SharedString>,
    disabled: bool,
    look: Look,
    tip: Option<Tip>,
    probe: Option<String>,
    change: Option<Change>,
}

impl Switch {
    /// Words after it, which can be pressed too. Rows of settings have their own.
    pub fn label(mut self, text: impl Into<SharedString>) -> Self {
        self.label = Some(text.into());
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn tip(mut self, tip: impl Into<Tip>) -> Self {
        self.tip = Some(tip.into());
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
    /// Called with the state it should have now.
    pub fn on_change(mut self, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.change = Some(std::rc::Rc::new(change));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on = self.on;
        let focus = focus_of(&self.id, window, cx);
        let ringed = !self.disabled && rings(&focus, self.look, window);
        let el = div()
            .id(self.id.clone())
            .relative()
            .flex_none()
            .w(px(48.))
            .h(px(24.))
            .rounded(px(12.))
            .border_1()
            .border_color(if on { t::button_edge() } else { t::switch_off_edge() })
            .bg(if on { t::brand() } else { t::switch_off() })
            .when(self.disabled, |d| d.opacity(0.5));
        let (hover, pressed): (fn(StyleRefinement) -> StyleRefinement, fn(StyleRefinement) -> StyleRefinement) =
            if on { (|s| s.bg(t::brand_hover()), |s| s.bg(t::brand_pressed())) } else { (|s| s.bg(t::hover()), |s| s.bg(t::hover_strong())) };
        let mut el = states(el, !self.disabled, self.look, hover, pressed)
            .child(
                // The knob: 18 round, 2 from the edge, with a mark so that on is not only a colour.
                div()
                    .absolute()
                    .top(px(2.))
                    .left(if on { px(26.) } else { px(2.) })
                    .size(px(18.))
                    .rounded_full()
                    .bg(t::on_fill())
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(on, |d| d.child(icon(icons::CHECK, 12.).text_color(t::brand())))
                    .when(!on, |d| d.child(icon(icons::CLOSE, 12.).text_color(t::offline()))),
            )
            .when(ringed, |d| d.child(ring(px(13.), false)));
        let by_label = self.change.clone().filter(|_| !self.disabled);
        if !self.disabled {
            el = el.track_focus(&focus);
            if let Some(change) = self.change {
                el = el.on_click(move |_, window, cx| change(!on, window, cx));
            }
        }
        if let Some(tip) = self.tip {
            el = with_tip(el, self.id.clone(), tip);
        }
        let el = probed(el, self.probe);
        let Some(label) = self.label else { return el.into_any_element() };
        let words = div()
            .id((self.id, "label"))
            .type_label()
            .text_color(t::text())
            .when(self.disabled, |d| d.opacity(0.5))
            .when_some(by_label, |d, change| d.cursor_pointer().on_click(move |_, window, cx| change(!on, window, cx)))
            .child(label);
        div().flex().items_center().gap(px(8.)).child(el).child(words).into_any_element()
    }
}

/// A checkbox with its words; the words can be pressed too.
///
/// `kit::checkbox("screen", on, "Use screen context").on_change(set)`
pub fn checkbox(id: impl Into<ElementId>, on: bool, label: impl Into<SharedString>) -> Checkbox {
    Checkbox { id: id.into(), on, label: label.into(), help: None, disabled: false, look: Look::Rest, tip: None, probe: None, change: None }
}

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    on: bool,
    label: SharedString,
    help: Option<SharedString>,
    disabled: bool,
    look: Look,
    tip: Option<Tip>,
    probe: Option<String>,
    change: Option<Change>,
}

impl Checkbox {
    /// A muted line under the words.
    pub fn help(mut self, text: impl Into<SharedString>) -> Self {
        self.help = Some(text.into());
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn tip(mut self, tip: impl Into<Tip>) -> Self {
        self.tip = Some(tip.into());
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
    pub fn on_change(mut self, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.change = Some(std::rc::Rc::new(change));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on = self.on;
        let focus = focus_of(&self.id, window, cx);
        let ringed = !self.disabled && rings(&focus, self.look, window);
        let el = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .items_start()
            .gap(px(8.))
            .min_h(px(20.))
            .rounded(t::RADIUS_4)
            .type_label()
            .line_height(px(20.))
            .text_color(t::text())
            .when(self.disabled, |d| d.opacity(0.5));
        let mut el = states(el, !self.disabled, self.look, |s| s.text_color(t::strong()), |s| s.text_color(t::strong()))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(px(20.))
                    .rounded(t::RADIUS_4)
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(if on { t::button_edge() } else { t::check_edge() })
                    .bg(if on { t::brand() } else { t::input() })
                    .when(on, |d| d.child(icon(icons::CHECK, 14.).text_color(t::on_fill())))
                    .when(ringed, |d| d.child(ring(px(5.), false).top(px(-3.)).left(px(-3.)).right(px(-3.)).bottom(px(-3.)))),
            )
            .child(div().min_w_0().when(self.help.is_some(), |d| d.flex_1()).flex().flex_col().child(self.label).when_some(self.help, |d, text| d.child(super::help(text))));
        if !self.disabled {
            el = el.track_focus(&focus);
            if let Some(change) = self.change {
                el = el.on_click(move |_, window, cx| change(!on, window, cx));
            }
        }
        if let Some(tip) = self.tip {
            el = with_tip(el, self.id, tip);
        }
        probed(el, self.probe)
    }
}

/// One choice of a few that are all shown: a row with a round mark, a word and a line of help.
///
/// `kit::radio_row("all", chosen == "all", "All repositories").help("Also the ones made later.").on_pick(click)`
pub fn radio_row(id: impl Into<ElementId>, chosen: bool, label: impl Into<SharedString>) -> RadioRow {
    RadioRow { id: id.into(), chosen, label: label.into(), help: None, disabled: false, look: Look::Rest, probe: None, pick: None }
}

#[derive(IntoElement)]
pub struct RadioRow {
    id: ElementId,
    chosen: bool,
    label: SharedString,
    help: Option<SharedString>,
    disabled: bool,
    look: Look,
    probe: Option<String>,
    pick: Option<super::Click>,
}

impl RadioRow {
    pub fn help(mut self, text: impl Into<SharedString>) -> Self {
        self.help = Some(text.into());
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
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
    pub fn on_pick(mut self, pick: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.pick = Some(Box::new(pick));
        self
    }
}

impl RenderOnce for RadioRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_of(&self.id, window, cx);
        let ringed = !self.disabled && rings(&focus, self.look, window);
        let el = div()
            .id(self.id.clone())
            .relative()
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .py(px(10.))
            .rounded(t::RADIUS_8)
            .bg(if self.chosen { t::selected() } else { t::hover() })
            .type_label()
            .text_color(if self.chosen { t::strong() } else { t::text() })
            .when(self.disabled, |d| d.opacity(0.5));
        let mut el = states(el, !self.disabled, self.look, |s| s.bg(t::selected()), |s| s.bg(t::selected()))
            .child(
                div()
                    .flex_none()
                    .size(px(20.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(if self.chosen { t::button_edge() } else { t::check_edge() })
                    .when(self.chosen, |d| d.bg(t::brand()).child(div().size(px(8.)).rounded_full().bg(t::on_fill()))),
            )
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().font_weight(t::WEIGHT_ROW).child(self.label)).when_some(self.help, |d, text| d.child(super::help(text))))
            .when(ringed, |d| d.child(ring(t::RADIUS_8, false)));
        if !self.disabled {
            el = el.track_focus(&focus);
            if let Some(pick) = self.pick {
                el = el.on_click(pick);
            }
        }
        probed(el, self.probe)
    }
}
