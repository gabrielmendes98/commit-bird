//! Text fields. The text lives in an `InputState` or `TextareaState` (see `ui/fields.rs`).
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Look, icon, icons};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::probe::probe;

/// The surface every field shares: darker than what it lies on, an edge, the brand edge while
/// the cursor is in it, red while what it holds is wrong.
pub(crate) fn field_box(focused: bool, wrong: bool, disabled: bool) -> Div {
    div()
        .relative()
        .w_full()
        .rounded(t::RADIUS_8)
        .bg(t::input())
        .border_1()
        .border_color(if focused { t::input_focus() } else if wrong { t::red_text() } else { t::border() })
        .type_label()
        .text_color(t::text())
        .when(disabled, |d| d.opacity(0.5))
}

/// What goes above and under a control: its name, its help, what is wrong with it.
///
/// `kit::labelled("Language", control).help("Spoken in the meeting.")`
pub fn labelled(label: impl Into<SharedString>, control: impl IntoElement) -> Labelled {
    Labelled { label: Some(label.into()), help: None, error: None, control: control.into_any_element() }
}

#[derive(IntoElement)]
pub struct Labelled {
    label: Option<SharedString>,
    help: Option<SharedString>,
    error: Option<SharedString>,
    control: AnyElement,
}

impl Labelled {
    pub fn help(mut self, text: impl Into<SharedString>) -> Self {
        self.help = Some(text.into());
        self
    }
    /// Takes the place of the help text, in red and with an icon.
    pub fn error(mut self, text: Option<impl Into<SharedString>>) -> Self {
        self.error = text.map(Into::into);
        self
    }
}

impl RenderOnce for Labelled {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .when_some(self.label, |d, label| d.child(div().type_label().font_weight(t::WEIGHT_NAME).text_color(t::text()).child(label)))
            .child(self.control)
            .map(|d| match (self.error, self.help) {
                (Some(error), _) => d.child(
                    div().flex().items_start().gap(px(6.)).type_label().text_color(t::red_text()).child(icon(icons::ERROR, 16.).mt(px(1.))).child(div().min_w_0().child(error)),
                ),
                (None, Some(help)) => d.child(super::help(help)),
                (None, None) => d,
            })
    }
}

/// A line of text, 40 high.
///
/// `kit::text_field(&self.name).label("Project name").help("Shown on the Board.")`
pub fn text_field(input: &Entity<InputState>) -> TextField {
    TextField { input: input.clone(), label: None, help: None, error: None, icon: None, trailing: None, clearable: false, compact: false, disabled: false, look: Look::Rest, probe: None }
}

/// A text field with a magnifier and, once something is typed, a button that empties it.
///
/// `kit::search_field(&self.search)`
pub fn search_field(input: &Entity<InputState>) -> TextField {
    let mut field = text_field(input);
    field.icon = Some(icons::SEARCH);
    field.clearable = true;
    field
}

#[derive(IntoElement)]
pub struct TextField {
    input: Entity<InputState>,
    label: Option<SharedString>,
    help: Option<SharedString>,
    error: Option<SharedString>,
    icon: Option<IconName>,
    trailing: Option<AnyElement>,
    clearable: bool,
    compact: bool,
    disabled: bool,
    look: Look,
    probe: Option<String>,
}

