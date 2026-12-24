//! Where a key goes while a terminal has the keyboard, and what a paste becomes.
use commit_bird_term::{Key, Modifiers};
use gpui_kit::Keystroke;

/// A key that belongs to the tabs around the terminal, not to the program in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabKey {
    /// Ctrl+Shift+T
    New,
    /// Ctrl+Shift+W
    Close,
    /// Ctrl+Page Up
    Previous,
    /// Ctrl+Page Down
    Next,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Route {
    /// The program gets it as a key.
    Key(Key, Modifiers),
    /// Windows makes a character of it, which comes as text. The press itself must go on, or no
    /// character follows.
    Text,
    Copy,
    Paste,
    /// Pages of the scrollback, up is positive.
    Scroll(i32),
    Tab(TabKey),
    /// Not for a terminal.
    Pass,
}

/// `typed`: the system says that this press gives a character (AltGr, a dead key).
/// `selected`: there is a selection to copy.
pub(super) fn route(press: &Keystroke, typed: bool, selected: bool) -> Route {
    let held = press.modifiers;
    // macOS uses Command for clipboard and tab actions. Ctrl+C and Ctrl+V
    // remain available to the terminal even while text is selected.
    #[cfg(target_os = "macos")]
    if held.platform && !held.function && !held.control && !held.alt && !held.shift {
        return match press.key.as_str() {
            "c" => Route::Copy,
            "v" => Route::Paste,
            "t" => Route::Tab(TabKey::New),
            "w" => Route::Tab(TabKey::Close),
            _ => Route::Pass,
        };
    }
    if held.platform || held.function {
        return Route::Pass;
    }
    // AltGr arrives as Ctrl and Alt, so this comes before every combination.
    if typed {
        return Route::Text;
    }
    let modifiers = Modifiers { shift: held.shift, alt: held.alt, ctrl: held.control };
    match (held.control, held.alt, held.shift, press.key.as_str()) {
        (true, false, true, "c") => return Route::Copy,
        (true, false, true, "v") => return Route::Paste,
        (true, false, true, "t") => return Route::Tab(TabKey::New),
        (true, false, true, "w") => return Route::Tab(TabKey::Close),
        (true, false, false, "c") if selected && !cfg!(target_os = "macos") => return Route::Copy,
        (true, false, false, "pageup") => return Route::Tab(TabKey::Previous),
        (true, false, false, "pagedown") => return Route::Tab(TabKey::Next),
        (false, false, true, "pageup") => return Route::Scroll(1),
        (false, false, true, "pagedown") => return Route::Scroll(-1),
        _ => {}
    }
    let key = match press.key.as_str() {
        "enter" => Key::Enter,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "escape" => Key::Escape,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "insert" => Key::Insert,
        "delete" => Key::Delete,
        "space" if held.control || held.alt => Key::Char(' '),
        "space" => return Route::Text,
        name => {
            let mut letters = name.chars();
            match (letters.next(), letters.next()) {
                (Some(letter), None) if held.control || held.alt => Key::Char(letter),
                (Some(_), None) => return Route::Text,
                (Some('f'), Some(_)) => match name[1..].parse() {
                    Ok(number) => Key::F(number),
                    Err(_) => return Route::Pass,
                },
                _ => return Route::Pass,
            }
        }
    };
    Route::Key(key, modifiers)
}

/// What to do with a text from the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Pasting {
    Nothing,
    Now(String),
    /// Several lines: a shell runs each of them but the last at once, so the person is asked.
    /// Also when the program wants pastes marked, because the console of Windows 10 takes the
    /// marks out.
    Ask(String, usize),
}

