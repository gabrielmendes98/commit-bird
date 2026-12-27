//! Keys, the wheel and pasted text as the bytes a program in a terminal expects (the xterm
//! forms).

use alacritty_terminal::term::TermMode;

/// A key that is not plain typed text.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// A letter, digit or sign together with Ctrl or Alt. See [`crate::Session::key`].
    Char(char),
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// F1 to F20.
    F(u8),
}

/// The modifier keys that are held.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Modifiers {
    pub const NONE: Self = Self { shift: false, alt: false, ctrl: false };
    pub const SHIFT: Self = Self { shift: true, alt: false, ctrl: false };
    pub const ALT: Self = Self { shift: false, alt: true, ctrl: false };
    pub const CTRL: Self = Self { shift: false, alt: false, ctrl: true };

    /// The number xterm puts in a sequence, `None` without modifiers.
    fn code(self) -> Option<u8> {
        let bits = u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.ctrl);
        (bits > 0).then_some(bits + 1)
    }
}

/// The control character of Ctrl and `c`, as xterm has it.
fn control(c: char) -> Option<u8> {
    Some(match c.to_ascii_lowercase() {
        c @ 'a'..='z' => c as u8 - b'a' + 1,
        ' ' | '@' | '2' => 0x00,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '-' | '/' | '7' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    })
}

/// The bytes of a key, or `None` when there are none: then it is typed text or nothing.
pub(crate) fn encode(key: Key, modifiers: Modifiers, application_cursor: bool) -> Option<Vec<u8>> {
    // `ESC [ 1 ; m X`, or the short form without modifiers.
    let letter = |last: char, application: bool| match modifiers.code() {
        Some(code) => format!("\x1b[1;{code}{last}"),
        None if application => format!("\x1bO{last}"),
        None => format!("\x1b[{last}"),
    };
    // `ESC [ n ; m ~`
    let number = |n: u8| match modifiers.code() {
        Some(code) => format!("\x1b[{n};{code}~"),
        None => format!("\x1b[{n}~"),
    };
    let with_alt = |bytes: &[u8]| {
        let mut all = if modifiers.alt { vec![0x1b] } else { Vec::new() };
        all.extend_from_slice(bytes);
        all
    };
    let text = match key {
        Key::Char(c) => {
            if modifiers.ctrl {
                return control(c).map(|byte| with_alt(&[byte]));
            }
            if modifiers.alt && !c.is_control() {
                return Some(with_alt(c.encode_utf8(&mut [0; 4]).as_bytes()));
            }
            return None;
        }
        Key::Enter => return Some(with_alt(b"\r")),
        Key::Tab if modifiers.shift => "\x1b[Z".into(),
        Key::Tab => return Some(with_alt(b"\t")),
        Key::Backspace => return Some(with_alt(if modifiers.ctrl { b"\x08" } else { b"\x7f" })),
        Key::Escape => return Some(with_alt(b"\x1b")),
        Key::Up => letter('A', application_cursor),
        Key::Down => letter('B', application_cursor),
        Key::Right => letter('C', application_cursor),
        Key::Left => letter('D', application_cursor),
        Key::Home => letter('H', application_cursor),
        Key::End => letter('F', application_cursor),
        Key::Insert => number(2),
        Key::Delete => number(3),
        Key::PageUp => number(5),
        Key::PageDown => number(6),
        Key::F(n @ 1..=4) => letter(char::from(b'P' + n - 1), true),
        Key::F(n @ 5..=20) => {
            number([15, 17, 18, 19, 20, 21, 23, 24, 25, 26, 28, 29, 31, 32, 33, 34][usize::from(n) - 5])
        }
        Key::F(_) => return None,
    };
    Some(text.into_bytes())
}

/// One step of the wheel over a cell, or `None` when it belongs to the scrollback: a program
/// that reads the mouse gets the wheel, a full-screen program without it gets an arrow key.
pub(crate) fn wheel(up: bool, column: u16, row: u16, mode: TermMode) -> Option<Vec<u8>> {
    if mode.intersects(TermMode::MOUSE_MODE) {
        let button = if up { 64 } else { 65 };
        if mode.contains(TermMode::SGR_MOUSE) {
            return Some(format!("\x1b[<{button};{};{}M", u32::from(column) + 1, u32::from(row) + 1).into_bytes());
        }
        // The old form has one byte for each coordinate.
        let byte = |n: u16| (n.min(222) + 33) as u8;
        return Some(vec![0x1b, b'[', b'M', button + 32, byte(column), byte(row)]);
    }
    if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
        let key = if up { Key::Up } else { Key::Down };
        return encode(key, Modifiers::NONE, mode.contains(TermMode::APP_CURSOR));
    }
    None
}

