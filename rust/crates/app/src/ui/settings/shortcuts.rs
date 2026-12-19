//! "Shortcuts" and "Overlay shortcuts": a row per action, whose keys are recorded.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::model::AppState;
use crate::recorder::{Press, taken_by};
use crate::shortcuts::same_keys;
use crate::ui::kit;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::FOCUS_HOTKEY;

/// The shortcuts of a section by what they belong to, in the order they are read.
type Groups = &'static [(&'static str, &'static [(&'static str, &'static str)])];

pub const SHORTCUTS: Groups = &[
    ("Session", &[("HOTKEY", "Start or end session")]),
    ("Chat", &[("SCREEN_ASSIST_HOTKEY", "Ask about your screen or audio"), ("IMPROVE_SOLUTION_HOTKEY", "Improve solution (also in stealth)"), ("CLEAR_CHAT_HOTKEY", "Start a new chat")]),
    ("Screenshots", &[("SCREENSHOT_HOTKEY", "Region screenshot"), ("FULL_SCREENSHOT_HOTKEY", "Full screenshot")]),
    ("Window", &[("SETTINGS_HOTKEY", "Open settings"), ("STEALTH_HOTKEY", "Stealth mode on or off")]),
];

pub const OVERLAY_SHORTCUTS: Groups = &[
    ("Window", &[("OVERLAY_TOGGLE_HOTKEY", "Show or hide overlay"), ("OVERLAY_RESET_HOTKEY", "Center, reset opacity")]),
    ("Move", &[("OVERLAY_LEFT_HOTKEY", "Move left"), ("OVERLAY_RIGHT_HOTKEY", "Move right"), ("OVERLAY_UP_HOTKEY", "Move up"), ("OVERLAY_DOWN_HOTKEY", "Move down")]),
    ("Scroll", &[("OVERLAY_SCROLL_UP_HOTKEY", "Scroll reply up"), ("OVERLAY_SCROLL_DOWN_HOTKEY", "Scroll reply down")]),
    ("Opacity", &[("OVERLAY_OPACITY_DOWN_HOTKEY", "Decrease opacity"), ("OVERLAY_OPACITY_UP_HOTKEY", "Increase opacity")]),
];

/// A shortcut on the form.
pub struct Shortcut {
    pub key: &'static str,
    pub label: &'static str,
    /// As it is shown: "Ctrl+Shift+\".
    value: String,
    /// The saved value and the default, as they are stored.
    known: [String; 2],
}

impl Shortcut {
    /// All of them, with the one of Meeting focus, which is kept with the Board.
    pub(super) fn all(state: &AppState) -> Vec<Self> {
        let main = SHORTCUTS.iter().chain(OVERLAY_SHORTCUTS).flat_map(|(_, rows)| rows.iter()).map(|(key, label)| Self::new(key, label, state.setting(key), state.shortcut_defaults.get(*key).cloned().unwrap_or_default()));
        main.chain([Self::new(FOCUS_HOTKEY, "Meeting focus", state.workbench.focus_hotkey.clone(), copilot_core::workbench::settings::FOCUS_HOTKEY_DEFAULT.into())]).collect()
    }

    fn new(key: &'static str, label: &'static str, saved: String, default: String) -> Self {
        Self { key, label, value: shown(&saved), known: [saved, default] }
    }

    /// What is saved for it.
    pub(super) fn stored(&self) -> String {
        stored(&self.value, &self.known)
    }

    /// New keys. The ones of the saved shortcut or of the default are written as they were, so
    /// that they keep their stored form ("Alt+Ctrl+Space").
    fn set(&mut self, value: &str) {
        self.value = self.known.iter().find(|known| same_keys(known, value)).map(|known| shown(known)).unwrap_or_else(|| value.to_string());
    }

    fn is_default(&self) -> bool {
        self.value == shown(&self.known[1])
    }
}

/// The name of the key that "CommandOrControl" means on this PC.
const COMMAND_OR_CONTROL: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };

/// A stored shortcut as a person reads it: "Ctrl+K" for "CommandOrControl+K".
pub(super) fn shown(value: &str) -> String {
    let name = |part: &str| if matches!(part.trim().to_ascii_lowercase().as_str(), "commandorcontrol" | "cmdorctrl") { COMMAND_OR_CONTROL.to_string() } else { part.to_string() };
    value.split('+').map(name).collect::<Vec<_>>().join("+")
}

/// What is saved for a shown shortcut. One that reads like a `known` one, which is the saved
/// shortcut or the default, keeps its stored form: saving a form that nobody changed changes nothing.
pub(super) fn stored(typed: &str, known: &[String]) -> String {
    known.iter().find(|value| shown(value) == typed.trim()).cloned().unwrap_or_else(|| typed.to_string())
}

