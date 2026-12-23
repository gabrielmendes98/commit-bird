//! Global shortcuts: the replacement for Electron `globalShortcut`.
//!
//! [`parse_accelerator`] understands Electron accelerator strings as stored in settings
//! (`src/settings-config.ts`), e.g. `CommandOrControl+Shift+\`, `Alt+Shift+Space`,
//! `Alt+Shift+=`, `CommandOrControl+Left`. Parsing is case-insensitive and accepts every alias
//! `normalizeShortcut` knows (`CmdOrCtrl`, `Command`, `Option`, `Control`, `Return`, `Esc`,
//! `Backslash`, `Comma`). On Windows `CommandOrControl` is Ctrl and `Command`/`Super`/`Meta` is
//! the Windows key. On macOS, `CommandOrControl` and `Command` are Command.
//!
//! [`Hotkeys`] wraps `global_hotkey::GlobalHotKeyManager`. On Windows that manager owns a hidden
//! window and uses `RegisterHotKey`, which is thread-affine: create the `Hotkeys`, register,
//! unregister and poll on the thread that runs the Win32 message loop (GPUI's main thread).
//! On macOS the manager uses Carbon global hot key registration and the AppKit event loop.
//! `Hotkeys` is deliberately `!Send` on both systems.

use global_hotkey::hotkey::{Code, HotKey, Modifiers};

/// Whether a registered shortcut went down or came back up. Electron fired its handler on
/// [`Pressed::Down`] only; [`Hotkeys::poll`] reports both so push-to-talk style uses stay possible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Down,
    Up,
}

/// Parse an Electron accelerator into a [`HotKey`].
///
/// The last `+`-separated token is the key and every token before it a modifier, as in
/// `normalizeShortcut` (`src/settings-config.ts`). Errors name the accelerator and the problem.
pub fn parse_accelerator(accelerator: &str) -> Result<HotKey, String> {
    let invalid = |reason: &str| format!("Invalid shortcut \"{accelerator}\": {reason}");
    let trimmed = accelerator.trim();
    if trimmed.is_empty() {
        return Err("Invalid shortcut: it is empty.".into());
    }
    let tokens: Vec<&str> = trimmed.split('+').map(str::trim).collect();
    if tokens.iter().any(|token| token.is_empty()) {
        return Err(invalid("a key name is missing around \"+\" (write Plus for the + key)."));
    }
    let (key_token, modifier_tokens) = tokens.split_last().expect("split always yields a token");
    let mut mods = Modifiers::empty();
    for token in modifier_tokens {
        let lower = token.to_ascii_lowercase();
        let modifier = match lower.as_str() {
            "commandorcontrol" | "cmdorctrl" => global_hotkey::hotkey::CMD_OR_CTRL,
            "command" | "cmd" | "super" | "meta" => Modifiers::META,
            "control" | "ctrl" => Modifiers::CONTROL,
            "alt" | "option" => Modifiers::ALT,
            "shift" => Modifiers::SHIFT,
            "altgr" => return Err(invalid("AltGr is not supported; use Ctrl+Alt.")),
            _ if key_code(&lower).is_some() => {
                return Err(invalid(&format!(
                    "\"{token}\" is a key, not a modifier; a shortcut has exactly one key, last."
                )));
            }
            _ => return Err(invalid(&format!("unknown modifier \"{token}\"."))),
        };
        mods |= modifier;
    }
    let lower = key_token.to_ascii_lowercase();
    let Some((code, shifted)) = key_code(&lower) else {
        if is_modifier(&lower) {
            return Err(invalid("it has no key, only modifiers."));
        }
        return Err(invalid(&format!("unknown key \"{key_token}\".")));
    };
    if shifted {
        mods |= Modifiers::SHIFT;
    }
    Ok(HotKey::new(Some(mods), code))
}

fn is_modifier(token: &str) -> bool {
    matches!(
        token,
        "commandorcontrol"
            | "cmdorctrl"
            | "command"
            | "cmd"
            | "super"
            | "meta"
            | "control"
            | "ctrl"
            | "alt"
            | "option"
            | "shift"
            | "altgr"
    )
}

