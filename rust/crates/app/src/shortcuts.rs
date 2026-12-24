//! Keyboard shortcuts: the shortcut table from `src/settings-config.ts`, in-window
//! matching (`attachLocalShortcuts` in `src/main.ts:348`) and the Windows rule that
//! keeps everyday Ctrl combinations system-wide only while the overlay is visible.
use commit_bird_core::settings::normalize_shortcut;
use commit_bird_core::Platform;
use gpui_kit::Keystroke;

use crate::controller::Action;

/// Every shortcut setting, in the original order.
pub const SHORTCUT_KEYS: &[&str] = &[
    "HOTKEY",
    "SCREENSHOT_HOTKEY",
    "FULL_SCREENSHOT_HOTKEY",
    "STEALTH_HOTKEY",
    "OVERLAY_TOGGLE_HOTKEY",
    "OVERLAY_LEFT_HOTKEY",
    "OVERLAY_RIGHT_HOTKEY",
    "OVERLAY_UP_HOTKEY",
    "OVERLAY_DOWN_HOTKEY",
    "OVERLAY_SCROLL_UP_HOTKEY",
    "OVERLAY_SCROLL_DOWN_HOTKEY",
    "OVERLAY_OPACITY_DOWN_HOTKEY",
    "OVERLAY_OPACITY_UP_HOTKEY",
    "OVERLAY_RESET_HOTKEY",
    "SCREEN_ASSIST_HOTKEY",
    "IMPROVE_SOLUTION_HOTKEY",
    "CLEAR_CHAT_HOTKEY",
    "SETTINGS_HOTKEY",
];

/// `hotkeyHandlers` in `src/main.ts:321`.
pub fn action_for(key: &str) -> Option<Action> {
    Some(match key {
        "HOTKEY" => Action::SessionHotkey,
        "SCREENSHOT_HOTKEY" => Action::Screenshot,
        "FULL_SCREENSHOT_HOTKEY" => Action::FullScreenshot,
        "STEALTH_HOTKEY" => Action::ToggleStealth,
        "OVERLAY_TOGGLE_HOTKEY" => Action::ToggleOverlay,
        "OVERLAY_LEFT_HOTKEY" => Action::MoveOverlay(-40, 0),
        "OVERLAY_RIGHT_HOTKEY" => Action::MoveOverlay(40, 0),
        "OVERLAY_UP_HOTKEY" => Action::MoveOverlay(0, -40),
        "OVERLAY_DOWN_HOTKEY" => Action::MoveOverlay(0, 40),
        "OVERLAY_SCROLL_UP_HOTKEY" => Action::ScrollOverlay(-160.),
        "OVERLAY_SCROLL_DOWN_HOTKEY" => Action::ScrollOverlay(160.),
        "OVERLAY_OPACITY_DOWN_HOTKEY" => Action::OverlayOpacity(-0.1),
        "OVERLAY_OPACITY_UP_HOTKEY" => Action::OverlayOpacity(0.1),
        "OVERLAY_RESET_HOTKEY" => Action::ResetOverlay,
        "SCREEN_ASSIST_HOTKEY" => Action::AskShortcut,
        "IMPROVE_SOLUTION_HOTKEY" => Action::ImproveSolutionShortcut,
        "CLEAR_CHAT_HOTKEY" => Action::NewChatShortcut,
        "SETTINGS_HOTKEY" => Action::OpenPage(crate::model::Page::Settings),
        _ => return None,
    })
}

/// The normalized accelerator for a key press inside one of our windows, or `None`
/// when no Ctrl, Alt or Windows modifier is held (`attachLocalShortcuts`).
pub fn keystroke_accelerator(keystroke: &Keystroke) -> Option<String> {
    let m = &keystroke.modifiers;
    if !(m.control || m.alt || m.platform) {
        return None;
    }
    let mut parts = Vec::new();
    if m.platform {
        parts.push(if cfg!(target_os = "macos") { "cmd" } else { "super" });
    }
    if m.control {
        parts.push("ctrl");
    }
    if m.alt {
        parts.push("alt");
    }
    if m.shift {
        parts.push("shift");
    }
    let key = match keystroke.key.as_str() {
        // Shift turns a backslash into a pipe on common layouts.
        "|" => "\\",
        "+" => "=",
        "_" => "-",
        ")" => "0",
        k => k,
    }
    .to_string();
    let joined = parts.iter().map(|s| s.to_string()).chain(std::iter::once(key)).collect::<Vec<_>>().join("+");
    Some(normalize_shortcut(&joined, Platform::current()))
}

/// In-window shortcuts (`attachLocalShortcuts`): runs the matching action and reports
/// whether the key press was consumed.
/// With the cursor in a terminal of the workspace (`in_workspace`) the everyday Ctrl
/// combinations are its keys; the other shortcuts of the app stay as they are.
pub fn handle_local(store: &gpui_kit::Entity<crate::controller::Store>, keystroke: &Keystroke, in_workspace: bool, cx: &mut gpui_kit::App) -> bool {
    if commit_bird_core::config::env_os("COMMIT_BIRD_DEBUG").is_some() {
        eprintln!("local key {:?} mods ctrl={} alt={} shift={}", keystroke.key, keystroke.modifiers.control, keystroke.modifiers.alt, keystroke.modifiers.shift);
    }
    // The keys of a shortcut that is recorded in Settings.
    if in_workspace && store.read(cx).shortcuts_off() && store.update(cx, |s, cx| s.recorder_key(keystroke, cx)) {
        return true;
    }
    let Some(accelerator) = keystroke_accelerator(keystroke) else { return false };
    if belongs_to_terminal(&accelerator, in_workspace && store.read(cx).terminal_has_cursor()) {
        return false;
    }
    let settings = store.read(cx).state.settings.clone();
    let focus = store.read(cx).state.workbench.focus_hotkey.clone();
    let Some(action) = local_action(&accelerator, &settings, &focus) else { return false };
    crate::controller::Store::dispatch(store, action, cx);
    true
}

