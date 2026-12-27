//! The screen of one terminal: bytes in, a [`Snapshot`] and replies out. No process and no
//! thread here, so everything about text can be tested without a shell.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use alacritty_terminal::Term;
use alacritty_terminal::event::{Event as TermEvent, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Row as GridRow, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::term::cell::{Cell, Flags, Hyperlink};
use alacritty_terminal::term::{Config, Osc52, TermMode, viewport_to_point};
use alacritty_terminal::vte::ansi::{self, Color, Processor};

use crate::SCROLLBACK;
use crate::session::Size;
use crate::snapshot::{
    Colour, Cursor, CursorShape, Modes, Palette, Rgb, Row, Run, ScrollState, Snapshot, Style,
};

/// Titles above this many characters are cut.
pub(crate) const TITLE_MAX: usize = 200;
/// Longer link addresses are left out.
const LINK_MAX: usize = 2048;
/// Combining marks kept per cell. More than that is not text.
const MARKS_MAX: usize = 8;
/// The size of a cell told to a program that asks for pixels. The real one is the UI's.
const CELL: (u16, u16) = (8, 16);

/// A place in the visible grid, from 0, as the mouse gives it.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellPoint {
    pub row: u16,
    pub column: u16,
    /// The pointer is in the right half of the cell. A selection starts and ends between
    /// characters, so the half decides whether this one belongs to it.
    pub right_half: bool,
}

/// Takes what the parser asks for while it runs. It only queues: the screen is in use then.
struct Listener(Sender<TermEvent>);

impl EventListener for Listener {
    fn send_event(&self, event: TermEvent) {
        let _ = self.0.send(event);
    }
}

/// What some bytes led to, besides a changed screen.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Effects {
    /// Answers for the program. They go back to it, or a shell waits for ever.
    pub replies: Vec<u8>,
    /// The new title, empty when it was taken back.
    pub title: Option<String>,
    pub bell: bool,
    /// False while a program holds its update back (`?2026`).
    pub visible: bool,
}

struct Dims {
    columns: usize,
    rows: usize,
}

impl From<Size> for Dims {
    fn from(size: Size) -> Self {
        Self { columns: usize::from(size.columns), rows: usize::from(size.rows) }
    }
}

impl Dimensions for Dims {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.columns
    }
}

pub(crate) struct Screen {
    term: Term<Listener>,
    parser: Processor,
    notifications: crate::notify::Notifications,
    events: Receiver<TermEvent>,
    palette: Palette,
    /// The console does not say which rows are wrapped.
    guess_wraps: bool,
}