/// Key token (lowercase) to a physical key and whether Electron adds Shift for it (`Plus`, `!`,
/// `?`, ...). Punctuation maps to the US layout key like Chromium's `KeyboardCodeFromCharCode`.
fn key_code(token: &str) -> Option<(Code, bool)> {
    let mut chars = token.chars();
    if let (Some(c), None) = (chars.next(), chars.clone().next()) {
        return char_code(c);
    }
    if let Some(n) = token.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        return function_key(n).map(|code| (code, false));
    }
    if let Some(n) = token.strip_prefix("num").and_then(|n| n.parse::<u8>().ok()) {
        return numpad_digit(n).map(|code| (code, false));
    }
    let code = match token {
        "plus" => return Some((Code::Equal, true)),
        "space" => Code::Space,
        "tab" => Code::Tab,
        "capslock" => Code::CapsLock,
        "numlock" => Code::NumLock,
        "scrolllock" => Code::ScrollLock,
        "backspace" => Code::Backspace,
        "delete" => Code::Delete,
        "insert" => Code::Insert,
        "return" | "enter" => Code::Enter,
        "up" => Code::ArrowUp,
        "down" => Code::ArrowDown,
        "left" => Code::ArrowLeft,
        "right" => Code::ArrowRight,
        "home" => Code::Home,
        "end" => Code::End,
        "pageup" => Code::PageUp,
        "pagedown" => Code::PageDown,
        "escape" | "esc" => Code::Escape,
        "backslash" => Code::Backslash,
        "comma" => Code::Comma,
        "volumeup" => Code::AudioVolumeUp,
        "volumedown" => Code::AudioVolumeDown,
        "volumemute" => Code::AudioVolumeMute,
        "medianexttrack" => Code::MediaTrackNext,
        "mediaprevioustrack" => Code::MediaTrackPrevious,
        "mediastop" => Code::MediaStop,
        "mediaplaypause" => Code::MediaPlayPause,
        "printscreen" => Code::PrintScreen,
        "numdec" => Code::NumpadDecimal,
        "numadd" => Code::NumpadAdd,
        "numsub" => Code::NumpadSubtract,
        "nummult" => Code::NumpadMultiply,
        "numdiv" => Code::NumpadDivide,
        _ => return None,
    };
    Some((code, false))
}

fn char_code(c: char) -> Option<(Code, bool)> {
    const LETTERS: [Code; 26] = [
        Code::KeyA,
        Code::KeyB,
        Code::KeyC,
        Code::KeyD,
        Code::KeyE,
        Code::KeyF,
        Code::KeyG,
        Code::KeyH,
        Code::KeyI,
        Code::KeyJ,
        Code::KeyK,
        Code::KeyL,
        Code::KeyM,
        Code::KeyN,
        Code::KeyO,
        Code::KeyP,
        Code::KeyQ,
        Code::KeyR,
        Code::KeyS,
        Code::KeyT,
        Code::KeyU,
        Code::KeyV,
        Code::KeyW,
        Code::KeyX,
        Code::KeyY,
        Code::KeyZ,
    ];
    const DIGITS: [Code; 10] = [
        Code::Digit0,
        Code::Digit1,
        Code::Digit2,
        Code::Digit3,
        Code::Digit4,
        Code::Digit5,
        Code::Digit6,
        Code::Digit7,
        Code::Digit8,
        Code::Digit9,
    ];
    let plain = |code| Some((code, false));
    let shifted = |code| Some((code, true));
    match c {
        'a'..='z' => plain(LETTERS[(c as u8 - b'a') as usize]),
        '0'..='9' => plain(DIGITS[(c as u8 - b'0') as usize]),
        '\\' => plain(Code::Backslash),
        ',' => plain(Code::Comma),
        '=' => plain(Code::Equal),
        '-' => plain(Code::Minus),
        '.' => plain(Code::Period),
        '/' => plain(Code::Slash),
        ';' => plain(Code::Semicolon),
        '\'' => plain(Code::Quote),
        '[' => plain(Code::BracketLeft),
        ']' => plain(Code::BracketRight),
        '`' => plain(Code::Backquote),
        ')' => shifted(Code::Digit0),
        '!' => shifted(Code::Digit1),
        '@' => shifted(Code::Digit2),
        '#' => shifted(Code::Digit3),
        '$' => shifted(Code::Digit4),
        '%' => shifted(Code::Digit5),
        '^' => shifted(Code::Digit6),
        '&' => shifted(Code::Digit7),
        '*' => shifted(Code::Digit8),
        '(' => shifted(Code::Digit9),
        ':' => shifted(Code::Semicolon),
        '<' => shifted(Code::Comma),
        '_' => shifted(Code::Minus),
        '>' => shifted(Code::Period),
        '?' => shifted(Code::Slash),
        '~' => shifted(Code::Backquote),
        '{' => shifted(Code::BracketLeft),
        '|' => shifted(Code::Backslash),
        '}' => shifted(Code::BracketRight),
        '"' => shifted(Code::Quote),
        _ => None,
    }
}

