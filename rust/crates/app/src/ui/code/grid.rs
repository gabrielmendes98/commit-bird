//! How the rows of a terminal become letters, lines and rectangles. A row is laid out once and
//! kept until it has other text or colours; a row that only moved is found again.
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use commit_bird_term::{CellPoint, Colour, Rgb, Row, Style, TextRun as Cells, indexed_rgb};
use gpui_kit::*;

use super::boxes::{self, Part};
use crate::theme as t;

/// Text in a colour of the palette has at least this contrast to what lies behind it. Black text
/// on the dark background would not be there otherwise.
const CONTRAST: f32 = 4.5;

// ---------- colours ----------

fn luminance(c: Rgba) -> f32 {
    let part = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b)
}

/// 1 to 21, as WCAG counts it.
pub fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn mix(a: Rgba, b: Rgba, of_b: f32) -> Rgba {
    let part = |a: f32, b: f32| a + (b - a) * of_b;
    Rgba { r: part(a.r, b.r), g: part(a.g, b.g), b: part(a.b, b.b), a: 1. }
}

/// The colour itself, or the nearest one towards white or black that can be read on `behind`.
fn readable(ink: Rgba, behind: Rgba) -> Rgba {
    if contrast(ink, behind) >= CONTRAST {
        return ink;
    }
    let ends = [gpui_kit::white().into(), gpui_kit::black().into()];
    let end: Rgba = if contrast(ends[0], behind) >= contrast(ends[1], behind) { ends[0] } else { ends[1] };
    (1..=20).map(|n| mix(ink, end, n as f32 / 20.)).find(|c| contrast(*c, behind) >= CONTRAST).unwrap_or(end)
}

pub struct Inks {
    text: Rgba,
    behind: Rgba,
    palette: [Rgba; 16],
}

impl Inks {
    pub fn new() -> Self {
        Self { text: t::text(), behind: t::chrome(), palette: t::terminal_palette() }
    }

    /// The same colours, for programs that ask the terminal for them.
    pub fn told(&self) -> commit_bird_term::Palette {
        let rgb = |c: Rgba| Rgb::new((c.r * 255.).round() as u8, (c.g * 255.).round() as u8, (c.b * 255.).round() as u8);
        commit_bird_term::Palette { foreground: rgb(self.text), background: rgb(self.behind), cursor: rgb(self.text), ansi: self.palette.map(rgb) }
    }

    /// The colour, and whether the theme gives it. `None` is the default one.
    fn named(&self, colour: Colour) -> Option<(Rgba, bool)> {
        let given = |c: Rgb| Rgba { r: f32::from(c.r) / 255., g: f32::from(c.g) / 255., b: f32::from(c.b) / 255., a: 1. };
        match colour {
            Colour::Default => None,
            Colour::Indexed(n) if n < 16 => Some((self.palette[usize::from(n)], true)),
            Colour::Indexed(n) => indexed_rgb(n).map(|c| (given(c), false)),
            Colour::Rgb(c) => Some((given(c), false)),
        }
    }

    /// The colours of some cells: the letters, and what lies behind them when it is not the
    /// background of the terminal. A colour that the program mixed itself stays as it is.
    fn of(&self, style: &Style) -> (Rgba, Option<Rgba>) {
        let (ink, own) = self.named(style.foreground).unwrap_or((self.text, true));
        let behind = self.named(style.background).map(|(c, _)| c);
        let (ink, own, behind) = if style.inverse { (behind.unwrap_or(self.behind), true, Some(ink)) } else { (ink, own, behind) };
        let under = behind.unwrap_or(self.behind);
        let ink = if own { readable(ink, under) } else { ink };
        (if style.dim { mix(ink, under, 0.4) } else { ink }, behind)
    }
}

// ---------- places ----------

/// The size of a cell in whole pixels of the screen, so that no line between cells is blurred.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measures {
    pub cell: Size<Pixels>,
    letters: Pixels,
    baseline: Pixels,
    scale: f32,
}