impl Screen {
    pub fn new(size: Size, palette: Palette, guess_wraps: bool) -> Self {
        let config = Config {
            scrolling_history: SCROLLBACK,
            // A program may neither write nor read the clipboard.
            osc52: Osc52::Disabled,
            ..Config::default()
        };
        let (sender, events) = channel();
        let term = Term::new(config, &Dims::from(size.clamped()), Listener(sender));
        Self { term, parser: Processor::new(), notifications: Default::default(), events, palette, guess_wraps }
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Effects {
        self.parser.advance(&mut self.term, bytes);
        let mut effects = self.effects();
        effects.bell |= self.notifications.feed(bytes);
        effects.visible = !self.holds_back();
        effects
    }

    /// Until when a program may hold its update back.
    pub fn update_deadline(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    fn holds_back(&self) -> bool {
        self.update_deadline().is_some()
    }

    /// Shows an update whose program did not finish it in time.
    pub fn end_update(&mut self) -> Effects {
        self.parser.stop_sync(&mut self.term);
        let mut effects = self.effects();
        effects.visible = true;
        effects
    }

    fn effects(&mut self) -> Effects {
        let mut effects = Effects::default();
        while let Ok(event) = self.events.try_recv() {
            match event {
                TermEvent::PtyWrite(text) => effects.replies.extend_from_slice(text.as_bytes()),
                TermEvent::ColorRequest(index, format) => {
                    let set = (index < 269).then(|| self.term.colors()[index]).flatten();
                    let own = self.palette.entry(index).map(|c| ansi::Rgb { r: c.r, g: c.g, b: c.b });
                    if let Some(colour) = set.or(own) {
                        effects.replies.extend_from_slice(format(colour).as_bytes());
                    }
                }
                TermEvent::TextAreaSizeRequest(format) => {
                    let size = WindowSize {
                        num_lines: self.term.screen_lines() as u16,
                        num_cols: self.term.columns() as u16,
                        cell_width: CELL.0,
                        cell_height: CELL.1,
                    };
                    effects.replies.extend_from_slice(format(size).as_bytes());
                }
                TermEvent::Title(title) => effects.title = Some(plain(&title, TITLE_MAX)),
                TermEvent::ResetTitle => effects.title = Some(String::new()),
                TermEvent::Bell => effects.bell = true,
                // Clipboard: refused in the configuration, and not answered here either.
                _ => {}
            }
        }
        effects
    }

    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = palette;
    }

    /// Whether the text of a row goes on in the next one.
    fn is_wrapped(&self, line: Line) -> bool {
        let grid = self.term.grid();
        let cell = &grid[line][self.term.last_column()];
        if cell.flags.contains(Flags::WRAPLINE) {
            return true;
        }
        // A row that is full to its end counts as wrapped, as in xterm.js. Not when it ends
        // with the frame of a box, which full-screen programs draw as wide as the screen.
        let full = cell.flags.contains(Flags::WIDE_CHAR_SPACER)
            || !(cell.c.is_whitespace() || ('\u{2500}'..='\u{259f}').contains(&cell.c));
        self.guess_wraps && full && line < self.term.bottommost_line() && !grid[Line(line.0 + 1)].is_clear()
    }

    /// Writes the guess into the grid, where the selection and a resize read it.
    fn mark_wraps(&mut self) {
        if !self.guess_wraps {
            return;
        }
        let last = self.term.last_column();
        for line in self.term.topmost_line().0..self.term.bottommost_line().0 {
            if self.is_wrapped(Line(line)) {
                self.term.grid_mut()[Line(line)][last].flags.insert(Flags::WRAPLINE);
            }
        }
    }

    pub fn resize(&mut self, size: Size) {
        self.mark_wraps();
        self.term.resize(Dims::from(size.clamped()));
    }

    /// Moves the view. Positive is up, into the scrollback. False when it did not move.
    pub fn scroll(&mut self, lines: i32) -> bool {
        // The grid adds without a check, so the step stays within what there can be.
        let all = SCROLLBACK as i32;
        self.scroll_by(Scroll::Delta(lines.clamp(-all, all)))
    }

    pub fn scroll_to_bottom(&mut self) -> bool {
        self.scroll_by(Scroll::Bottom)
    }

    fn scroll_by(&mut self, scroll: Scroll) -> bool {
        let before = self.term.grid().display_offset();
        self.term.scroll_display(scroll);
        self.term.grid().display_offset() != before
    }

    fn place(&self, at: CellPoint) -> (Point, Side) {
        let row = usize::from(at.row).min(self.term.screen_lines() - 1);
        let column = usize::from(at.column).min(self.term.columns() - 1);
        let side = if at.right_half { Side::Right } else { Side::Left };
        (viewport_to_point(self.term.grid().display_offset(), Point::new(row, Column(column))), side)
    }

    pub fn select(&mut self, kind: SelectionType, at: CellPoint) {
        self.mark_wraps();
        let (point, side) = self.place(at);
        self.term.selection = Some(Selection::new(kind, point, side));
    }

    pub fn select_extend(&mut self, at: CellPoint) -> bool {
        self.mark_wraps();
        let (point, side) = self.place(at);
        match &mut self.term.selection {
            Some(selection) => {
                selection.update(point, side);
                true
            }
            None => false,
        }
    }

    pub fn select_all(&mut self) {
        let mut selection = Selection::new(
            SelectionType::Simple,
            Point::new(self.term.topmost_line(), Column(0)),
            Side::Left,
        );
        selection.update(
            Point::new(self.term.bottommost_line(), self.term.last_column()),
            Side::Right,
        );
        self.term.selection = Some(selection);
    }

    pub fn select_clear(&mut self) -> bool {
        self.term.selection.take().is_some()
    }

    pub fn selected_text(&mut self) -> Option<String> {
        self.term.selection.as_ref()?;
        self.mark_wraps();
        let mut text = self.term.selection_to_string()?;
        // A copied line does not press Enter when it is pasted.
        text.truncate(text.trim_end_matches('\n').len());
        (!text.is_empty()).then_some(text)
    }

    /// Whether anything but blanks is on it.
    pub fn has_text(&self) -> bool {
        !self.snapshot(0).text().trim().is_empty()
    }

    pub fn mode(&self) -> TermMode {
        *self.term.mode()
    }

    pub fn snapshot(&self, generation: u64) -> Snapshot {
        let columns = self.term.columns();
        let rows = self.term.screen_lines();
        let content = self.term.renderable_content();
        let offset = content.display_offset;
        let selection = content.selection;
        let cursor_row = usize::try_from(content.cursor.point.line.0 + offset as i32).unwrap_or(usize::MAX);
        let hidden = content.cursor.shape == ansi::CursorShape::Hidden;
        let on_wide = self.term.grid()[content.cursor.point].flags.contains(Flags::WIDE_CHAR);
        let mode = self.mode();
        Snapshot {
            generation,
            columns: columns as u16,
            rows: (0..rows)
                .map(|row| {
                    let line = Line(row as i32 - offset as i32);
                    self.row(&self.term.grid()[line], columns, selection, line)
                })
                .collect(),
            cursor: Cursor {
                row: cursor_row.min(rows - 1) as u16,
                column: content.cursor.point.column.0 as u16,
                columns: if on_wide { 2 } else { 1 },
                shape: match content.cursor.shape {
                    ansi::CursorShape::Underline => CursorShape::Underline,
                    ansi::CursorShape::Beam => CursorShape::Beam,
                    _ => CursorShape::Block,
                },
                blinking: self.term.cursor_style().blinking,
                visible: !hidden && cursor_row < rows,
            },
            scroll: ScrollState { offset, history: self.term.grid().history_size() },
            modes: Modes {
                alternate_screen: mode.contains(TermMode::ALT_SCREEN),
                application_cursor: mode.contains(TermMode::APP_CURSOR),
                bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
                mouse: mode.intersects(TermMode::MOUSE_MODE),
                focus_events: mode.contains(TermMode::FOCUS_IN_OUT),
            },
        }
    }

    fn row(&self, cells: &GridRow<Cell>, columns: usize, selection: Option<SelectionRange>, line: Line) -> Row {
        // Blank cells at the end in the default colours are not listed.
        let used = (0..columns)
            .rev()
            .find(|column| !is_blank(&cells[Column(*column)]))
            .map_or(0, |column| column + 1);
        let mut runs: Vec<Run> = Vec::new();
        let mut link: Option<(Hyperlink, Option<Arc<str>>)> = None;
        for column in 0..used {
            let cell = &cells[Column(column)];
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let address = cell.hyperlink().and_then(|found| {
                if link.as_ref().is_none_or(|(known, _)| *known != found) {
                    let text = plain(found.uri(), LINK_MAX + 1);
                    let text = (text.chars().count() <= LINK_MAX).then(|| Arc::from(text));
                    link = Some((found, text));
                }
                link.as_ref().and_then(|(_, address)| address.clone())
            });
            let style = self.style(cell, address);
            let wide = cell.flags.contains(Flags::WIDE_CHAR);
            // A program can cut a wide character off at the edge.
            let width = if wide && column + 1 < columns { 2 } else { 1 };
            let join = !wide
                && runs.last().is_some_and(|last| {
                    last.style == style
                        && usize::from(last.column + last.columns) == column
                        // A wide character stands alone.
                        && !(column >= 2 && cells[Column(column - 1)].flags.contains(Flags::WIDE_CHAR_SPACER))
                });
            if !join {
                runs.push(Run { column: column as u16, columns: 0, text: String::new(), style });
            }
            if let Some(run) = runs.last_mut() {
                run.columns += width;
                push_text(&mut run.text, cell);
            }
        }
        let last = columns - 1;
        Row {
            runs,
            selected: selection.and_then(|range| selected_columns(range, cells, line, last)),
            wrapped: self.is_wrapped(line),
        }
    }

    fn style(&self, cell: &Cell, link: Option<Arc<str>>) -> Style {
        let flags = cell.flags;
        Style {
            foreground: self.colour(cell.fg),
            background: self.colour(cell.bg),
            bold: flags.contains(Flags::BOLD),
            dim: flags.contains(Flags::DIM),
            italic: flags.contains(Flags::ITALIC),
            underline: flags.intersects(Flags::ALL_UNDERLINES),
            strikethrough: flags.contains(Flags::STRIKEOUT),
            inverse: flags.contains(Flags::INVERSE),
            link,
        }
    }

    /// The colour of a cell, with what the program changed in the palette applied.
    fn colour(&self, colour: Color) -> Colour {
        let changed = |index: usize| self.term.colors()[index].map(|c| Colour::Rgb(Rgb::new(c.r, c.g, c.b)));
        match colour {
            Color::Spec(c) => Colour::Rgb(Rgb::new(c.r, c.g, c.b)),
            Color::Indexed(index) => changed(usize::from(index)).unwrap_or(Colour::Indexed(index)),
            Color::Named(name) => {
                let index = name as usize;
                changed(index).unwrap_or(match index {
                    0..=15 => Colour::Indexed(index as u8),
                    // DimBlack to DimWhite. The dim flag is set on its own.
                    259..=266 => Colour::Indexed((index - 259) as u8),
                    _ => Colour::Default,
                })
            }
        }
    }
}

fn is_blank(cell: &Cell) -> bool {
    matches!(cell.c, ' ' | '\t' | '\0')
        && cell.bg == Color::Named(ansi::NamedColor::Background)
        && !cell.flags.intersects(
            Flags::INVERSE | Flags::ALL_UNDERLINES | Flags::STRIKEOUT | Flags::WIDE_CHAR | Flags::WIDE_CHAR_SPACER,
        )
        && cell.zerowidth().is_none_or(<[char]>::is_empty)
}

fn push_text(text: &mut String, cell: &Cell) {
    if cell.c.is_control() || cell.flags.contains(Flags::HIDDEN) {
        text.push(' ');
        return;
    }
    text.push(cell.c);
    text.extend(cell.zerowidth().unwrap_or_default().iter().take(MARKS_MAX));
}

fn selected_columns(range: SelectionRange, cells: &GridRow<Cell>, line: Line, last: usize) -> Option<std::ops::Range<u16>> {
    if line < range.start.line || line > range.end.line {
        return None;
    }
    let mut from = if line == range.start.line || range.is_block { range.start.column.0 } else { 0 };
    let mut to = if line == range.end.line || range.is_block { range.end.column.0 } else { last };
    // Half a wide character selects the whole.
    if from > 0 && cells[Column(from)].flags.contains(Flags::WIDE_CHAR_SPACER) {
        from -= 1;
    }
    if to < last && cells[Column(to)].flags.contains(Flags::WIDE_CHAR) {
        to += 1;
    }
    (from <= to).then(|| from as u16..to as u16 + 1)
}

/// Text of a program for a label: no control characters, nothing that reorders the text
/// around it, at most `max` characters.
pub(crate) fn plain(text: &str, max: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(max)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::indexed_rgb;

    fn screen(columns: u16, rows: u16) -> Screen {
        Screen::new(Size { columns, rows }, Palette::default(), false)
    }

    fn at(row: u16, column: u16, right_half: bool) -> CellPoint {
        CellPoint { row, column, right_half }
    }

    fn replies(input: &str) -> String {
        String::from_utf8(screen(80, 24).feed(input.as_bytes()).replies).unwrap()
    }

    #[test]
    fn text_becomes_runs_with_styles() {
        let mut s = screen(40, 3);
        s.feed(b"plain \x1b[1;31mred\x1b[0m\x1b[3;4;9;48;5;200mx\x1b[0m \x1b[2;7;38;2;1;2;3my\x1b[0m");
        let snapshot = s.snapshot(7);
        assert_eq!(snapshot.generation, 7);
        assert_eq!((snapshot.columns, snapshot.rows.len()), (40, 3));
        let runs = &snapshot.rows[0].runs;
        let texts: Vec<_> = runs.iter().map(|r| (r.column, r.columns, r.text.as_str())).collect();
        assert_eq!(texts, [(0, 6, "plain "), (6, 3, "red"), (9, 1, "x"), (10, 1, " "), (11, 1, "y")]);
        assert_eq!(runs[0].style, Style::default());
        assert_eq!(runs[1].style, Style { foreground: Colour::Indexed(1), bold: true, ..Style::default() });
        assert_eq!(
            runs[2].style,
            Style { background: Colour::Indexed(200), italic: true, underline: true, strikethrough: true, ..Style::default() }
        );
        assert_eq!(
            runs[4].style,
            Style { foreground: Colour::Rgb(Rgb::new(1, 2, 3)), dim: true, inverse: true, ..Style::default() }
        );
        assert!(snapshot.rows[1].runs.is_empty());
        assert_eq!(snapshot.text(), "plain redx y\n\n");
    }

    #[test]
    fn wide_characters_marks_and_emoji_keep_their_columns() {
        let mut s = screen(20, 3);
        s.feed("a日本b👍c e\u{301}|\u{1b}[8mhid".as_bytes());
        let snapshot = s.snapshot(0);
        let runs: Vec<_> = snapshot.rows[0].runs.iter().map(|r| (r.column, r.columns, r.text.as_str())).collect();
        assert_eq!(runs, [(0, 1, "a"), (1, 2, "日"), (3, 2, "本"), (5, 1, "b"), (6, 2, "👍"), (8, 7, "c e\u{301}|   ")]);
        // A wide character that does not fit goes to the next row as a whole.
        let mut s = screen(4, 3);
        s.feed("abc日d".as_bytes());
        let snapshot = s.snapshot(0);
        assert_eq!(snapshot.rows[0].text(), "abc");
        assert!(snapshot.rows[0].wrapped);
        assert_eq!(snapshot.rows[1].text(), "日d");
        // The cursor on a wide character covers both columns.
        s.feed(b"\x1b[2;2H");
        let cursor = s.snapshot(0).cursor;
        assert_eq!((cursor.row, cursor.column, cursor.columns), (1, 0, 2));
    }

    #[test]
    fn bytes_split_anywhere_give_the_same_screen() {
        let input = "é日👍\x1b[1;32mok\x1b[0m\r\n\x1b]0;tïtle\x07end".as_bytes();
        let (mut whole, mut split) = (screen(30, 4), screen(30, 4));
        let title = whole.feed(input).title;
        let mut last = None;
        for byte in input {
            last = split.feed(&[*byte]).title.or(last);
        }
        assert_eq!(whole.snapshot(0), split.snapshot(0));
        assert_eq!((title.as_deref(), last.as_deref()), (Some("tïtle"), Some("tïtle")));
    }

    #[test]
    fn queries_are_answered() {
        assert_eq!(replies("\x1b[6n"), "\x1b[1;1R");
        assert_eq!(replies("ab\r\nc\x1b[6n"), "\x1b[2;2R");
        assert_eq!(replies("\x1b[5n"), "\x1b[0n");
        assert_eq!(replies("\x1b[c"), "\x1b[?6c");
        assert!(replies("\x1b[>c").starts_with("\x1b[>0;"));
        assert_eq!(replies("\x1b[18t"), "\x1b[8;24;80t");
        assert_eq!(replies("\x1b[14t"), "\x1b[4;384;640t");
        assert_eq!(replies("\x1b]11;?\x07"), "\x1b]11;rgb:1e1e/1f1f/2222\x07");
        assert_eq!(replies("\x1b]4;1;?\x07"), "\x1b]4;1;rgb:e0e0/5a5a/5a5a\x07");
        // What the program set itself is what it gets back.
        assert_eq!(replies("\x1b]11;#102030\x07\x1b]11;?\x07"), "\x1b]11;rgb:1010/2020/3030\x07");
        assert!(replies("\x1b[?2004$p").contains("2004"));
        // The largest size does not overflow the pixel answer.
        let mut s = Screen::new(Size { columns: u16::MAX, rows: u16::MAX }, Palette::default(), false);
        assert_eq!(s.feed(b"\x1b[14t").replies, b"\x1b[4;8000;8000t");
    }

    #[test]
    fn terminal_notifications_signal_attention_without_forwarding_text() {
        for bytes in [b"\x1b]9;Ready\x07".as_slice(), b"\x1b]777;notify;Review;Finished\x1b\\"] {
            for split in 0..bytes.len() {
                let mut s = screen(80,24);
                assert!(!s.feed(&bytes[..split]).bell);
                assert_eq!(s.feed(&bytes[split..]), Effects { bell: true, visible: true, ..Effects::default() });
                assert!(!s.feed(b"ordinary output").bell);
            }
        }
        let other = screen(80,24).feed(b"\x1b]9;4;1;50\x07\x1b]777;unknown;x\x07\x1b]0;title\x07");
        assert!(!other.bell);
    }

    #[test]
    fn the_clipboard_is_out_of_reach() {
        for input in ["\x1b]52;c;aGVsbG8=\x07", "\x1b]52;c;?\x07", "\x1b]52;p;?\x1b\\", "\x1b]52;s;aGk=\x1b\\"] {
            let effects = screen(80, 24).feed(input.as_bytes());
            assert_eq!(effects, Effects { visible: true, ..Effects::default() }, "{input:?}");
        }
    }

    #[test]
    fn titles_and_links_are_plain_and_bounded() {
        let mut s = screen(80, 24);
        let title = s.feed(format!("\x1b]0;a\u{202e}b{}\x07\x07", "x".repeat(500)).as_bytes());
        assert!(title.bell);
        let title = title.title.unwrap();
        assert!(title.starts_with("abx") && title.chars().count() == TITLE_MAX);
        s.feed(b"\x1b]8;;https://example.test/a\x07link\x1b]8;;\x07 plain");
        let runs = s.snapshot(0).rows[0].runs.clone();
        assert_eq!(runs[0].style.link.as_deref(), Some("https://example.test/a"));
        assert_eq!((runs[0].text.as_str(), runs[1].text.as_str()), ("link", " plain"));
        assert_eq!(runs[1].style.link, None);
        let mut s = screen(80, 24);
        s.feed(format!("\x1b]8;;http://{}\x07long\x1b]8;;\x07", "y".repeat(3000)).as_bytes());
        assert_eq!(s.snapshot(0).rows[0].runs[0].style.link, None);
    }

    #[test]
    fn the_alternate_screen_comes_and_goes() {
        let mut s = screen(20, 3);
        s.feed(b"shell\x1b[?1049h\x1b[2J\x1b[Heditor\x1b[?1h\x1b[?2004h\x1b[?1000h\x1b[?1004h\x1b[?25l\x1b[5 q");
        let snapshot = s.snapshot(0);
        assert_eq!(snapshot.rows[0].text(), "editor");
        assert_eq!(
            snapshot.modes,
            Modes { alternate_screen: true, application_cursor: true, bracketed_paste: true, mouse: true, focus_events: true }
        );
        assert!(!snapshot.cursor.visible);
        s.feed(b"\x1b[?25h");
        assert_eq!((s.snapshot(0).cursor.shape, s.snapshot(0).cursor.blinking), (CursorShape::Beam, true));
        // Nothing of the other screen can be scrolled to.
        assert!(!s.scroll(5));
        s.feed(b"\x1b[?1049l\x1b[?1l\x1b[?2004l\x1b[?1000l\x1b[?1004l");
        assert_eq!(s.snapshot(0).rows[0].text(), "shell");
        assert_eq!(s.snapshot(0).modes, Modes::default());
    }

    #[test]
    fn the_scrollback_is_limited_and_the_view_stays_where_it_is() {
        let mut s = screen(20, 5);
        for i in 0..SCROLLBACK + 500 {
            s.feed(format!("line {i}\r\n").as_bytes());
        }
        assert_eq!(s.snapshot(0).scroll, ScrollState { offset: 0, history: SCROLLBACK });
        assert!(s.scroll(10));
        let before = s.snapshot(0);
        assert_eq!(before.scroll.offset, 10);
        assert!(!before.cursor.visible);
        s.feed(b"more\r\nmore\r\n");
        let after = s.snapshot(0);
        assert_eq!(after.rows, before.rows);
        assert_eq!(after.scroll.offset, 12);
        assert!(s.scroll(i32::MAX));
        assert_eq!(s.snapshot(0).scroll.offset, SCROLLBACK);
        assert!(!s.scroll(1));
        assert!(s.scroll_to_bottom());
        assert_eq!(s.snapshot(0).rows[3].text(), "more");
    }

    #[test]
    fn a_selection_joins_wrapped_lines_and_keeps_real_ones() {
        let mut s = screen(10, 5);
        s.feed("0123456789abcdef\r\nsecond 日本\r\n".as_bytes());
        s.select(SelectionType::Simple, at(0, 8, false));
        assert_eq!(s.selected_text(), None);
        s.select_extend(at(1, 2, true));
        assert_eq!(s.selected_text().as_deref(), Some("89abc"));
        let rows = s.snapshot(0).rows;
        assert_eq!((rows[0].selected.clone(), rows[1].selected.clone(), rows[2].selected.clone()), (Some(8..10), Some(0..3), None));
        // Backwards gives the same text.
        s.select(SelectionType::Simple, at(1, 2, true));
        s.select_extend(at(0, 8, false));
        assert_eq!(s.selected_text().as_deref(), Some("89abc"));
        // The whole line across the wrap, without a new line at its end.
        s.select(SelectionType::Lines, at(1, 0, false));
        assert_eq!(s.selected_text().as_deref(), Some("0123456789abcdef"));
        // A word across the wrap.
        s.select(SelectionType::Semantic, at(0, 3, false));
        assert_eq!(s.selected_text().as_deref(), Some("0123456789abcdef"));
        // Half a wide character is the whole one, also in what is drawn.
        s.select(SelectionType::Simple, at(2, 8, false));
        s.select_extend(at(2, 8, true));
        assert_eq!(s.selected_text().as_deref(), Some("日"));
        assert_eq!(s.snapshot(0).rows[2].selected, Some(7..9));
        s.select_all();
        assert_eq!(s.selected_text().as_deref(), Some("0123456789abcdef\nsecond 日本"));
        assert!(s.select_clear());
        assert!(!s.select_clear() && !s.select_extend(at(0, 0, false)));
        // Outside of the grid is its edge.
        s.select(SelectionType::Simple, at(0, 0, false));
        s.select_extend(at(900, 900, true));
        assert!(s.selected_text().unwrap().ends_with("日本"));
    }

    /// Windows 10 ends a wrapped row like a line.
    #[test]
    fn a_full_row_counts_as_wrapped_where_the_console_does_not_say_it() {
        let text = "01234567\r\n89\r\n│ box  │\r\n│ box  │\r\n01234567\r\n\r\nab本日語\r\nc";
        let size = Size { columns: 8, rows: 10 };
        let mut s = Screen::new(size, Palette::default(), true);
        s.feed(text.as_bytes());
        let wrapped: Vec<bool> = s.snapshot(0).rows.iter().map(|r| r.wrapped).collect();
        assert_eq!(wrapped, [true, false, false, false, false, false, true, false, false, false]);
        s.select_all();
        assert_eq!(s.selected_text().unwrap(), "0123456789\n│ box  │\n│ box  │\n01234567\n\nab本日語c");
        s.select(SelectionType::Lines, at(1, 0, false));
        assert_eq!(s.selected_text().unwrap(), "0123456789");
        // So a wider screen joins them again, as the console does with its own copy.
        s.resize(Size { columns: 12, rows: 10 });
        assert_eq!(s.snapshot(0).rows[0].text(), "0123456789");
        // Where the console does say it, nothing is guessed.
        let mut s = Screen::new(size, Palette::default(), false);
        s.feed(text.as_bytes());
        assert!(s.snapshot(0).rows.iter().all(|r| !r.wrapped));
    }

    #[test]
    fn a_selection_follows_its_text_into_the_scrollback() {
        let mut s = screen(20, 3);
        s.feed(b"keep me\r\n");
        s.select(SelectionType::Semantic, at(0, 0, false));
        for i in 0..20 {
            s.feed(format!("line {i}\r\n").as_bytes());
        }
        assert_eq!(s.selected_text().as_deref(), Some("keep"));
        s.scroll(i32::MAX);
        assert_eq!(s.snapshot(0).rows[0].selected, Some(0..4));
    }

    #[test]
    fn a_held_back_update_is_shown_whole_or_after_its_deadline() {
        let mut s = screen(20, 3);
        assert!(!s.feed(b"\x1b[?2026hhalf").visible);
        assert_eq!(s.snapshot(0).rows[0].text(), "");
        assert!(s.update_deadline().is_some());
        assert!(s.feed(b" done\x1b[?2026l").visible);
        assert_eq!(s.snapshot(0).rows[0].text(), "half done");
        assert!(s.update_deadline().is_none());
        s.feed(b"\x1b[?2026h\x1b[6n never ended");
        let effects = s.end_update();
        assert!(effects.visible && effects.replies == b"\x1b[1;10R");
        assert_eq!(s.snapshot(0).rows[0].text(), "half done never ende");
        assert!(s.update_deadline().is_none());
    }

    #[test]
    fn a_resize_wraps_the_text_again() {
        let mut s = screen(20, 4);
        s.feed(b"0123456789abcdef\r\nshort");
        s.resize(Size { columns: 8, rows: 4 });
        assert_eq!(s.snapshot(0).text(), "89abcdef\nshort\n\n");
        // What no longer fits is in the scrollback, not lost.
        s.scroll(1);
        assert_eq!(s.snapshot(0).text(), "01234567\n89abcdef\nshort\n");
        s.resize(Size { columns: 20, rows: 6 });
        assert_eq!(s.snapshot(0).rows[0].text(), "0123456789abcdef");
        // Sizes that make no sense are made to fit.
        s.resize(Size { columns: 0, rows: 0 });
        assert_eq!((s.snapshot(0).columns, s.snapshot(0).rows.len()), (2, 1));
        s.resize(Size { columns: u16::MAX, rows: u16::MAX });
        assert_eq!((s.snapshot(0).columns, s.snapshot(0).rows.len()), (1000, 500));
    }

    #[test]
    fn random_bytes_do_not_panic() {
        // A fixed pseudo random sequence with many escape and wide characters.
        let mut s = screen(13, 7);
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let pieces: [&[u8]; 14] = [
            b"\x1b[", b"\x1b]", b"m", b"H", b";", b"9", b"\x1b[?1049h", b"\x1b[?1049l", "日".as_bytes(),
            "👍".as_bytes(), b"\r\n", b"\x1b[2J", b"\x1b[3L", b"\x1b[r",
        ];
        for round in 0..200_000u32 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            if state.is_multiple_of(3) {
                s.feed(pieces[(state >> 8) as usize % pieces.len()]);
            } else {
                s.feed(&[(state >> 8) as u8]);
            }
            if round.is_multiple_of(500) {
                s.select(SelectionType::Semantic, at((state >> 16) as u16 % 9, (state >> 24) as u16 % 20, false));
                s.select_extend(at((state >> 32) as u16 % 9, (state >> 40) as u16 % 20, true));
                s.scroll((state >> 20) as i32 % 10);
                let size = Size { columns: 2 + (state >> 50) as u16 % 30, rows: 1 + (state >> 56) as u16 % 10 };
                s.resize(size);
                let snapshot = s.snapshot(0);
                assert_eq!(snapshot.rows.len(), usize::from(size.rows));
                for row in &snapshot.rows {
                    assert!(row.runs.iter().all(|r| !r.text.chars().any(char::is_control)));
                    assert!(row.runs.iter().all(|r| r.column + r.columns <= size.columns));
                }
                s.selected_text();
            }
        }
    }

    #[test]
    fn the_fixed_part_of_the_palette() {
        assert_eq!(indexed_rgb(15), None);
        assert_eq!(indexed_rgb(16), Some(Rgb::new(0, 0, 0)));
        assert_eq!(indexed_rgb(196), Some(Rgb::new(255, 0, 0)));
        assert_eq!(indexed_rgb(231), Some(Rgb::new(255, 255, 255)));
        assert_eq!(indexed_rgb(232), Some(Rgb::new(8, 8, 8)));
        assert_eq!(indexed_rgb(255), Some(Rgb::new(238, 238, 238)));
    }
}