fn function_key(n: u8) -> Option<Code> {
    const KEYS: [Code; 24] = [
        Code::F1,
        Code::F2,
        Code::F3,
        Code::F4,
        Code::F5,
        Code::F6,
        Code::F7,
        Code::F8,
        Code::F9,
        Code::F10,
        Code::F11,
        Code::F12,
        Code::F13,
        Code::F14,
        Code::F15,
        Code::F16,
        Code::F17,
        Code::F18,
        Code::F19,
        Code::F20,
        Code::F21,
        Code::F22,
        Code::F23,
        Code::F24,
    ];
    KEYS.get(usize::from(n).checked_sub(1)?).copied()
}

fn numpad_digit(n: u8) -> Option<Code> {
    const KEYS: [Code; 10] = [
        Code::Numpad0,
        Code::Numpad1,
        Code::Numpad2,
        Code::Numpad3,
        Code::Numpad4,
        Code::Numpad5,
        Code::Numpad6,
        Code::Numpad7,
        Code::Numpad8,
        Code::Numpad9,
    ];
    KEYS.get(usize::from(n)).copied()
}

/// Error for a shortcut the OS refused, worded like `registerHotkey` in `src/main.ts:991`.
/// (When saving settings the original said `Cannot register {accelerator}. Choose a different
/// shortcut.` instead; the app picks the wording for its context.)
pub fn register_error(accelerator: &str) -> String {
    format!("Could not register hotkey {accelerator}. Close any app using the same shortcut.")
}

/// Named global shortcuts. Create one per process, on the main (message-loop) thread.
///
/// Events arrive through `global_hotkey`'s process-wide `GlobalHotKeyEvent::receiver()`; only
/// [`Hotkeys::poll`] may drain it (do not install `GlobalHotKeyEvent::set_event_handler` or read
/// the receiver elsewhere, or events are lost). Events are produced while the thread's message
/// loop dispatches events, so call `poll` from that thread, e.g. on a short UI timer.
pub struct Hotkeys {
    #[cfg(any(windows, target_os = "macos"))]
    manager: global_hotkey::GlobalHotKeyManager,
    registered: Vec<(String, String, HotKey)>,
    _not_send: std::marker::PhantomData<*const ()>,
}

impl Hotkeys {
    /// Register the OS event handler on the calling thread.
    pub fn new() -> Result<Self, String> {
        #[cfg(any(windows, target_os = "macos"))]
        {
            let manager = global_hotkey::GlobalHotKeyManager::new()
                .map_err(|e| format!("Could not set up global shortcuts: {e}"))?;
            Ok(Self { manager, registered: Vec::new(), _not_send: std::marker::PhantomData })
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            Err(crate::not_supported("Global shortcuts"))
        }
    }