/// Whether a key press goes to the terminal that has the cursor instead of the app.
fn belongs_to_terminal(accelerator: &str, terminal_has_cursor: bool) -> bool {
    terminal_has_cursor && is_contextual(accelerator)
}

/// The action of a key press inside our windows. Meeting focus comes last: a shortcut of
/// the meeting assistant always wins.
fn local_action(accelerator: &str, settings: &std::collections::BTreeMap<String, String>, focus: &str) -> Option<Action> {
    let bindings = SHORTCUT_KEYS.iter().map(|k| (*k, settings.get(*k).map(String::as_str).unwrap_or("")));
    let key = match_binding(accelerator, bindings.chain([(crate::workbench::FOCUS_HOTKEY, focus)]))?;
    action_for(key).or_else(|| crate::workbench::hotkey_action(key))
}

/// Whether two stored shortcuts are the same keys: "Alt+Ctrl+Space" and "Ctrl+Alt+Space".
pub fn same_keys(a: &str, b: &str) -> bool {
    normalize_shortcut(a, Platform::current()) == normalize_shortcut(b, Platform::current())
}

/// The setting whose binding matches a key press.
pub fn match_binding<'a>(accelerator: &str, bindings: impl Iterator<Item = (&'a str, &'a str)>) -> Option<&'a str> {
    bindings
        .filter(|(_, value)| !value.trim().is_empty())
        .find(|(_, value)| normalize_shortcut(value, Platform::current()) == accelerator)
        .map(|(key, _)| key)
}

/// The recovery shortcut must stay global even when the overlay disappears.
pub fn register_contextually(key: &str, accelerator: &str) -> bool {
    key != "STEALTH_HOTKEY" && is_contextual(accelerator)
}

/// Primary-modifier combinations that other apps rely on for navigation and sending.
pub fn is_contextual(accelerator: &str) -> bool {
    let normalized = normalize_shortcut(accelerator, Platform::current());
    let parts: Vec<&str> = normalized.split('+').collect();
    let Some((key, mods)) = parts.split_last() else { return false };
    let primary = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
    let contextual = mods.contains(&primary) && mods.iter().all(|m| *m == primary || *m == "shift");
    contextual && matches!(*key, "enter" | "r" | "," | "left" | "right" | "up" | "down")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_ctrl_combinations_are_contextual() {
        for value in ["CommandOrControl+Enter", "CommandOrControl+R", "CommandOrControl+,", "CommandOrControl+Left", "CommandOrControl+Shift+Down"] {
            assert!(is_contextual(value), "{value}");
        }
        for value in ["CommandOrControl+Shift+\\", "CommandOrControl+\\", "Alt+Shift+Space", "Alt+Ctrl+Space", "Alt+Shift+S", "Alt+Shift+="] {
            assert!(!is_contextual(value), "{value}");
        }
    }

    #[test]
    fn the_focus_shortcut_works_in_our_windows_unless_the_meeting_assistant_has_it() {
        use crate::workbench::WorkbenchAction;
        let press = |text: &'static str| keystroke_accelerator(&Keystroke::parse(text).unwrap()).unwrap();
        let mut settings = std::collections::BTreeMap::from([("HOTKEY".to_string(), "CommandOrControl+Shift+\\".to_string())]);
        let focused = |action: Option<Action>| matches!(action, Some(Action::Workbench(WorkbenchAction::ToggleFocus)));
        assert!(focused(local_action(&press("alt-shift-m"), &settings, "Alt+Shift+M")));
        assert!(focused(local_action(&press("alt-shift-m"), &settings, "shift+ALT+m")));
        assert!(local_action(&press("alt-m"), &settings, "Alt+Shift+M").is_none());
        // Switched off.
        assert!(local_action(&press("alt-shift-m"), &settings, "").is_none());
        // The meeting assistant keeps its shortcut.
        settings.insert("HOTKEY".into(), "Alt+Shift+M".into());
        assert!(matches!(local_action(&press("alt-shift-m"), &settings, "Alt+Shift+M"), Some(Action::SessionHotkey)));
    }

    #[test]
    fn a_terminal_with_the_cursor_gets_the_everyday_keys_and_nothing_else() {
        for value in ["CommandOrControl+Enter", "CommandOrControl+R", "CommandOrControl+,", "CommandOrControl+Left", "CommandOrControl+Shift+Down"] {
            assert!(belongs_to_terminal(value, true), "{value}");
            assert!(!belongs_to_terminal(value, false), "{value}");
        }
        for value in ["CommandOrControl+Shift+\\", "CommandOrControl+\\", "Alt+Shift+Space", "Alt+Shift+S", "Alt+Shift+M"] {
            assert!(!belongs_to_terminal(value, true), "{value}");
        }
    }

    #[test]
    fn primary_modifier_matches_the_native_key_but_not_both() {
        assert_eq!(same_keys("CommandOrControl+K", "Cmd+K"), cfg!(target_os = "macos"));
        assert_eq!(same_keys("CommandOrControl+K", "Ctrl+K"), !cfg!(target_os = "macos"));
        assert!(!is_contextual("Cmd+Ctrl+R"));
        assert!(register_contextually("HOTKEY", "CommandOrControl+R"));
        assert!(!register_contextually("STEALTH_HOTKEY", "CommandOrControl+R"));
    }

    #[test]
    fn every_shortcut_has_an_action() {
        for key in SHORTCUT_KEYS {
            assert!(action_for(key).is_some(), "{key}");
        }
    }
}