impl Measures {
    /// Consolas with letters of `letters` on rows of `row` pixels.
    pub fn new(letters: f32, row: f32, window: &Window) -> Self {
        let (system, scale) = (window.text_system(), window.scale_factor());
        let id = system.resolve_font(&font(t::MONO));
        let snap = |v: Pixels| px((f32::from(v) * scale).round().max(1.) / scale);
        let (letters, row) = (px(letters), snap(px(row)));
        let advance = system.advance(id, letters, '0').map(|a| a.width).unwrap_or(letters * 0.55);
        // The font says its descent below zero on Windows. Only the size of it counts.
        let (ascent, descent) = (system.ascent(id, letters), system.descent(id, letters).abs());
        Self { cell: size(snap(advance), row), letters, baseline: snap((row - ascent - descent) / 2. + ascent), scale }
    }

    /// How many columns and rows fit. Never less than the terminal can have.
    pub fn fit(&self, room: Size<Pixels>) -> (u16, u16) {
        let count = |room: Pixels, cell: Pixels, least: f32, most: f32| ((f32::from(room) / f32::from(cell) + 0.001).floor()).clamp(least, most) as u16;
        (count(room.width, self.cell.width, 2., 1000.), count(room.height, self.cell.height, 1., 500.))
    }

    /// The cell at a point from the corner of the grid. Outside it is the nearest one.
    pub fn cell_at(&self, at: Point<Pixels>, (columns, rows): (u16, u16)) -> CellPoint {
        let x = f32::from(at.x) / f32::from(self.cell.width);
        let y = f32::from(at.y) / f32::from(self.cell.height);
        let last = f32::from(columns.max(1)) - 1.;
        CellPoint { row: y.clamp(0., f32::from(rows.max(1)) - 1.) as u16, column: x.clamp(0., last) as u16, right_half: x > last + 1. || (x > 0. && x.fract() >= 0.5) }
    }

    fn x(&self, column: u16) -> Pixels {
        self.cell.width * f32::from(column)
    }

    pub fn cells(&self, row: u16, column: u16, columns: u16) -> Bounds<Pixels> {
        Bounds::new(point(self.x(column), self.cell.height * f32::from(row)), size(self.x(columns), self.cell.height))
    }
}

// ---------- a row that is laid out ----------

#[derive(Clone)]
struct Letter {
    column: u16,
    at: Point<Pixels>,
    font: FontId,
    glyph: GlyphId,
    size: Pixels,
    ink: Hsla,
    emoji: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub from: u16,
    pub to: u16,
    pub ink: Hsla,
}

/// What one row draws, from its own corner.
#[derive(Default)]
pub struct Drawn {
    letters: Vec<Letter>,
    frames: Vec<(u16, Rc<[Part]>, Hsla)>,
    behind: Vec<Band>,
    under: Vec<Band>,
    through: Vec<Band>,
}

/// Adds cells to the last band when they go on in the same colour.
fn join(bands: &mut Vec<Band>, from: u16, to: u16, ink: Hsla) {
    match bands.last_mut() {
        Some(last) if last.to == from && last.ink == ink => last.to = to,
        _ => bands.push(Band { from, to, ink }),
    }
}

pub struct Kept {
    cells: Vec<Cells>,
    hash: u64,
    drawn: Rc<Drawn>,
}

fn hash(cells: &[Cells]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for run in cells {
        (run.column, &run.text).hash(&mut hasher);
        run.style.hash(&mut hasher);
    }
    hasher.finish()
}

/// The rows of a new picture. Only a row that was nowhere in the last one is laid out.
fn keep(old: Vec<Kept>, rows: &[Row], mut draw: impl FnMut(&[Cells]) -> Drawn) -> Vec<Kept> {
    let mut places: Option<HashMap<u64, usize>> = None;
    let same = |kept: &Kept, row: &Row| kept.cells == row.runs;
    rows.iter()
        .enumerate()
        .map(|(n, row)| {
            if let Some(kept) = old.get(n).filter(|kept| same(kept, row)) {
                return Kept { cells: row.runs.clone(), hash: kept.hash, drawn: kept.drawn.clone() };
            }
            let hash = hash(&row.runs);
            let places = places.get_or_insert_with(|| old.iter().enumerate().map(|(n, kept)| (kept.hash, n)).collect());
            let drawn = match places.get(&hash).and_then(|n| old.get(*n)).filter(|kept| same(kept, row)) {
                Some(kept) => kept.drawn.clone(),
                None => Rc::new(draw(&row.runs)),
            };
            Kept { cells: row.runs.clone(), hash, drawn }
        })
        .collect()
}