impl TextField {
    pub fn label(mut self, text: impl Into<SharedString>) -> Self {
        self.label = Some(text.into());
        self
    }
    pub fn help(mut self, text: impl Into<SharedString>) -> Self {
        self.help = Some(text.into());
        self
    }
    /// What is wrong with what it holds.
    pub fn error(mut self, text: Option<impl Into<SharedString>>) -> Self {
        self.error = text.map(Into::into);
        self
    }
    pub fn icon(mut self, name: IconName) -> Self {
        self.icon = Some(name);
        self
    }
    /// Something at the right end: a small button or a unit.
    pub fn trailing(mut self, el: impl IntoElement) -> Self {
        self.trailing = Some(el.into_any_element());
        self
    }
    /// 32 high, for headers and toolbars.
    pub fn compact(mut self) -> Self {
        self.compact = true;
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
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focused = self.look == Look::Focus || self.input.read(cx).focus_handle(cx).is_focused(window);
        let filled = !self.input.read(cx).value().is_empty();
        let (input, to_focus) = (self.input.clone(), self.input.clone());
        let control = field_box(focused && !self.disabled, self.error.is_some(), self.disabled)
            .h(if self.compact { t::BUTTON } else { t::INPUT })
            .px(if self.compact { px(8.) } else { px(12.) })
            .flex()
            .items_center()
            .gap(px(8.))
            .when_some(self.icon, |d, name| d.child(icon(name, 16.).flex_none().text_color(t::muted())))
            // A press beside the text (icon, padding) puts the cursor in the field as well.
            .when(!self.disabled, |d| d.cursor(CursorStyle::IBeam).on_mouse_down(MouseButton::Left, move |_, window, cx| to_focus.update(cx, |i, cx| i.focus(window, cx))))
            .child(div().flex_1().min_w_0().in_middle().child(Input::new(&self.input).appearance(false).disabled(self.disabled).px(px(0.)).text_size(px(14.)).text_color(t::text())))
            .when(self.clearable && filled && !self.disabled, |d| {
                d.child(super::icon_button(("clear", self.input.entity_id()), icons::CLOSE, "Clear").size(24., 16.).on_click(move |_, window, cx| {
                    input.update(cx, |i, cx| {
                        i.set_value("", window, cx);
                        i.focus(window, cx);
                        // `set_value` is silent, and the list below follows what is typed.
                        cx.emit(gpui_kit::component::input::InputEvent::Change);
                    })
                }))
            })
            .children(self.trailing)
            .when_some(self.probe, |d, name| d.child(probe(name)));
        Labelled { label: self.label, help: self.help, error: self.error, control: control.into_any_element() }
    }
}

/// Over a text area: a text that overflows keeps every turn of the wheel, also at its end, so that
/// the dialog around it would stand still. Here those turns go to the dialog.
fn wheel_goes_on(input: Entity<TextareaState>) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if !phase.capture() || !hitbox.should_handle_scroll(window) {
                    return;
                }
                let by = event.delta.pixel_delta(window.line_height()).y;
                let text = input.read(cx);
                let last = (text.content_height_f64() as f32 - f32::from(text.input_bounds().size.height)).max(0.);
                let at = -f32::from(text.scroll_offset().y);
                let ends = if by > px(0.) { at <= 0.5 } else { at >= last - 0.5 };
                if by != px(0.) && ends && super::scroll_dialog(by, window, cx) {
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .size_full()
    .top_0()
    .left_0()
}

/// Several lines of text.
///
/// `kit::text_area(&self.notes, 120.).label("Notes")`
pub fn text_area(input: &Entity<TextareaState>, height: f32) -> TextArea {
    TextArea { input: input.clone(), height, label: None, help: None, error: None, mono: false, disabled: false, in_dialog: false, look: Look::Rest, probe: None }
}

#[derive(IntoElement)]
pub struct TextArea {
    input: Entity<TextareaState>,
    height: f32,
    label: Option<SharedString>,
    help: Option<SharedString>,
    error: Option<SharedString>,
    mono: bool,
    disabled: bool,
    in_dialog: bool,
    look: Look,
    probe: Option<String>,
}

impl TextArea {
    pub fn label(mut self, text: impl Into<SharedString>) -> Self {
        self.label = Some(text.into());
        self
    }
    pub fn help(mut self, text: impl Into<SharedString>) -> Self {
        self.help = Some(text.into());
        self
    }
    pub fn error(mut self, text: Option<impl Into<SharedString>>) -> Self {
        self.error = text.map(Into::into);
        self
    }
    /// Commands and code.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    /// It lies in a dialog: the wheel moves the dialog when the text is at its end.
    pub fn in_dialog(mut self) -> Self {
        self.in_dialog = true;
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
}

impl RenderOnce for TextArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focused = self.look == Look::Focus || self.input.read(cx).focus_handle(cx).is_focused(window);
        let control = field_box(focused && !self.disabled, self.error.is_some(), self.disabled)
            .h(px(self.height))
            // The component pads its own text by 10 and 8.
            .px(px(2.))
            .py(px(2.))
            .line_height(px(20.))
            .when(self.mono, |d| d.font_family(t::MONO))
            .child(Textarea::new(&self.input).appearance(false).disabled(self.disabled).p(px(0.)).text_size(px(14.)).text_color(t::text()).h(px(self.height - 6.)))
            .when(self.in_dialog, |d| d.child(wheel_goes_on(self.input.clone())))
            .when_some(self.probe, |d, name| d.child(probe(name)));
        Labelled { label: self.label, help: self.help, error: self.error, control: control.into_any_element() }
    }
}