    /// Register `accelerator` under `name`, replacing any shortcut `name` already had. Fails when
    /// the accelerator does not parse, another name of this app holds it, or the OS refuses it
    /// (another app owns it); on failure `name` keeps its previous shortcut.
    pub fn register(&mut self, name: &str, accelerator: &str) -> Result<(), String> {
        let hotkey = parse_accelerator(accelerator)?;
        if self.registered.iter().any(|(n, _, h)| n != name && h.id() == hotkey.id()) {
            return Err(register_error(accelerator));
        }
        let previous = self.registered.iter().position(|(n, _, _)| n == name);
        if let Some(index) = previous {
            let (_, _, old) = self.registered[index];
            if old.id() != hotkey.id() {
                self.os_register(hotkey).map_err(|_| register_error(accelerator))?;
                self.os_unregister(old);
            }
            self.registered[index] = (name.to_string(), accelerator.to_string(), hotkey);
            return Ok(());
        }
        self.os_register(hotkey).map_err(|_| register_error(accelerator))?;
        self.registered.push((name.to_string(), accelerator.to_string(), hotkey));
        Ok(())
    }

    /// Remove `name`'s shortcut, if any.
    pub fn unregister(&mut self, name: &str) {
        if let Some(index) = self.registered.iter().position(|(n, _, _)| n == name) {
            let (_, _, hotkey) = self.registered.remove(index);
            self.os_unregister(hotkey);
        }
    }

    /// Remove every shortcut (`globalShortcut.unregisterAll()`).
    pub fn unregister_all(&mut self) {
        for (_, _, hotkey) in std::mem::take(&mut self.registered) {
            self.os_unregister(hotkey);
        }
    }

    /// The accelerator currently registered under `name`.
    pub fn accelerator(&self, name: &str) -> Option<&str> {
        self.registered.iter().find(|(n, _, _)| n == name).map(|(_, a, _)| a.as_str())
    }

