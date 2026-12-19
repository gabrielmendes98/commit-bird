//! A shortcut of the settings: its keys as caps. A press on them waits for the next keys.
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Look, focus_of, icon, icons, ring, rings, shortcut_label};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::probe::probe;

type Press = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the action is at the left, its keys at the right, 40 high. Without a label only the keys,
/// as the control of a `settings_row`. Keys that arrive while it
/// records do not come here: the page gets them from the store and gives the new value.
///
/// `kit::shortcut_field("new-chat", "Start a new chat", "Ctrl+R").recording(now).on_record(start).on_stop(stop)`
pub fn shortcut_field(id: impl Into<ElementId>, label: impl Into<SharedString>, value: impl Into<SharedString>) -> ShortcutField {
    ShortcutField { id: id.into(), label: label.into(), value: value.into(), recording: false, missing: None, error: None, disabled: false, probe: None, record: None, stop: None, reset: None }
}

#[derive(IntoElement)]
pub struct ShortcutField {
    id: ElementId,
    label: SharedString,
    value: SharedString,
    recording: bool,
    missing: Option<SharedString>,
    error: Option<SharedString>,
    disabled: bool,
    probe: Option<String>,
    record: Option<Press>,
    stop: Option<Press>,
    reset: Option<Press>,
}

impl ShortcutField {
    /// It waits for its keys.
    pub fn recording(mut self, recording: bool) -> Self {
        self.recording = recording;
        self
    }
    /// What the last keys lacked, while it records.
    pub fn missing(mut self, text: Option<impl Into<SharedString>>) -> Self {
        self.missing = text.map(Into::into);
        self
    }
    /// What is wrong with its keys.
    pub fn error(mut self, text: Option<impl Into<SharedString>>) -> Self {
        self.error = text.map(Into::into);
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// The way back to the default has the same name with "Reset".
    pub fn probe(mut self, name: impl Into<String>) -> Self {
        self.probe = Some(name.into());
        self
    }
    /// A click, or Enter on it.
    pub fn on_record(mut self, record: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.record = Some(Rc::new(record));
        self
    }
    /// A press beside it, or the keyboard went elsewhere.
    pub fn on_stop(mut self, stop: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.stop = Some(Rc::new(stop));
        self
    }
    /// Shows the button that brings the default back.
    pub fn on_reset(mut self, reset: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.reset = Some(Rc::new(reset));
        self
    }
}

/// A key, 24 high.
fn cap(key: &str) -> Div {
    div()
        .flex_none()
        .h(px(24.))
        .min_w(px(24.))
        .px(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(t::RADIUS_4)
        .bg(t::secondary_raised())
        .border_1()
        .border_color(t::border())
        .type_small()
        .font_weight(t::WEIGHT_NAME)
        .text_color(t::text())
        .child(key.to_string())
}

impl RenderOnce for ShortcutField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_of(&self.id, window, cx);
        let (recording, off) = (self.recording, self.value.is_empty());
        if recording && !focus.is_focused(window) && !crate::shots::active()
            && let Some(stop) = self.stop.clone()
        {
            window.defer(cx, move |window, cx| stop(window, cx));
        }
        let ringed = !recording && !self.disabled && rings(&focus, Look::Rest, window);
        let reset = self.reset.filter(|_| !recording && !self.disabled).map(|reset| {
            super::icon_button((self.id.clone(), "reset"), icons::RESET, "Reset").size(24., 16.).probe(self.probe.as_ref().map(|name| format!("{name}Reset")).unwrap_or_default()).on_click(move |_, window, cx| {
                // The field below it must not start to record.
                cx.stop_propagation();
                reset(window, cx);
            })
        });
        let keys = match () {
            _ if recording => div().text_color(t::text()).child("Press the keys"),
            _ if off => div().text_color(t::muted()).child("Off"),
            _ => div().flex().items_center().gap(px(4.)).children(shortcut_label(&self.value).split(' ').map(cap)),
        };
        let field = super::field_box(false, recording || self.error.is_some(), self.disabled)
            .id(self.id)
            .h(t::INPUT)
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(keys.flex_1().min_w_0())
            .children(reset)
            .when(ringed, |d| d.child(ring(t::RADIUS_8, false)))
            .when_some(self.probe, |d, name| d.child(probe(name)))
            .when(!self.disabled, |d| d.track_focus(&focus).cursor_pointer())
            .when(!self.disabled && !recording, |d| d.hover(|s| s.bg(t::hover())).when_some(self.record, |d, record| d.on_click(move |_, window, cx| record(window, cx))))
            .when_some(self.stop.filter(|_| recording), |d, stop| d.on_mouse_down_out(move |_, window, cx| stop(window, cx)));
        let says = match (recording, self.missing, self.error) {
            (true, Some(missing), _) => Some((missing, t::yellow())),
            (true, None, _) => Some(("Esc keeps it, Backspace turns it off.".into(), t::muted())),
            (false, _, Some(error)) => Some((error, t::red_text())),
            _ => None,
        };
        div()
            .w_full()
            .flex()
            .items_start()
            .gap(px(24.))
            .when(!self.label.is_empty(), |d| d.child(div().flex_1().min_w_0().h(t::INPUT).flex().items_center().child(div().min_w_0().type_heading().text_color(t::text()).child(self.label))))
            .child(
                div().flex_none().w(px(280.)).flex().flex_col().gap(px(4.)).child(field).when_some(says, |d, (text, color)| {
                    let warns = color != t::muted();
                    d.child(div().flex().items_start().gap(px(4.)).type_small().text_color(color).when(warns, |d| d.child(icon(icons::WARNING, 14.).flex_none().mt(px(1.)))).child(div().min_w_0().child(text)))
                }),
            )
    }
}