// ---------- the grid ----------

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Face {
    bold: bool,
    italic: bool,
}

/// A character as the font draws it.
type Shape = Rc<[Letter]>;

pub struct Grid {
    pub measures: Measures,
    pub inks: Inks,
    /// Every character is shaped once: in a grid its neighbours do not change it.
    shapes: HashMap<(Face, char), Shape>,
    /// The same for characters with marks, and for wide ones.
    clusters: HashMap<(Face, u16, String), Shape>,
    frames: HashMap<char, Option<Rc<[Part]>>>,
    rows: Vec<Kept>,
}

impl Grid {
    pub fn new(measures: Measures) -> Self {
        Self { measures, inks: Inks::new(), shapes: HashMap::new(), clusters: HashMap::new(), frames: HashMap::new(), rows: Vec::new() }
    }

    /// Cached rows contain resolved colours. Keep glyph shapes when the palette changes.
    pub fn refresh_inks(&mut self) -> bool {
        if self.inks.behind == t::chrome() {
            return false;
        }
        self.inks = Inks::new();
        self.rows.clear();
        true
    }

    pub fn set(&mut self, rows: &[Row], window: &Window) {
        let old = std::mem::take(&mut self.rows);
        self.rows = keep(old, rows, |cells| self.draw(cells, window));
    }

    fn draw(&mut self, cells: &[Cells], window: &Window) -> Drawn {
        let mut drawn = Drawn::default();
        for run in cells {
            let (ink, behind) = self.inks.of(&run.style);
            let (ink, end) = (Hsla::from(ink), run.column + run.columns);
            if let Some(behind) = behind {
                join(&mut drawn.behind, run.column, end, behind.into());
            }
            if run.style.underline || run.style.link.is_some() {
                join(&mut drawn.under, run.column, end, ink);
            }
            if run.style.strikethrough {
                join(&mut drawn.through, run.column, end, ink);
            }
            let face = Face { bold: run.style.bold, italic: run.style.italic };
            let mut place = |column: u16, shape: &Shape| {
                let x = self.measures.x(column);
                drawn.letters.extend(shape.iter().map(|letter| Letter { column, at: point(letter.at.x + x, letter.at.y), ink, ..letter.clone() }));
            };
            if run.text.chars().count() != usize::from(run.columns) {
                let shape = self.clusters.entry((face, run.columns, run.text.clone())).or_insert_with(|| shape(&run.text, run.columns, face, &self.measures, window));
                place(run.column, shape);
                continue;
            }
            for (column, c) in (run.column..).zip(run.text.chars()) {
                if c == ' ' {
                    continue;
                }
                let frame = match c {
                    '\u{2500}'..='\u{259f}' => {
                        let Measures { cell, scale, .. } = self.measures;
                        let pixels = |v: Pixels| (f32::from(v) * scale).round() as i32;
                        self.frames.entry(c).or_insert_with(|| boxes::parts(c, pixels(cell.width), pixels(cell.height), scale.round().max(1.) as i32).map(Rc::from)).clone()
                    }
                    _ => None,
                };
                match frame {
                    Some(parts) => drawn.frames.push((column, parts, ink)),
                    None => place(column, self.shapes.entry((face, c)).or_insert_with(|| shape(c.encode_utf8(&mut [0; 4]), 1, face, &self.measures, window))),
                }
            }
        }
        drawn
    }

