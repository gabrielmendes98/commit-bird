//! Recording a shortcut in Settings: the next keys become the shortcut instead of running one.
//!
//! While it records, the system-wide shortcuts are off, and the ones inside the window too
//! (`shortcuts::handle_local`). They come back on every way out: keys taken, Esc, the focus
//! gone, another page, a window that is closed or hidden, stealth, Meeting focus, a session, and
//! any action at all (`Store::dispatch`). What draws no picture any more is seen by the loop that
//! polls the shortcuts (`Store::follow_recording`).
use std::time::{Duration, Instant};

use commit_bird_platform::hotkeys::parse_accelerator;
use gpui_kit::{Context, Keystroke};

use crate::controller::{Store, StoreEvent};
use crate::model::{AppState, Page};
use crate::shortcuts::{SHORTCUT_KEYS, same_keys};
use crate::workbench::FOCUS_HOTKEY;

/// What a key press means while a shortcut is recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    /// A whole combination, as it is shown: "Ctrl+Shift+K".
    Taken(String),
    /// Backspace alone: no shortcut for this action.
    Off,
    /// Esc alone: as it was.
    Stop,
    /// Not enough for a shortcut, and what is missing. It goes on.
    Missing(&'static str),
}

/// The combination of a key press. GPUI names a key with Shift by the character it gives ("|")
/// and drops the Shift; a shortcut is stored with the key itself and Shift.
pub fn press(keystroke: &Keystroke) -> Press {
    let m = &keystroke.modifiers;
    let key = keystroke.key.as_str();
    if !m.modified() {
        match key {
            "escape" => return Press::Stop,
            "backspace" => return Press::Off,
            _ => {}
        }
    }
    if !(m.control || m.alt || m.platform) {
        return Press::Missing(if cfg!(target_os = "macos") { "Hold Ctrl, Option or Cmd with it." } else { "Hold Ctrl, Alt or Win with it." });
    }
    const SHIFTED: [(&str, &str); 21] = [
        ("~", "`"), ("!", "1"), ("@", "2"), ("#", "3"), ("$", "4"), ("%", "5"), ("^", "6"), ("&", "7"), ("*", "8"), ("(", "9"), (")", "0"),
        ("_", "-"), ("+", "="), ("{", "["), ("}", "]"), ("|", "\\"), (":", ";"), ("\"", "'"), ("<", ","), (">", "."), ("?", "/"),
    ];
    let plain = SHIFTED.iter().find(|(shifted, _)| *shifted == key).map(|(_, plain)| *plain);
    let name = match plain.unwrap_or(key) {
        "pageup" => "PageUp".to_string(),
        "pagedown" => "PageDown".to_string(),
        other => other.chars().take(1).flat_map(char::to_uppercase).chain(other.chars().skip(1)).collect(),
    };
    let held = [(m.control, "Ctrl"), (m.alt, "Alt"), (m.shift || plain.is_some(), "Shift"), (m.platform, if cfg!(target_os = "macos") { "Cmd" } else { "Super" })];
    let value = held.iter().filter(|(on, _)| *on).map(|(_, name)| *name).chain([name.as_str()]).collect::<Vec<_>>().join("+");
    if parse_accelerator(&value).is_ok() { Press::Taken(value) } else { Press::Missing("This key cannot be used.") }
}

/// A key that stays down repeats. That long after the last repeat it counts as released, when the
/// window did not hear of it.
const RELEASED: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub struct Recorder {
    /// The setting that waits for its keys.
    key: Option<&'static str>,
    /// The system-wide shortcuts are off. These were on.
    off: Option<Vec<&'static str>>,
    /// The keys that ended it may still be down: they must not run anything now.
    held: Option<(Keystroke, Instant)>,
    /// Meeting focus was already on when it started.
    focus: bool,
}