/// The new line at the end of one copied line is not part of it, so it does not run by itself.
pub(super) fn pasting(text: &str) -> Pasting {
    let body = text.trim_end_matches(['\r', '\n']);
    if body.is_empty() {
        return Pasting::Nothing;
    }
    match body.replace("\r\n", "\n").split(['\r', '\n']).count() {
        1 => Pasting::Now(body.into()),
        lines => Pasting::Ask(body.into(), lines),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to(press: &'static str) -> Route {
        route(&Keystroke::parse(press).ok().unwrap(), false, false)
    }
    fn key(key: Key, held: &str) -> Route {
        Route::Key(key, Modifiers { shift: held.contains('s'), alt: held.contains('a'), ctrl: held.contains('c') })
    }

    #[test]
    fn typed_text_comes_as_text() {
        for press in ["a", "shift-a", "1", "space", "shift-space", "[", "ç"] {
            assert_eq!(to(press), Route::Text, "{press}");
        }
        // AltGr+Q, and a dead key.
        assert_eq!(route(&Keystroke::parse("ctrl-alt-q").ok().unwrap(), true, true), Route::Text);
        assert_eq!(route(&Keystroke::parse("ctrl-alt-c").ok().unwrap(), true, true), Route::Text);
        assert_eq!(route(&Keystroke::parse("^").ok().unwrap(), true, false), Route::Text);
    }

    #[test]
    fn the_program_gets_every_other_key() {
        for (press, wanted) in [
            ("ctrl-c", key(Key::Char('c'), "c")),
            ("ctrl-r", key(Key::Char('r'), "c")),
            ("ctrl-v", key(Key::Char('v'), "c")),
            ("ctrl-enter", key(Key::Enter, "c")),
            ("ctrl-left", key(Key::Left, "c")),
            ("ctrl-shift-right", key(Key::Right, "cs")),
            ("ctrl-space", key(Key::Char(' '), "c")),
            ("alt-b", key(Key::Char('b'), "a")),
            ("ctrl-alt-q", key(Key::Char('q'), "ca")),
            ("ctrl-shift-k", key(Key::Char('k'), "cs")),
            ("tab", key(Key::Tab, "")),
            ("shift-tab", key(Key::Tab, "s")),
            ("escape", key(Key::Escape, "")),
            ("enter", key(Key::Enter, "")),
            ("backspace", key(Key::Backspace, "")),
            ("pageup", key(Key::PageUp, "")),
            ("delete", key(Key::Delete, "")),
            ("f1", key(Key::F(1), "")),
            ("f12", key(Key::F(12), "")),
        ] {
            assert_eq!(to(press), wanted, "{press}");
        }
    }

    #[test]
    fn a_few_combinations_stay_with_the_app() {
        for (press, wanted) in [
            ("ctrl-shift-c", Route::Copy),
            ("ctrl-shift-v", Route::Paste),
            ("ctrl-shift-t", Route::Tab(TabKey::New)),
            ("ctrl-shift-w", Route::Tab(TabKey::Close)),
            ("ctrl-pageup", Route::Tab(TabKey::Previous)),
            ("ctrl-pagedown", Route::Tab(TabKey::Next)),
            ("shift-pageup", Route::Scroll(1)),
            ("shift-pagedown", Route::Scroll(-1)),
            ("win-c", if cfg!(target_os = "macos") { Route::Copy } else { Route::Pass }),
        ] {
            assert_eq!(to(press), wanted, "{press}");
        }
        let selected = route(&Keystroke::parse("ctrl-c").ok().unwrap(), false, true);
        assert_eq!(selected, if cfg!(target_os = "macos") { key(Key::Char('c'), "c") } else { Route::Copy });
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_command_shortcuts_use_the_existing_paste_confirmation_and_tab_actions() {
        assert_eq!(to("cmd-v"), Route::Paste);
        assert_eq!(to("cmd-t"), Route::Tab(TabKey::New));
        assert_eq!(to("cmd-w"), Route::Tab(TabKey::Close));
        assert_eq!(to("cmd-shift-w"), Route::Pass);
        assert_eq!(to("cmd-q"), Route::Pass);
    }

    #[test]
    fn several_lines_ask_first() {
        assert_eq!(pasting(""), Pasting::Nothing);
        assert_eq!(pasting("\r\n"), Pasting::Nothing);
        assert_eq!(pasting("git status"), Pasting::Now("git status".into()));
        assert_eq!(pasting("git status\r\n"), Pasting::Now("git status".into()));
        assert_eq!(pasting("a\r\nb\r\n"), Pasting::Ask("a\r\nb".into(), 2));
        assert_eq!(pasting("a\nb\n\nc"), Pasting::Ask("a\nb\n\nc".into(), 4));
        assert_eq!(pasting("a\rb"), Pasting::Ask("a\rb".into(), 2));
    }
}