    /// Draws the rows from `corner` on. `selected` are the columns of each row that are.
    pub fn paint(&self, corner: Point<Pixels>, rows: &[Row], window: &mut Window) {
        let Measures { cell, scale, .. } = self.measures;
        let at = |n: usize| corner + point(px(0.), cell.height * n as f32);
        let band = |n: usize, band: &Band, y: Pixels, high: Pixels| Bounds::new(at(n) + point(self.measures.x(band.from), y), size(self.measures.x(band.to - band.from), high));
        window.paint_layer(|window| {
            for (n, row) in self.rows.iter().enumerate() {
                for behind in &row.drawn.behind {
                    window.paint_quad(fill(band(n, behind, px(0.), cell.height), behind.ink));
                }
            }
        });
        window.paint_layer(|window| {
            for (n, row) in rows.iter().enumerate() {
                if let Some(selected) = &row.selected {
                    let all = Band { from: selected.start, to: selected.end, ink: t::terminal_selection().into() };
                    window.paint_quad(fill(band(n, &all, px(0.), cell.height), all.ink));
                }
            }
        });
        let thin = px(scale.round().max(1.) / scale);
        window.paint_layer(|window| {
            for (n, row) in self.rows.iter().enumerate() {
                for (column, parts, ink) in &row.drawn.frames {
                    paint_frame(at(n) + point(self.measures.x(*column), px(0.)), parts, *ink, scale, window);
                }
                for under in &row.drawn.under {
                    window.paint_quad(fill(band(n, under, self.measures.baseline + thin * 2., thin), under.ink));
                }
                for letter in &row.drawn.letters {
                    paint_letter(at(n), letter, letter.ink, window);
                }
                for through in &row.drawn.through {
                    window.paint_quad(fill(band(n, through, self.measures.baseline - self.measures.letters * 0.25, thin), through.ink));
                }
            }
        });
    }

    /// Draws what is in a cell once more, in another colour: the one under a full cursor.
    pub fn paint_cell(&self, corner: Point<Pixels>, row: u16, column: u16, ink: Hsla, window: &mut Window) {
        let Some(kept) = self.rows.get(usize::from(row)) else { return };
        let at = corner + point(px(0.), self.measures.cell.height * f32::from(row));
        for letter in kept.drawn.letters.iter().filter(|letter| letter.column == column) {
            paint_letter(at, letter, ink, window);
        }
        for (column, parts, _) in kept.drawn.frames.iter().filter(|(at, ..)| *at == column) {
            paint_frame(at + point(self.measures.x(*column), px(0.)), parts, ink, self.measures.scale, window);
        }
    }

    /// Text that is being composed (an accent, an input method), over the cells from here on.
    /// Returns where it ends.
    pub fn paint_composing(&self, corner: Point<Pixels>, row: u16, column: u16, text: &str, window: &mut Window, cx: &mut App) -> Pixels {
        let ink = Hsla::from(self.inks.text);
        let line = UnderlineStyle { thickness: px(1.), color: Some(ink), wavy: false };
        let run = TextRun { len: text.len(), font: font(t::MONO), color: ink, background_color: None, underline: Some(line), strikethrough: None };
        let shaped = window.text_system().shape_line(text.to_string().into(), self.measures.letters, &[run], None);
        let at = corner + self.measures.cells(row, column, 0).origin;
        window.paint_layer(|window| window.paint_quad(fill(Bounds::new(at, size(shaped.width, self.measures.cell.height)), self.inks.behind)));
        let _ = window.paint_layer(|window| shaped.paint(at, self.measures.cell.height, TextAlign::Left, None, window, cx));
        at.x + shaped.width
    }
}

fn shape(text: &str, columns: u16, face: Face, measures: &Measures, window: &Window) -> Shape {
    let mut font = font(t::MONO);
    font.weight = if face.bold { t::WEIGHT_TERMINAL_BOLD } else { t::WEIGHT_TEXT };
    font.style = if face.italic { FontStyle::Italic } else { FontStyle::Normal };
    let run = TextRun { len: text.len(), font, color: Hsla::default(), background_color: None, underline: None, strikethrough: None };
    let wide = text.chars().count() == 1 || columns == 2;
    let room = measures.x(columns);
    let line = |letters: Pixels| window.text_system().shape_line(text.to_string().into(), letters, &[run.clone()], (!wide).then_some(measures.cell.width));
    let (mut letters, mut shaped) = (measures.letters, line(measures.letters));
    // A letter that another font had to give can be wider than its cells.
    if wide && shaped.width > room * 1.1 {
        letters = letters * (f32::from(room) / f32::from(shaped.width));
        shaped = line(letters);
    }
    let spare = if wide && columns == 2 { ((room - shaped.width) / 2.).max(px(0.)).round() } else { px(0.) };
    let place = |run: &ShapedRun| {
        let font = run.font_id;
        run.glyphs.iter().map(move |g| Letter { column: 0, at: point(g.position.x + spare, g.position.y + measures.baseline), font, glyph: g.id, size: letters, ink: Hsla::default(), emoji: g.is_emoji }).collect::<Vec<_>>()
    };
    shaped.runs.iter().flat_map(place).collect()
}