impl Recorder {
    /// Whether it has to end now, without a key of the person.
    fn over(&self, state: &AppState, window_shown: bool, now: Instant) -> bool {
        let moved = !window_shown || state.page != Page::Settings || state.stealth || state.session_open() || state.focus_active() != self.focus;
        moved || self.held.as_ref().is_some_and(|(_, at)| now.duration_since(*at) > RELEASED)
    }

    /// A key while the shortcuts are off. `None`: the press that ended it was released, and this
    /// is a new one.
    fn key(&mut self, keystroke: &Keystroke, now: Instant) -> Option<Option<(&'static str, Press)>> {
        let Some(key) = self.key else {
            let held = self.held.as_mut()?;
            return (held.0.key == keystroke.key).then(|| {
                held.1 = now;
                None
            });
        };
        let press = match press(keystroke) {
            // The way back out of stealth mode cannot be taken away.
            Press::Off if key == "STEALTH_HOTKEY" => Press::Missing("Stealth mode needs a shortcut."),
            press => press,
        };
        if !matches!(press, Press::Missing(_)) {
            self.key = None;
            self.held = Some((keystroke.clone(), now));
        }
        Some(Some((key, press)))
    }
}

impl Store {
    /// The setting that is being recorded.
    pub fn recording(&self) -> Option<&'static str> {
        self.recorder.key
    }

    pub fn shortcuts_off(&self) -> bool {
        self.recorder.off.is_some()
    }

    /// Starts to record a shortcut. Not while a session runs: its shortcuts must work.
    pub fn record_shortcut(&mut self, key: &'static str, cx: &mut Context<Self>) {
        if self.state.session_open() || self.state.stealth || self.state.page != Page::Settings {
            return;
        }
        let focus = self.state.focus_active();
        let off = self.recorder.off.take().unwrap_or_else(|| self.unregister_hotkeys());
        self.recorder = Recorder { key: Some(key), off: Some(off), held: None, focus };
        cx.notify();
    }

    /// Every way out: the shortcuts are on again.
    pub fn stop_recording(&mut self, cx: &mut Context<Self>) {
        let Some(before) = std::mem::take(&mut self.recorder).off else { return };
        if let Some(value) = self.register_hotkeys_again(&before) {
            self.notify_user(format!("Could not register hotkey {value}. Close any app using the same shortcut."), true, cx);
        }
        cx.notify();
    }

    /// A key in the workspace while the shortcuts are off. False: it is an ordinary press again.
    pub fn recorder_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        match self.recorder.key(keystroke, Instant::now()) {
            None => {
                self.stop_recording(cx);
                false
            }
            Some(None) => true,
            Some(Some((key, press))) => {
                cx.emit(StoreEvent::ShortcutPressed(key, press));
                cx.notify();
                true
            }
        }
    }

    /// A key went up in the workspace.
    pub fn keys_released(&mut self, cx: &mut Context<Self>) {
        if self.recorder.held.is_some() {
            self.stop_recording(cx);
        }
    }

    /// From the loop that polls the shortcuts. `window_shown`: the workspace is open and visible.
    pub fn follow_recording(&mut self, window_shown: bool, cx: &mut Context<Self>) {
        if self.shortcuts_off() && self.recorder.over(&self.state, window_shown, Instant::now()) {
            self.stop_recording(cx);
        }
    }

    /// Takes every system-wide shortcut away and says which ones there were.
    fn unregister_hotkeys(&mut self) -> Vec<&'static str> {
        let Some(s) = self.services.as_mut() else { return Vec::new() };
        s.contextual_registered = false;
        let Some(hotkeys) = s.hotkeys.as_mut() else { return Vec::new() };
        let on = SHORTCUT_KEYS.iter().copied().chain([FOCUS_HOTKEY]).filter(|key| hotkeys.accelerator(key).is_some()).collect();
        hotkeys.unregister_all();
        on
    }

    /// The saved shortcuts again, as at the start of the app. Gives the first one that worked
    /// `before` and that another app has taken since.
    fn register_hotkeys_again(&mut self, before: &[&'static str]) -> Option<String> {
        let mut failed = self.register_each_hotkey();
        if self.register_focus_hotkey().is_err() {
            failed.push((FOCUS_HOTKEY, self.state.workbench.focus_hotkey.clone()));
        }
        failed.into_iter().find(|(key, _)| before.contains(key)).map(|(_, value)| crate::ui::kit::shortcut_chip(&value))
    }
}

