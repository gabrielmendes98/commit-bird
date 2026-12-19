//! "Shortcuts" and "Overlay shortcuts": a field per action, and the way back to its default.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::ui::kit::{self, icons};
use crate::ui::workspace::WorkspaceView;

pub const SHORTCUT_FIELDS: &[(&str, &str)] = &[
    ("HOTKEY", "Start or end session"),
    ("SCREEN_ASSIST_HOTKEY", "Ask about your screen or audio"),
    ("IMPROVE_SOLUTION_HOTKEY", "Improve solution (also in stealth)"),
    ("CLEAR_CHAT_HOTKEY", "Start a new chat"),
    ("SETTINGS_HOTKEY", "Open settings"),
    ("SCREENSHOT_HOTKEY", "Region screenshot"),
    ("FULL_SCREENSHOT_HOTKEY", "Full screenshot"),
    ("STEALTH_HOTKEY", "Toggle stealth / restore app"),
];

pub const OVERLAY_SHORTCUT_FIELDS: &[(&str, &str)] = &[
    ("OVERLAY_TOGGLE_HOTKEY", "Show / hide overlay"),
    ("OVERLAY_RESET_HOTKEY", "Center / reset opacity"),
    ("OVERLAY_LEFT_HOTKEY", "Move left"),
    ("OVERLAY_RIGHT_HOTKEY", "Move right"),
    ("OVERLAY_UP_HOTKEY", "Move up"),
    ("OVERLAY_DOWN_HOTKEY", "Move down"),
    ("OVERLAY_SCROLL_UP_HOTKEY", "Scroll reply up"),
    ("OVERLAY_SCROLL_DOWN_HOTKEY", "Scroll reply down"),
    ("OVERLAY_OPACITY_DOWN_HOTKEY", "Decrease opacity"),
    ("OVERLAY_OPACITY_UP_HOTKEY", "Increase opacity"),
];

/// The name of the key that "CommandOrControl" means on this PC.
const COMMAND_OR_CONTROL: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };

/// A stored shortcut as a person reads and types it: "Ctrl+K" for "CommandOrControl+K".
pub(super) fn shown(value: &str) -> String {
    let name = |part: &str| if matches!(part.trim().to_ascii_lowercase().as_str(), "commandorcontrol" | "cmdorctrl") { COMMAND_OR_CONTROL.to_string() } else { part.to_string() };
    value.split('+').map(name).collect::<Vec<_>>().join("+")
}

/// What is saved for a typed shortcut. One that reads like a `known` one, which is the saved
/// shortcut or the default, keeps its stored form: saving a form that nobody changed changes nothing.
pub(super) fn stored(typed: &str, known: &[String]) -> String {
    known.iter().find(|value| shown(value) == typed.trim()).cloned().unwrap_or_else(|| typed.to_string())
}

/// The fields of one of the two lists, two in a row.
pub(super) fn section(view: &WorkspaceView, keys: &[(&str, &str)], cx: &App) -> Div {
    let defaults = &view.store.read(cx).state.shortcut_defaults;
    let fields = view.settings.shortcuts.iter().filter(|(key, ..)| keys.iter().any(|(k, _)| k == key));
    div().grid().grid_cols(2).gap_x(px(20.)).gap_y(px(24.)).children(fields.map(|(key, label, input)| {
        let fallback = shown(defaults.get(*key).map(String::as_str).unwrap_or_default());
        let changed = input.read(cx).value().as_ref() != fallback;
        kit::text_field(input).label(*label).when(changed, |field| {
            let (view, input) = (view.view.clone(), input.clone());
            field.trailing(kit::icon_button(SharedString::from(format!("reset-{key}")), icons::RESET, "Reset").size(24., 16.).on_click(move |_, window, cx| {
                let fallback = fallback.clone();
                input.update(cx, |i, cx| i.set_value(fallback, window, cx));
                let _ = view.update(cx, |_, cx| cx.notify());
            }))
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn shortcuts_are_read_with_ctrl_and_saved_in_the_form_they_had() {
        let ctrl = COMMAND_OR_CONTROL;
        let default = "CommandOrControl+Shift+\\".to_string();
        assert_eq!(shown(&default), format!("{ctrl}+Shift+\\"));
        assert_eq!(shown("cmdorctrl+Enter"), format!("{ctrl}+Enter"));
        assert_eq!([shown("Alt+Shift+="), shown("Ctrl++"), shown("")], ["Alt+Shift+=", "Ctrl++", ""]);
        // Nobody changed it, or it is the default again.
        let known = ["CmdOrCtrl+K".to_string(), default.clone()];
        assert_eq!(stored(&format!("{ctrl}+K"), &known), "CmdOrCtrl+K");
        assert_eq!(stored(&format!("{ctrl}+Shift+\\ "), &known), default);
        // Changed, turned off, or typed in the old form.
        assert_eq!(stored("Alt+Shift+K", &known), "Alt+Shift+K");
        assert_eq!(stored("", &known), "");
        assert_eq!(stored("CommandOrControl+J", &known), "CommandOrControl+J");
        // Off, with a default: it stays off.
        assert_eq!(stored("", &[String::new(), default.clone()]), "");
    }
}