fn paint_letter(corner: Point<Pixels>, letter: &Letter, ink: Hsla, window: &mut Window) {
    let at = corner + letter.at;
    // A letter that cannot be drawn leaves its cell empty.
    let _ = if letter.emoji { window.paint_emoji(at, letter.font, letter.glyph, letter.size) } else { window.paint_glyph(at, letter.font, letter.glyph, letter.size, ink) };
}

fn paint_frame(corner: Point<Pixels>, parts: &[Part], ink: Hsla, scale: f32, window: &mut Window) {
    let to = |[x, y]: [f32; 2]| corner + point(px(x / scale), px(y / scale));
    let whole = |v: i32| px(v as f32 / scale);
    for part in parts {
        let mut line = PathBuilder::stroke(px(scale.round().max(1.) / scale));
        match *part {
            Part::Fill(x, y, w, h, strength) => {
                window.paint_quad(fill(Bounds::new(corner + point(whole(x), whole(y)), size(whole(w), whole(h))), ink.opacity(strength)));
                continue;
            }
            Part::Slant(from, end) => {
                line.move_to(to(from));
                line.line_to(to(end));
            }
            Part::Bend(from, over, end) => {
                line.move_to(to(from));
                line.curve_to(to(end), to(over));
            }
        }
        if let Ok(path) = line.build() {
            window.paint_path(path, ink);
        }
    }
}

// ---------- addresses ----------

