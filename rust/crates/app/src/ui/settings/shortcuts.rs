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

/// The fields of one of the two lists, two in a row.
pub(super) fn section(view: &WorkspaceView, keys: &[(&str, &str)], cx: &App) -> Div {
    let defaults = &view.store.read(cx).state.shortcut_defaults;
    let shown = view.settings.shortcuts.iter().filter(|(key, ..)| keys.iter().any(|(k, _)| k == key));
    div().grid().grid_cols(2).gap_x(px(20.)).gap_y(px(24.)).children(shown.map(|(key, label, input)| {
        let fallback = defaults.get(*key).cloned().unwrap_or_default();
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