impl WorkspaceView {
    /// A key while a shortcut is recorded.
    pub(in crate::ui) fn shortcut_pressed(&mut self, key: &'static str, press: &Press, cx: &mut Context<Self>) {
        let f = &mut self.settings;
        f.missing = None;
        let shortcut = f.shortcuts.iter_mut().find(|s| s.key == key);
        match press {
            Press::Taken(value) => shortcut.into_iter().for_each(|s| s.set(value)),
            Press::Off => shortcut.into_iter().for_each(|s| s.set("")),
            Press::Missing(text) => f.missing = Some(text),
            Press::Stop => {}
        }
        cx.notify();
    }

    fn record_shortcut(&mut self, key: &'static str, cx: &mut Context<Self>) {
        self.settings.missing = None;
        self.store.update(cx, |store, cx| store.record_shortcut(key, cx));
    }

    pub(super) fn stop_recording(&mut self, cx: &mut Context<Self>) {
        self.settings.missing = None;
        self.store.update(cx, |store, cx| store.stop_recording(cx));
    }
}

/// What is wrong with the keys of a shortcut: another action of the app has them.
fn error(all: &[Shortcut], s: &Shortcut) -> Option<String> {
    taken_by(s.key, &s.value, all.iter().map(|s| (s.key, s.label, s.value.as_str()))).map(|other| format!("Already used by “{other}”."))
}

/// What the form shows, for the checks: the keys of each shortcut and what is wrong with them.
pub fn on_the_form(all: &[Shortcut]) -> serde_json::Value {
    all.iter().map(|s| (s.key.to_string(), serde_json::json!({ "keys": s.value, "error": error(all, s) }))).collect::<serde_json::Map<_, _>>().into()
}

/// The row of one shortcut. `label`: another name than the one in the messages.
pub(super) fn field(view: &WorkspaceView, key: &'static str, label: Option<&'static str>, cx: &App) -> Option<kit::ShortcutField> {
    let all = &view.settings.shortcuts;
    let s = all.iter().find(|s| s.key == key)?;
    let store = view.store.read(cx);
    let recording = store.recording() == Some(key);
    let act = |run: fn(&mut WorkspaceView, &'static str, &mut Context<WorkspaceView>)| {
        let view = view.view.clone();
        move |_: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |v, cx| run(v, key, cx));
        }
    };
    Some(
        kit::shortcut_field(SharedString::from(format!("shortcut-{key}")), label.unwrap_or(s.label), s.value.clone())
            .recording(recording)
            .missing(view.settings.missing)
            .error(error(all, s))
            .disabled(store.state.session_open())
            .probe(format!("shortcut:{key}"))
            .on_record(act(WorkspaceView::record_shortcut))
            .on_stop(act(|v, _, cx| v.stop_recording(cx)))
            .when(!s.is_default(), |field| {
                field.on_reset(act(|v, key, cx| {
                    for s in v.settings.shortcuts.iter_mut().filter(|s| s.key == key) {
                        s.value = shown(&s.known[1]);
                    }
                    cx.notify();
                }))
            }),
    )
}

/// The shortcuts of a section, a row each under the name of their group.
pub(super) fn section(view: &WorkspaceView, groups: Groups, cx: &App) -> Div {
    div().flex().flex_col().gap(px(24.)).children(groups.iter().map(|(name, rows)| {
        div().flex().flex_col().gap(px(8.)).child(kit::group_name(*name)).children(rows.iter().filter_map(|(key, _)| field(view, key, None, cx)))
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
        // Changed, turned off, or written in the old form.
        assert_eq!(stored("Alt+Shift+K", &known), "Alt+Shift+K");
        assert_eq!(stored("", &known), "");
        assert_eq!(stored("CommandOrControl+J", &known), "CommandOrControl+J");
        // Off, with a default: it stays off.
        assert_eq!(stored("", &[String::new(), default.clone()]), "");
    }

    #[test]
    fn recorded_keys_of_the_saved_shortcut_or_the_default_keep_their_stored_form() {
        let mut s = Shortcut::new("FULL_SCREENSHOT_HOTKEY", "Full screenshot", "CmdOrCtrl+Alt+P".into(), "Alt+Ctrl+Space".into());
        assert!(!s.is_default());
        for (recorded, kept, default) in [("Ctrl+Alt+Space", "Alt+Ctrl+Space", true), ("Ctrl+Alt+P", "CmdOrCtrl+Alt+P", false), ("Ctrl+Alt+Q", "Ctrl+Alt+Q", false), ("", "", false)] {
            s.set(recorded);
            assert_eq!((s.stored().as_str(), s.is_default()), (kept, default), "{recorded}");
        }
    }

    #[test]
    fn every_shortcut_of_the_app_has_one_row() {
        let rows: Vec<_> = SHORTCUTS.iter().chain(OVERLAY_SHORTCUTS).flat_map(|(_, rows)| rows.iter().map(|(key, _)| *key)).collect();
        assert_eq!(rows.len(), crate::shortcuts::SHORTCUT_KEYS.len());
        assert!(crate::shortcuts::SHORTCUT_KEYS.iter().all(|key| rows.contains(key)));
    }
}