/// The web address at a cell: the one a program attached, or one that is written there, also
/// over the end of a row. Only to copy it.
pub fn address_at(rows: &[Row], row: u16, column: u16) -> Option<String> {
    let at = usize::from(row);
    let here = rows.get(at)?;
    if let Some(link) = here.runs.iter().find(|run| (run.column..run.column + run.columns).contains(&column)).and_then(|run| run.style.link.as_ref()) {
        return Some(link.to_string());
    }
    let first = (0..at).rev().take_while(|n| rows[*n].wrapped).last().unwrap_or(at);
    let last = (at..rows.len()).find(|n| !rows[*n].wrapped).unwrap_or(rows.len() - 1);
    // One character for each column, with the place of the cell in it.
    let (mut line, mut place) = (Vec::new(), None);
    for (n, row) in rows.iter().enumerate().take(last + 1).skip(first) {
        let start = line.len();
        for run in &row.runs {
            line.resize(start + usize::from(run.column), ' ');
            line.extend(run.text.chars());
            line.resize(start + usize::from(run.column + run.columns), ' ');
        }
        if n == at {
            place = Some(start + usize::from(column)).filter(|place| *place < line.len());
        }
    }
    let place = place?;
    let outside = |c: &char| c.is_whitespace() || c.is_control() || "\"'`<>|│".contains(*c);
    if outside(&line[place]) {
        return None;
    }
    let from = line[..place].iter().rposition(outside).map_or(0, |n| n + 1);
    let to = line[place..].iter().position(outside).map_or(line.len(), |n| place + n);
    let word: String = line[from..to].iter().collect();
    let begin = ["https://", "http://"].iter().filter_map(|scheme| word.find(scheme)).min()?;
    let mut address = &word[begin..];
    // What ends a sentence is not part of the address, and a bracket only with its other half.
    while let Some(end) = address.chars().last() {
        let open = |a: char, b: char| address.matches(b).count() > address.matches(a).count();
        match end {
            '.' | ',' | ';' | ':' | '!' | '?' => {}
            ')' if open('(', ')') => {}
            ']' if open('[', ']') => {}
            _ => break,
        }
        address = &address[..address.len() - end.len_utf8()];
    }
    let begin = from + word[..begin].chars().count();
    let covers = (begin..begin + address.chars().count()).contains(&place);
    (covers && address.len() > "https://".len()).then(|| address.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn run(column: u16, text: &str, style: Style) -> Cells {
        Cells { column, columns: text.chars().count() as u16, text: text.into(), style }
    }
    fn row(text: &str) -> Row {
        Row { runs: vec![run(0, text, Style::default())], ..Row::default() }
    }
    fn measures() -> Measures {
        Measures { cell: size(px(8.), px(18.)), letters: px(14.), baseline: px(13.), scale: 1. }
    }

    #[test]
    fn changing_theme_invalidates_the_drawn_rows_once() {
        let mut system = crate::SystemPalette::default();
        system.observe(Some(false));
        t::set_appearance(t::Appearance::Dark);
        let mut grid = Grid::new(measures());
        for appearance in [t::Appearance::White, t::Appearance::Dark] {
            grid.rows = keep(Vec::new(), &[row("still running")], |_| Drawn::default());
            t::set_appearance(appearance);
            assert!(grid.refresh_inks());
            assert!(grid.rows.is_empty());
            assert_eq!(grid.inks.behind, t::chrome());
            assert_eq!(grid.inks.text, t::text());
            assert_eq!(grid.inks.palette, t::terminal_palette());
            assert!(!grid.refresh_inks());
            every_text_colour_can_be_read();
        }
        // Switching from Dark to Auto on a dark system keeps the cached rows.
        grid.rows = keep(Vec::new(), &[row("still running")], |_| Drawn::default());
        t::set_appearance(system.resolve(t::Appearance::Auto));
        assert!(!grid.refresh_inks());
        assert_eq!(grid.rows.len(), 1);
        system.observe(Some(true));
        t::set_appearance(system.resolve(t::Appearance::Auto));
        assert!(grid.refresh_inks());
        assert!(grid.rows.is_empty());
        assert!(!grid.refresh_inks());
        t::set_appearance(t::Appearance::default());
    }

    #[test]
    fn every_text_colour_can_be_read() {
        assert!(contrast(t::text(), t::chrome()) >= 4.5);
        for (n, colour) in t::terminal_palette().into_iter().enumerate().skip(1) {
            let found = contrast(colour, t::chrome());
            assert!(found >= 4.5, "colour {n} has {found:.2}");
        }
        // The formula itself: black on white is 21 to 1.
        assert!((contrast(gpui_kit::white().into(), gpui_kit::black().into()) - 21.).abs() < 0.01);
    }

    #[test]
    fn black_is_black_on_white_and_readable_on_the_background() {
        let inks = Inks::new();
        let style = |foreground, background| Style { foreground, background, ..Style::default() };
        // How the console of Windows 10 sends inverse text.
        let (ink, behind) = inks.of(&style(Colour::Indexed(0), Colour::Indexed(7)));
        assert_eq!((ink, behind), (inks.palette[0], Some(inks.palette[7])));
        let (ink, behind) = inks.of(&style(Colour::Indexed(0), Colour::Default));
        assert!(behind.is_none() && contrast(ink, t::chrome()) >= 4.5);
        for front in 0..16 {
            for back in 0..16 {
                let (ink, behind) = inks.of(&style(Colour::Indexed(front), Colour::Indexed(back)));
                assert!(contrast(ink, behind.unwrap()) >= 4.5, "{front} on {back}");
            }
        }
        // A colour of the program stays what it is.
        let own = Colour::Rgb(Rgb::new(40, 40, 40));
        assert_eq!(inks.of(&style(own, Colour::Default)).0, Rgba { r: 40. / 255., g: 40. / 255., b: 40. / 255., a: 1. });
    }

    #[test]
    fn inverse_swaps_and_dim_is_weaker() {
        let inks = Inks::new();
        let inverse = inks.of(&Style { inverse: true, ..Style::default() });
        assert_eq!(inverse, (t::chrome(), Some(t::text())));
        let dim = inks.of(&Style { dim: true, ..Style::default() }).0;
        assert!(contrast(dim, t::chrome()) < contrast(t::text(), t::chrome()) && contrast(dim, t::chrome()) > 3.);
    }

    #[test]
    fn a_point_is_in_a_cell() {
        let m = measures();
        let at = |x: f32, y: f32| m.cell_at(point(px(x), px(y)), (80, 24));
        let cell = |row, column, right_half| CellPoint { row, column, right_half };
        assert_eq!(at(0., 0.), cell(0, 0, false));
        assert_eq!(at(3.9, 17.9), cell(0, 0, false));
        assert_eq!(at(4., 18.), cell(1, 0, true));
        assert_eq!(at(8., 36.), cell(2, 1, false));
        // Outside it is the nearest cell, with the half that lies outside.
        assert_eq!(at(-20., -5.), cell(0, 0, false));
        assert_eq!(at(9000., 9000.), cell(23, 79, true));
        assert_eq!(m.fit(size(px(645.), px(437.))), (80, 24));
        assert_eq!(m.fit(size(px(3.), px(3.))), (2, 1));
    }

    #[test]
    fn neighbours_of_one_colour_are_one_band() {
        let (red, blue) = (Hsla::from(t::red()), Hsla::from(t::brand()));
        let mut bands = Vec::new();
        for (from, to, ink) in [(0, 2, red), (2, 5, red), (5, 6, blue), (8, 9, blue)] {
            join(&mut bands, from, to, ink);
        }
        assert_eq!(bands, [Band { from: 0, to: 5, ink: red }, Band { from: 5, to: 6, ink: blue }, Band { from: 8, to: 9, ink: blue }]);
    }

    #[test]
    fn a_row_is_laid_out_only_when_it_is_new() {
        let drawn = std::cell::RefCell::new(Vec::new());
        let next = |old, rows: &[Row]| {
            keep(old, rows, |cells| {
                drawn.borrow_mut().push(cells[0].text.clone());
                Drawn::default()
            })
        };
        let kept = next(vec![], &[row("a"), row("b"), row("c")]);
        assert_eq!(drawn.take(), ["a", "b", "c"]);
        let kept = next(kept, &[row("a"), row("b"), row("c")]);
        assert!(drawn.take().is_empty());
        // Everything moved up by one line.
        let kept = next(kept, &[row("b"), row("c"), row("d")]);
        assert_eq!(drawn.take(), ["d"]);
        // The selection and the wrap are not part of what is laid out, the colour is.
        let selected = Row { selected: Some(0..1), wrapped: true, ..row("b") };
        let red = Row { runs: vec![run(0, "c", Style { foreground: Colour::Indexed(1), ..Style::default() })], ..Row::default() };
        next(kept, &[selected, red, row("d")]);
        assert_eq!(drawn.take(), ["c"]);
    }

    #[test]
    fn an_address_is_found_where_it_is_written() {
        let rows = [row("see (https://example.com/a_(b)), or"), row("nothing http:// here")];
        let found = |column| address_at(&rows, 0, column);
        assert_eq!(found(5).as_deref(), Some("https://example.com/a_(b)"));
        assert_eq!(found(29).as_deref(), Some("https://example.com/a_(b)"));
        assert_eq!(found(30), None);
        assert_eq!(found(1), None);
        assert_eq!(found(200), None);
        assert_eq!(address_at(&rows, 1, 10), None);
        assert_eq!(address_at(&rows, 9, 0), None);
        // Over the end of a row.
        let long = [Row { wrapped: true, ..row("go https://exam") }, row("ple.com/x. Then")];
        assert_eq!(address_at(&long, 0, 5).as_deref(), Some("https://example.com/x"));
        assert_eq!(address_at(&long, 1, 2).as_deref(), Some("https://example.com/x"));
        assert_eq!(address_at(&long, 1, 12), None);
        // One that the program attached to other text.
        let linked = Row { runs: vec![run(2, "docs", Style { link: Some("https://example.com/docs".into()), ..Style::default() })], ..Row::default() };
        assert_eq!(address_at(&[linked], 0, 3).as_deref(), Some("https://example.com/docs"));
    }
}