    /// Shortcut events since the last poll, oldest first, as `(name, Down|Up)`. Events for
    /// shortcuts that are no longer registered are dropped.
    pub fn poll(&mut self) -> Vec<(String, Pressed)> {
        #[cfg(any(windows, target_os = "macos"))]
        {
            let mut events = Vec::new();
            while let Ok(event) = global_hotkey::GlobalHotKeyEvent::receiver().try_recv() {
                let Some((name, _, _)) = self.registered.iter().find(|(_, _, h)| h.id() == event.id()) else {
                    continue;
                };
                let state = match event.state() {
                    global_hotkey::HotKeyState::Pressed => Pressed::Down,
                    global_hotkey::HotKeyState::Released => Pressed::Up,
                };
                events.push((name.clone(), state));
            }
            events
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            Vec::new()
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn os_register(&self, hotkey: HotKey) -> Result<(), String> {
        self.manager.register(hotkey).map_err(|e| {
            #[cfg(target_os = "macos")]
            {
                // The macOS backend records media keys before starting their event tap. An
                // unsuccessful tap (e.g. denied permission) must not leave a ghost registration
                // that prevents retry. This only unregisters keys owned by this manager.
                let _ = self.manager.unregister(hotkey);
                eprintln!("Could not register macOS shortcut: {e}");
            }
            e.to_string()
        })
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn os_register(&self, _hotkey: HotKey) -> Result<(), String> {
        Err(crate::not_supported("Global shortcuts"))
    }

    fn os_unregister(&self, _hotkey: HotKey) {
        #[cfg(any(windows, target_os = "macos"))]
        let _ = self.manager.unregister(_hotkey);
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.unregister_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every shortcut default in `src/settings-config.ts` (`settingDefaults` and
    /// `legacyShortcutDefaults`).
    const DEFAULTS: &[&str] = &[
        "CommandOrControl+Shift+\\",
        "Alt+Shift+Space",
        "Alt+Ctrl+Space",
        "Alt+Shift+S",
        "CommandOrControl+\\",
        "CommandOrControl+Left",
        "CommandOrControl+Right",
        "CommandOrControl+Up",
        "CommandOrControl+Down",
        "CommandOrControl+Shift+Up",
        "CommandOrControl+Shift+Down",
        "Alt+Shift+-",
        "Alt+Shift+=",
        "Alt+Shift+0",
        "CommandOrControl+Enter",
        "CommandOrControl+R",
        "CommandOrControl+,",
        // legacyShortcutDefaults
        "Alt+Space",
        "Alt+Shift+B",
        "Alt+Shift+Left",
        "Alt+Shift+Right",
        "Alt+Shift+Up",
        "Alt+Shift+Down",
        "Alt+Control+Up",
        "Alt+Control+Down",
        "CommandOrControl+Shift+Enter",
        "Alt+Shift+Backspace",
    ];

    fn hk(mods: Modifiers, code: Code) -> HotKey {
        HotKey::new(Some(mods), code)
    }

    #[test]
    fn every_default_shortcut_parses() {
        for accelerator in DEFAULTS {
            parse_accelerator(accelerator).unwrap_or_else(|e| panic!("{accelerator}: {e}"));
        }
    }

    #[test]
    fn default_shortcuts_are_distinct() {
        let mut ids: Vec<u32> = DEFAULTS[..17].iter().map(|a| parse_accelerator(a).unwrap().id()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 17);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn defaults_map_to_windows_keys() {
        let ctrl = Modifiers::CONTROL;
        let shift = Modifiers::SHIFT;
        let alt = Modifiers::ALT;
        let cases = [
            ("CommandOrControl+Shift+\\", hk(ctrl | shift, Code::Backslash)),
            ("Alt+Shift+Space", hk(alt | shift, Code::Space)),
            ("Alt+Ctrl+Space", hk(alt | ctrl, Code::Space)),
            ("CommandOrControl+,", hk(ctrl, Code::Comma)),
            ("Alt+Shift+=", hk(alt | shift, Code::Equal)),
            ("Alt+Shift+-", hk(alt | shift, Code::Minus)),
            ("CommandOrControl+Left", hk(ctrl, Code::ArrowLeft)),
            ("CommandOrControl+Enter", hk(ctrl, Code::Enter)),
            ("Alt+Shift+0", hk(alt | shift, Code::Digit0)),
            ("CommandOrControl+R", hk(ctrl, Code::KeyR)),
            ("Alt+Shift+Backspace", hk(alt | shift, Code::Backspace)),
        ];
        for (accelerator, expected) in cases {
            assert_eq!(parse_accelerator(accelerator).unwrap(), expected, "{accelerator}");
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn aliases_and_case_are_accepted() {
        let ctrl_shift_backslash = hk(Modifiers::CONTROL | Modifiers::SHIFT, Code::Backslash);
        for accelerator in [
            "cmdorctrl+shift+\\",
            "CmdOrCtrl+Shift+Backslash",
            "Control+Shift+\\",
            "ctrl + shift + \\",
            "Shift+Ctrl+backslash",
        ] {
            assert_eq!(parse_accelerator(accelerator).unwrap(), ctrl_shift_backslash, "{accelerator}");
        }
        assert_eq!(parse_accelerator("Option+Return").unwrap(), hk(Modifiers::ALT, Code::Enter));
        assert_eq!(parse_accelerator("Ctrl+Esc").unwrap(), hk(Modifiers::CONTROL, Code::Escape));
        assert_eq!(parse_accelerator("Ctrl+Comma").unwrap(), hk(Modifiers::CONTROL, Code::Comma));
        assert_eq!(parse_accelerator("Super+K").unwrap(), hk(Modifiers::META, Code::KeyK));
        assert_eq!(parse_accelerator("Command+K").unwrap(), hk(Modifiers::META, Code::KeyK));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn command_or_control_means_command_on_macos() {
        let command_shift_backslash = hk(Modifiers::META | Modifiers::SHIFT, Code::Backslash);
        for accelerator in ["CommandOrControl+Shift+\\", "cmdorctrl+shift+Backslash", "Command+Shift+\\", "Shift+Cmd+backslash"] {
            assert_eq!(parse_accelerator(accelerator).unwrap(), command_shift_backslash, "{accelerator}");
        }
        assert_eq!(parse_accelerator("Control+Shift+\\").unwrap(), hk(Modifiers::CONTROL | Modifiers::SHIFT, Code::Backslash));
        assert_eq!(parse_accelerator("Option+Return").unwrap(), hk(Modifiers::ALT, Code::Enter));
    }

    #[test]
    fn named_and_shifted_keys() {
        let ctrl = Modifiers::CONTROL;
        let shift = Modifiers::SHIFT;
        assert_eq!(parse_accelerator("Control+F11").unwrap(), hk(ctrl, Code::F11));
        assert_eq!(parse_accelerator("Control+Shift+F24").unwrap(), hk(ctrl | shift, Code::F24));
        assert_eq!(parse_accelerator("F5").unwrap(), hk(Modifiers::empty(), Code::F5));
        assert_eq!(parse_accelerator("Control+Plus").unwrap(), hk(ctrl | shift, Code::Equal));
        assert_eq!(parse_accelerator("Control+?").unwrap(), hk(ctrl | shift, Code::Slash));
        assert_eq!(parse_accelerator("Control+num7").unwrap(), hk(ctrl, Code::Numpad7));
        assert_eq!(parse_accelerator("Control+numadd").unwrap(), hk(ctrl, Code::NumpadAdd));
        assert_eq!(parse_accelerator("Control+PageDown").unwrap(), hk(ctrl, Code::PageDown));
        assert_eq!(parse_accelerator("Control+9").unwrap(), hk(ctrl, Code::Digit9));
        assert_eq!(parse_accelerator("Control+MediaPlayPause").unwrap(), hk(ctrl, Code::MediaPlayPause));
    }

    #[test]
    fn bad_strings_give_clear_errors() {
        assert_eq!(parse_accelerator("").unwrap_err(), "Invalid shortcut: it is empty.");
        assert_eq!(parse_accelerator("   ").unwrap_err(), "Invalid shortcut: it is empty.");
        assert_eq!(
            parse_accelerator("Ctrl+Shift").unwrap_err(),
            "Invalid shortcut \"Ctrl+Shift\": it has no key, only modifiers."
        );
        assert_eq!(
            parse_accelerator("Ctrl+Banana").unwrap_err(),
            "Invalid shortcut \"Ctrl+Banana\": unknown key \"Banana\"."
        );
        assert_eq!(
            parse_accelerator("Hyper+K").unwrap_err(),
            "Invalid shortcut \"Hyper+K\": unknown modifier \"Hyper\"."
        );
        assert_eq!(
            parse_accelerator("Ctrl+A+B").unwrap_err(),
            "Invalid shortcut \"Ctrl+A+B\": \"A\" is a key, not a modifier; a shortcut has exactly one key, last."
        );
        assert_eq!(
            parse_accelerator("Ctrl++").unwrap_err(),
            "Invalid shortcut \"Ctrl++\": a key name is missing around \"+\" (write Plus for the + key)."
        );
        assert_eq!(
            parse_accelerator("AltGr+K").unwrap_err(),
            "Invalid shortcut \"AltGr+K\": AltGr is not supported; use Ctrl+Alt."
        );
        assert!(parse_accelerator("Ctrl+F25").unwrap_err().contains("unknown key \"F25\""));
        assert!(parse_accelerator("Ctrl+F0").unwrap_err().contains("unknown key \"F0\""));
        assert!(parse_accelerator("Ctrl+num10").unwrap_err().contains("unknown key \"num10\""));
        assert!(parse_accelerator("Ctrl+é").unwrap_err().contains("unknown key \"é\""));
    }

    #[test]
    fn register_error_matches_original_wording() {
        assert_eq!(
            register_error("Alt+Shift+Space"),
            "Could not register hotkey Alt+Shift+Space. Close any app using the same shortcut."
        );
    }
}