/// The action besides `key` that has the same keys, of all the shortcuts on the form.
pub fn taken_by<'a>(key: &str, value: &str, all: impl Iterator<Item = (&'a str, &'a str, &'a str)>) -> Option<&'a str> {
    let mut all = all.filter(|(other, _, taken)| *other != key && !taken.trim().is_empty() && same_keys(value, taken));
    (!value.trim().is_empty()).then(|| all.next().map(|(_, label, _)| label)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shots;
    use gpui_kit::Modifiers;

    fn stroke(held: &str, key: &str) -> Keystroke {
        let on = |name: &str| held.contains(name);
        Keystroke { modifiers: Modifiers { control: on("c"), alt: on("a"), shift: on("s"), platform: on("w"), function: false }, key: key.into(), key_char: None }
    }

    fn taken(held: &str, key: &str) -> String {
        match press(&stroke(held, key)) {
            Press::Taken(value) => value,
            other => panic!("{held} {key}: {other:?}"),
        }
    }

    #[test]
    fn a_whole_combination_is_taken_and_the_rest_waits() {
        assert_eq!([taken("cs", "k"), taken("c", "enter"), taken("as", "space"), taken("ca", "pageup"), taken("w", "f9"), taken("c", ",")], ["Ctrl+Shift+K", "Ctrl+Enter", "Alt+Shift+Space", "Ctrl+Alt+PageUp", if cfg!(target_os = "macos") { "Cmd+F9" } else { "Super+F9" }, "Ctrl+,"]);
        // With Shift, Windows gives the other character of the key and GPUI no Shift.
        assert_eq!([taken("c", "|"), taken("a", "+"), taken("a", "_"), taken("a", ")"), taken("ca", "?"), taken("as", "0")], ["Ctrl+Shift+\\", "Alt+Shift+=", "Alt+Shift+-", "Alt+Shift+0", "Ctrl+Alt+Shift+/", "Alt+Shift+0"]);
        assert_eq!([press(&stroke("", "escape")), press(&stroke("", "backspace"))], [Press::Stop, Press::Off]);
        assert_eq!(taken("c", "backspace"), "Ctrl+Backspace");
        for (held, key) in [("", "k"), ("s", "k"), ("", "enter"), ("", "f5"), ("c", "ç"), ("s", "escape")] {
            assert!(matches!(press(&stroke(held, key)), Press::Missing(_)), "{held} {key}");
        }
    }

    #[test]
    fn every_default_can_be_recorded_again_and_is_the_same_shortcut() {
        for (key, value) in shots::defaults().iter().filter(|(key, _)| key.ends_with("HOTKEY")) {
            let parts: Vec<String> = value.replace("CommandOrControl", if cfg!(target_os = "macos") { "w" } else { "Ctrl" }).split('+').map(str::to_lowercase).collect();
            let (name, held) = parts.split_last().unwrap();
            let held: String = held.iter().map(|part| part.chars().next().unwrap()).collect();
            assert!(same_keys(&taken(&held, name), value), "{key} {value}");
        }
    }

    fn settings() -> AppState {
        AppState { page: Page::Settings, ..shots::base_state() }
    }

    #[test]
    fn whatever_is_taken_can_be_saved_for_every_action() {
        // The names GPUI gives to the keys of Windows.
        let named = ["space", "backspace", "enter", "tab", "up", "down", "left", "right", "home", "end", "pageup", "pagedown", "insert", "delete", "escape", "back", "forward", "menu"];
        let signs = "`-=[]\\;',./~!@#$%^&*()_+{}|:\"<>?";
        let keys = named.iter().map(|key| key.to_string()).chain((1..=24).map(|n| format!("f{n}"))).chain(('a'..='z').chain('0'..='9').chain(signs.chars()).map(String::from));
        let none: commit_bird_core::Env = SHORTCUT_KEYS.iter().map(|key| (key.to_string(), String::new())).collect();
        let mut count = 0;
        for key in keys {
            for held in ["c", "a", "w", "cs", "as", "ws", "ca", "cas"] {
                let Press::Taken(value) = press(&stroke(held, &key)) else {
                    assert!(["back", "forward", "menu"].contains(&key.as_str()), "{held} {key} is not taken");
                    continue;
                };
                count += 1;
                let board = commit_bird_core::workbench::WorkbenchSettings { focus_hotkey: value.clone(), ..Default::default() };
                assert_eq!(board.validate(&none).map(|s| s.focus_hotkey), Ok(value.clone()), "{held} {key}");
                assert!(parse_accelerator(&value).is_ok(), "{value}");
            }
        }
        assert!(count > 700, "{count}");
    }

    fn recorder(key: &'static str) -> Recorder {
        Recorder { key: Some(key), off: Some(Vec::new()), held: None, focus: false }
    }

    #[test]
    fn the_keys_that_ended_it_run_nothing_until_they_are_up() {
        let (mut r, now) = (recorder("HOTKEY"), Instant::now());
        assert_eq!(r.key(&stroke("", "k"), now), Some(Some(("HOTKEY", Press::Missing(if cfg!(target_os = "macos") { "Hold Ctrl, Option or Cmd with it." } else { "Hold Ctrl, Alt or Win with it." })))));
        assert_eq!(r.key(&stroke("c", "r"), now), Some(Some(("HOTKEY", Press::Taken("Ctrl+R".into())))));
        assert!(r.key.is_none() && r.off.is_some());
        // The same key repeats while it is down, then another one is pressed.
        assert_eq!(r.key(&stroke("c", "r"), now + RELEASED), Some(None));
        let state = settings();
        assert!(!r.over(&state, true, now + RELEASED * 2) && r.over(&state, true, now + RELEASED * 3));
        assert_eq!(r.key(&stroke("", "tab"), now), None);
    }

    #[test]
    fn stealth_mode_keeps_a_shortcut() {
        let mut r = recorder("STEALTH_HOTKEY");
        assert!(matches!(r.key(&stroke("", "backspace"), Instant::now()), Some(Some((_, Press::Missing(_))))) && r.key.is_some());
        let mut r = recorder("HOTKEY");
        assert_eq!(r.key(&stroke("", "backspace"), Instant::now()), Some(Some(("HOTKEY", Press::Off))));
    }

    #[test]
    fn it_ends_by_itself_when_the_window_the_page_or_the_meeting_changes() {
        let now = Instant::now();
        let over = |change: fn(&mut AppState)| {
            let mut state = settings();
            change(&mut state);
            recorder("HOTKEY").over(&state, true, now)
        };
        assert!(!over(|_| {}));
        assert!(recorder("HOTKEY").over(&settings(), false, now), "the window is closed or hidden");
        assert!(over(|s| s.page = Page::Meeting) && over(|s| s.stealth = true) && over(|s| s.listening = true));
        assert!(over(|s| s.session_started_at = Some(Instant::now())) && over(|s| s.workbench.focus = true));
    }

    #[test]
    fn the_other_action_with_the_same_keys_is_named() {
        let all = [("HOTKEY", "Start", "CommandOrControl+Shift+\\"), ("FULL", "Full screenshot", "Alt+Ctrl+Space"), ("OFF", "Nothing", "")];
        let by = |key: &str, value: &str| taken_by(key, value, all.into_iter());
        assert_eq!([by("SETTINGS", "Ctrl+Alt+Space"), by("SETTINGS", "CommandOrControl+Shift+\\")], [Some("Full screenshot"), Some("Start")]);
        assert_eq!([by("HOTKEY", "Ctrl+Shift+\\"), by("SETTINGS", "Ctrl+K"), by("SETTINGS", "")], [None, None, None]);
    }
}
