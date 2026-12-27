//! What the UI draws: plain data, copied out of the session. Nothing here refers back to it.

use std::ops::Range;
use std::sync::Arc;

/// A colour of 8 bits per channel.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// A colour as the program named it. The palette belongs to the UI.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Colour {
    /// The default foreground or background of the terminal.
    #[default]
    Default,
    /// 0 to 7 normal, 8 to 15 bright, 16 to 231 the colour cube, 232 to 255 grey.
    /// [`indexed_rgb`] gives the fixed values from 16 up.
    Indexed(u8),
    Rgb(Rgb),
}

/// The fixed colours of the 256 colour palette: 16 to 231 (cube) and 232 to 255 (grey).
/// `None` below 16, where the theme decides.
pub fn indexed_rgb(index: u8) -> Option<Rgb> {
    match index {
        0..=15 => None,
        16..=231 => {
            let level = |step: u8| if step == 0 { 0 } else { 55 + 40 * step };
            let i = index - 16;
            Some(Rgb::new(level(i / 36), level(i / 6 % 6), level(i % 6)))
        }
        232..=255 => {
            let grey = 8 + 10 * (index - 232);
            Some(Rgb::new(grey, grey, grey))
        }
    }
}

/// How the cells of a [`Run`] look.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub foreground: Colour,
    pub background: Colour,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    /// The UI swaps foreground and background. They are given unswapped.
    pub inverse: bool,
    /// The address of a link the program attached (OSC 8). Text of a program: show it or
    /// offer to copy it, never open it by itself.
    pub link: Option<Arc<str>>,
}

/// Neighbouring cells of one row with the same style.
///
/// A wide character (CJK, most emoji) is always a run of its own with `columns` 2, so that
/// the UI can place every run at `column` and a font with other widths cannot shift the rest.
/// Every other character takes one column; combining marks are in `text` and take none.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// First column, from 0.
    pub column: u16,
    /// How many columns the run covers.
    pub columns: u16,
    /// Plain text: no control characters.
    pub text: String,
    pub style: Style,
}

/// One visible row. Cells that no run covers are blank, in the default colours.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub runs: Vec<Run>,
    /// The columns that are selected, to draw behind the text.
    pub selected: Option<Range<u16>>,
    /// The line goes on in the next row (it was too long, the program wrote no new line).
    pub wrapped: bool,
}

impl Row {
    /// The text of the row, with blanks between the runs and none at the end.
    pub fn text(&self) -> String {
        let mut text = String::new();
        let mut column = 0;
        for run in &self.runs {
            text.extend(std::iter::repeat_n(' ', usize::from(run.column.saturating_sub(column))));
            text.push_str(&run.text);
            column = run.column + run.columns;
        }
        text.truncate(text.trim_end().len());
        text
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorShape {
    #[default]
    Block,
    Underline,
    Beam,
}

/// Where the next character goes.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub row: u16,
    pub column: u16,
    /// 2 on a wide character, else 1.
    pub columns: u16,
    pub shape: CursorShape,
    pub blinking: bool,
    /// False when the program hid it or the view is scrolled away from it.
    pub visible: bool,
}

/// What the program asked the terminal for. Keys, paste and the wheel already follow these.
///
/// The console of Windows 10 keeps three of them to itself: `alternate_screen`,
/// `application_cursor` and `mouse` are always false there, also while such a program runs.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    /// A full-screen program (an editor, a pager) has its own screen without scrollback.
    pub alternate_screen: bool,
    /// Arrow keys are sent in their application form.
    pub application_cursor: bool,
    /// The program wants a paste to be marked, so that it does not run it line by line. The
    /// console of Windows 10 takes the marks out again, so ask the person before pasting
    /// several lines also when this is on.
    pub bracketed_paste: bool,
    /// The program reads the mouse.
    pub mouse: bool,
    /// The program wants to know when the terminal gets or loses the focus.
    pub focus_events: bool,
}

/// Where the view is in the scrollback.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollState {
    /// Lines above the newest view. 0 is the bottom, `history` is the top.
    pub offset: usize,
    /// Lines in the scrollback, at most [`crate::SCROLLBACK`].
    pub history: usize,
}

/// The visible part of a terminal at one moment.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Grows with every change. Two snapshots of one session with the same number are equal.
    pub generation: u64,
    pub columns: u16,
    /// One entry per visible row, from the top.
    pub rows: Vec<Row>,
    pub cursor: Cursor,
    pub scroll: ScrollState,
    pub modes: Modes,
}

impl Snapshot {
    /// The visible text, one line per row.
    pub fn text(&self) -> String {
        self.rows.iter().map(Row::text).collect::<Vec<_>>().join("\n")
    }
}

/// The colours that are told to a program that asks for them (a CLI asks for the background
/// to choose a light or a dark theme). They change nothing in a [`Snapshot`].
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    /// The 16 theme colours, [`Colour::Indexed`] 0 to 15.
    pub ansi: [Rgb; 16],
}

impl Default for Palette {
    /// Light text on a dark background.
    fn default() -> Self {
        let c = Rgb::new;
        Self {
            foreground: c(0xdb, 0xde, 0xe1),
            background: c(0x1e, 0x1f, 0x22),
            cursor: c(0xdb, 0xde, 0xe1),
            ansi: [
                c(0x1e, 0x1f, 0x22),
                c(0xe0, 0x5a, 0x5a),
                c(0x4f, 0xb0, 0x6d),
                c(0xd8, 0xa6, 0x57),
                c(0x5b, 0x8d, 0xef),
                c(0xb5, 0x7e, 0xdc),
                c(0x4d, 0xb6, 0xc1),
                c(0xc7, 0xcc, 0xd1),
                c(0x6d, 0x73, 0x7c),
                c(0xf2, 0x7b, 0x7b),
                c(0x71, 0xd0, 0x8d),
                c(0xf0, 0xc2, 0x78),
                c(0x82, 0xab, 0xff),
                c(0xcf, 0x9e, 0xf0),
                c(0x74, 0xd3, 0xdd),
                c(0xff, 0xff, 0xff),
            ],
        }
    }
}

impl Palette {
    /// The colour of one entry: 0 to 255, then foreground, background and cursor as the
    /// escape sequences number them.
    pub(crate) fn entry(&self, index: usize) -> Option<Rgb> {
        match index {
            0..=15 => Some(self.ansi[index]),
            16..=255 => indexed_rgb(index as u8),
            256 => Some(self.foreground),
            257 => Some(self.background),
            258 => Some(self.cursor),
            _ => None,
        }
    }
}