/// Pasted text as input: a new line becomes Enter, every control character except tab is
/// dropped (so text cannot end the paste early or press a key), and the marks of a bracketed
/// paste go around it when the program asked for them.
pub(crate) fn paste(text: &str, bracketed: bool) -> Vec<u8> {
    let mut out = String::with_capacity(text.len() + 12);
    if bracketed {
        out.push_str("\x1b[200~");
    }
    let mut after_cr = false;
    for c in text.chars() {
        match c {
            '\n' if after_cr => {}
            '\r' | '\n' => out.push('\r'),
            '\t' => out.push('\t'),
            // C0, DEL and C1 (U+009B alone starts a sequence for some programs).
            c if c.is_control() => {}
            c => out.push(c),
        }
        after_cr = c == '\r';
    }
    if bracketed {
        out.push_str("\x1b[201~");
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(key: Key, modifiers: Modifiers) -> String {
        String::from_utf8(encode(key, modifiers, false).unwrap()).unwrap()
    }

    #[test]
    fn arrows_follow_the_application_mode_and_modifiers_win() {
        assert_eq!(sent(Key::Up, Modifiers::NONE), "\x1b[A");
        assert_eq!(encode(Key::Up, Modifiers::NONE, true).unwrap(), b"\x1bOA");
        assert_eq!(encode(Key::Home, Modifiers::NONE, true).unwrap(), b"\x1bOH");
        assert_eq!(encode(Key::Right, Modifiers::CTRL, true).unwrap(), b"\x1b[1;5C");
        assert_eq!(sent(Key::Left, Modifiers::ALT), "\x1b[1;3D");
        let all = Modifiers { shift: true, alt: true, ctrl: true };
        assert_eq!(sent(Key::End, all), "\x1b[1;8F");
    }

    #[test]
    fn page_function_and_editing_keys() {
        for (key, expected) in [
            (Key::PageUp, "\x1b[5~"),
            (Key::PageDown, "\x1b[6~"),
            (Key::Insert, "\x1b[2~"),
            (Key::Delete, "\x1b[3~"),
            (Key::F(1), "\x1bOP"),
            (Key::F(4), "\x1bOS"),
            (Key::F(5), "\x1b[15~"),
            (Key::F(6), "\x1b[17~"),
            (Key::F(12), "\x1b[24~"),
            (Key::F(20), "\x1b[34~"),
            (Key::Enter, "\r"),
            (Key::Tab, "\t"),
            (Key::Escape, "\x1b"),
            (Key::Backspace, "\x7f"),
        ] {
            assert_eq!(sent(key, Modifiers::NONE), expected, "{key:?}");
        }
        assert_eq!(sent(Key::Tab, Modifiers::SHIFT), "\x1b[Z");
        assert_eq!(sent(Key::Delete, Modifiers::CTRL), "\x1b[3;5~");
        assert_eq!(sent(Key::F(5), Modifiers::SHIFT), "\x1b[15;2~");
        assert_eq!(sent(Key::F(1), Modifiers::CTRL), "\x1b[1;5P");
        assert_eq!(sent(Key::Backspace, Modifiers::CTRL), "\x08");
        assert_eq!(sent(Key::Backspace, Modifiers::ALT), "\x1b\x7f");
        assert_eq!(encode(Key::F(0), Modifiers::NONE, false), None);
        assert_eq!(encode(Key::F(21), Modifiers::NONE, false), None);
    }

    #[test]
    fn control_and_alt_combinations() {
        assert_eq!(sent(Key::Char('c'), Modifiers::CTRL), "\x03");
        assert_eq!(sent(Key::Char('C'), Modifiers::CTRL), "\x03");
        assert_eq!(sent(Key::Char(' '), Modifiers::CTRL), "\0");
        assert_eq!(sent(Key::Char('['), Modifiers::CTRL), "\x1b");
        assert_eq!(sent(Key::Char('b'), Modifiers::ALT), "\x1bb");
        assert_eq!(sent(Key::Char('é'), Modifiers::ALT), "\x1bé");
        let both = Modifiers { alt: true, ctrl: true, shift: false };
        assert_eq!(sent(Key::Char('x'), both), "\x1b\x18");
        // Typed text and unknown combinations are not keys.
        assert_eq!(encode(Key::Char('a'), Modifiers::NONE, false), None);
        assert_eq!(encode(Key::Char('A'), Modifiers::SHIFT, false), None);
        assert_eq!(encode(Key::Char('é'), Modifiers::CTRL, false), None);
    }

    #[test]
    fn the_wheel_goes_to_who_asked_for_it() {
        let wheel = |up, column, row, mode| wheel(up, column, row, mode).map(|b| String::from_utf8_lossy(&b).into_owned());
        let screen = TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL;
        assert_eq!(wheel(true, 4, 2, TermMode::ALTERNATE_SCROLL), None);
        assert_eq!(wheel(true, 4, 2, screen).unwrap(), "\x1b[A");
        assert_eq!(wheel(false, 4, 2, screen | TermMode::APP_CURSOR).unwrap(), "\x1bOB");
        // The program switched the arrow keys for the wheel off.
        assert_eq!(wheel(true, 4, 2, TermMode::ALT_SCREEN), None);
        let mouse = screen | TermMode::MOUSE_REPORT_CLICK;
        assert_eq!(wheel(true, 4, 2, mouse | TermMode::SGR_MOUSE).unwrap(), "\x1b[<64;5;3M");
        assert_eq!(wheel(false, 500, 0, mouse | TermMode::SGR_MOUSE).unwrap(), "\x1b[<65;501;1M");
        assert_eq!(super::wheel(true, 4, 2, mouse).unwrap(), b"\x1b[M`%#");
        assert_eq!(super::wheel(false, 500, 0, mouse).unwrap(), [0x1b, b'[', b'M', 97, 255, 33]);
    }

    #[test]
    fn a_paste_cannot_press_keys_or_end_itself() {
        let evil = "one\r\ntwo\nthree\tx\x1b[201~\x03rm\u{9b}201~\x08\x7f";
        assert_eq!(paste(evil, false), b"one\rtwo\rthree\tx[201~rm201~");
        assert_eq!(paste(evil, true), b"\x1b[200~one\rtwo\rthree\tx[201~rm201~\x1b[201~");
        assert_eq!(paste("日本 👍\n\n", false), "日本 👍\r\r".as_bytes());
        assert_eq!(paste("a\r\r\nb", false), b"a\r\rb");
    }
}
