//! Tabs: a few open things side by side, one of them on the page.
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Status, Tip, focus_of, icon, icon_button, icons, probed, ring, rings, states, status_dot, with_tip};
use crate::theme::{self as t, TypeStyles as _};

type Act = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

/// Closable terminal tabs stay 196 px wide so changing titles cannot move a click target.
/// Source and layout selectors keep their natural width, up to 200 px.
///
/// `kit::tab("t1", "Git Bash").icon(icons::CODE).selected(true).on_press(open).on_close("Close terminal", close)`
pub fn tab(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Tab {
    Tab { id: id.into(), label: label.into(), icon: None, status: None, selected: false, unread: false, tip: None, probe: None, press: None, close: None }
}

#[derive(IntoElement)]
pub struct Tab {
    id: ElementId,
    label: SharedString,
    icon: Option<IconName>,
    status: Option<Status>,
    selected: bool,
    unread: bool,
    tip: Option<Tip>,
    probe: Option<String>,
    press: Option<Act>,
    close: Option<(SharedString, Act)>,
}

impl Tab {
    pub fn icon(mut self, name: IconName) -> Self {
        self.icon = Some(name);
        self
    }
    /// A dot on the icon: something runs in there, or it ended.
    pub fn status(mut self, status: Option<Status>) -> Self {
        self.status = status;
        self
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// Something new in there.
    pub fn unread(mut self, unread: bool) -> Self {
        self.unread = unread;
        self
    }
    pub fn tip(mut self, tip: impl Into<Tip>) -> Self {
        self.tip = Some(tip.into());
        self
    }
    /// The button that closes it has the same name with `-close` behind it.
    pub fn probe(mut self, name: impl Into<String>) -> Self {
        self.probe = Some(name.into());
        self
    }
    /// Acts as the button goes down, and with Enter or Space.
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(std::rc::Rc::new(press));
        self
    }
    /// A small button at the right end; the middle button of the mouse does the same.
    pub fn on_close(mut self, name: impl Into<SharedString>, close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.close = Some((name.into(), std::rc::Rc::new(close)));
        self
    }
}

impl RenderOnce for Tab {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_of(&self.id, window, cx);
        let ringed = rings(&focus, super::Look::Rest, window);
        let fixed = self.close.is_some();
        let bright = self.selected || self.unread;
        let selected = self.selected;
        let el = div()
            .id(self.id.clone())
            .relative()
            .flex_none()
            .map(|d| if fixed { d.w(px(196.)) } else { d.max_w(px(200.)) })
            .h(t::ROW)
            .pl(px(8.))
            .pr(px(if self.close.is_some() { 4. } else { 8. }))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(t::RADIUS_8)
            .type_label()
            .font_weight(if self.unread { t::WEIGHT_ATTENTION } else { t::WEIGHT_ROW })
            .text_color(if bright { t::strong() } else { t::muted() })
            .when(self.selected, |d| d.bg(t::selected()));
        let (hover, pressed): (fn(StyleRefinement) -> StyleRefinement, fn(StyleRefinement) -> StyleRefinement) =
            if self.selected { (|s| s.bg(t::selected()), |s| s.bg(t::selected())) } else { (|s| s.bg(t::hover()).text_color(t::text()), |s| s.bg(t::hover_strong()).text_color(t::strong())) };
        let mut el = states(el, true, super::Look::Rest, hover, pressed)
            .track_focus(&focus)
            .when_some(self.icon, |d, name| d.child(div().relative().flex_none().size(px(16.)).child(icon(name, 16.)).children(self.status.map(|status| dot_on_icon(status, selected)))))
            .child(div().map(|d| if fixed { d.flex_1() } else { d.flex_initial() }).cut().in_middle().child(self.label))
            .when(ringed, |d| d.child(ring(t::RADIUS_8, true)));
        if let Some(press) = self.press {
            let by_key = press.clone();
            el = el.on_mouse_down(MouseButton::Left, move |_, window, cx| press(window, cx)).on_click(move |event, window, cx| {
                if matches!(event, ClickEvent::Keyboard(_)) {
                    by_key(window, cx);
                }
            });
        }
        if let Some((name, close)) = self.close {
            let by_middle = close.clone();
            let mut button = icon_button(ElementId::from((self.id.clone(), "close")), icons::CLOSE, name).size(20., 14.).on_click(move |_, window, cx| close(window, cx));
            if let Some(name) = &self.probe {
                button = button.probe(format!("{name}-close"));
            }
            el = el
                .on_mouse_down(MouseButton::Middle, move |_, window, cx| by_middle(window, cx))
                // A press on the button must not open the tab first.
                .child(div().flex_none().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(button));
        }
        if let Some(tip) = self.tip {
            el = with_tip(el, self.id, tip);
        }
        probed(el, self.probe)
    }
}

/// Cut out of the icon with the colour of the tab, which is a wash over the page.
fn dot_on_icon(status: super::Status, selected: bool) -> Div {
    let wash = div().p(px(2.)).rounded_full().when(selected, |d| d.bg(t::selected())).child(status_dot(status, 8., t::page()));
    div().absolute().right(px(-5.)).bottom(px(-4.)).rounded_full().bg(t::page()).child(wash)
}
