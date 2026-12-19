//! The state behind the fields of the kit: how a view makes them, reads them and fills them.
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::*;

pub use crate::ui::kit::{Opt, Picked, SelectState};

pub type SelectBox = Entity<SelectState>;

pub fn new_select(options: Vec<Opt>, selected: &str, _: &mut Window, cx: &mut App) -> SelectBox {
    cx.new(|_| SelectState::new(options, selected))
}

pub fn select_value(select: &SelectBox, cx: &App) -> String {
    select.read(cx).value.as_ref().map(|v| v.to_string()).unwrap_or_default()
}

/// Sets the choice, and the options when there are new ones. Nobody is told: only a person picks.
pub fn set_select(select: &SelectBox, options: Option<Vec<Opt>>, value: &str, _: &mut Window, cx: &mut App) {
    select.update(cx, |s, cx| s.set(options, value, cx));
}

pub fn new_input(value: &str, placeholder: &str, masked: bool, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    let value = value.to_string();
    let placeholder = placeholder.to_string();
    cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(placeholder).masked(masked);
        s.set_value(value, window, cx);
        s
    })
}

pub fn new_textarea(value: &str, placeholder: &str, window: &mut Window, cx: &mut App) -> Entity<TextareaState> {
    let value = value.to_string();
    let placeholder = placeholder.to_string();
    cx.new(|cx| {
        let mut s = TextareaState::new(window, cx).placeholder(placeholder);
        s.set_value(value, window, cx);
        s
    })
}

/// Calls `then` when Enter is pressed in the input (a form's implicit submission).
pub fn on_enter<V: 'static>(input: &Entity<InputState>, window: &mut Window, cx: &mut Context<V>, then: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static) -> Subscription {
    cx.subscribe_in(input, window, move |view, _, event: &gpui_kit::component::input::InputEvent, window, cx| {
        if let gpui_kit::component::input::InputEvent::PressEnter { .. } = event {
            then(view, window, cx);
        }
    })
}

pub fn input_value(input: &Entity<InputState>, cx: &App) -> String {
    input.read(cx).value().to_string()
}

pub fn textarea_value(input: &Entity<TextareaState>, cx: &App) -> String {
    input.read(cx).value().to_string()
}
