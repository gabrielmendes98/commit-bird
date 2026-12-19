//! Every colour, size, radius and text style of the main window, by role, as written in
//! `rust/docs/UI.md`. Pages take what they need from here and never write a colour.
//!
//! The floating overlay is not part of this: its colours are the `o_*` functions at the end
//! and its controls live in `ui/overlay_kit.rs`. Nothing above them reaches the overlay.
#![allow(dead_code)]
use gpui_kit::{App, BorrowAppContext as _, FontWeight, Global, Hsla, Pixels, Rgba, Styled, px, rgb, rgba};

pub const FONT: &str = "Segoe UI";
pub const MONO: &str = "Consolas";

/// A colour at a strength between 0 and 1, as the contract writes it ("#97979f at 12%").
fn at(hex: u32, strength: f32) -> Rgba {
    Rgba { a: strength, ..rgb(hex) }
}

// ---------- surfaces ----------

/// Title bar, rail, sidebar, settings navigation, and the columns of the Board.
pub fn chrome() -> Rgba { rgb(0x121214) }
/// Page, header, people column.
pub fn page() -> Rgba { rgb(0x1a1a1e) }
/// User panel, composer, settings content.
pub fn panel() -> Rgba { rgb(0x202024) }
/// Card, dialog, embed.
pub fn card() -> Rgba { rgb(0x242429) }
/// Menu and tooltip.
pub fn menu() -> Rgba { rgb(0x28282d) }
/// Unsaved bar, message, toast.
pub fn toast() -> Rgba { rgb(0x2c2d32) }
/// An input: darker than whatever it lies on.
pub fn input() -> Rgba { at(0x000000, 0.12) }
/// A button of the rail that is not selected.
pub fn rail_button() -> Rgba { rgb(0x1d1d1f) }
/// Secondary button on the page and in settings.
pub fn secondary() -> Rgba { rgb(0x2a2a2e) }
/// Secondary button on a dialog, a card, a bar or a banner: light over the surface, within one
/// level of #323237 on a dialog, so that it stands out on each of them.
pub fn secondary_raised() -> Rgba { at(0xffffff, 0.0665) }
pub fn secondary_fill_hover() -> Rgba { rgb(0x36363b) }
pub fn secondary_fill_pressed() -> Rgba { rgb(0x3e3e44) }
pub fn secondary_raised_hover() -> Rgba { at(0xffffff, 0.116) }
pub fn secondary_raised_pressed() -> Rgba { at(0xffffff, 0.158) }
/// What lies over the window behind a dialog.
pub fn scrim() -> Rgba { at(0x000000, 0.72) }

// ---------- states and lines ----------

/// A row under the pointer.
pub fn hover() -> Rgba { at(0x97979f, 0.12) }
/// A row of a menu under the pointer, and a pressed row.
pub fn hover_strong() -> Rgba { at(0x97979f, 0.16) }
/// The selected row.
pub fn selected() -> Rgba { at(0x97979f, 0.20) }
/// A line between columns, rows and sections.
pub fn divider() -> Rgba { at(0x97979f, 0.12) }
/// A message under the pointer: less than a row, because it is large.
pub fn message_hover() -> Rgba { at(0x97979f, 0.06) }
/// The edge of a control, dialog or embed.
pub fn border() -> Rgba { at(0x97979f, 0.20) }
/// The edge of a floating panel (user panel, composer).
pub fn border_panel() -> Rgba { at(0x97979f, 0.04) }
/// The ring around what the keyboard is on.
pub fn focus_ring() -> Rgba { rgb(0x6aa8f4) }
/// The edge of the input that has the cursor.
pub fn input_focus() -> Rgba { brand() }
pub fn scroll_thumb() -> Rgba { rgb(0x666770) }
/// The edge of a filled button, so it reads on any surface.
pub fn button_edge() -> Rgba { at(0xffffff, 0.08) }
pub fn transparent() -> Rgba { at(0x000000, 0.) }
/// The shadow under menus, dialogs and messages.
pub fn shadow() -> Rgba { at(0x000000, 0.24) }

// ---------- text ----------

/// Titles, selected and unread rows.
pub fn strong() -> Rgba { rgb(0xfbfbfb) }
/// Normal text.
pub fn text() -> Rgba { rgb(0xefeff1) }
/// Help text and navigation.
pub fn help() -> Rgba { rgb(0xabacb2) }
/// Muted text, time, rows that are not selected.
pub fn muted() -> Rgba { rgb(0x96979e) }
/// Names in a list that is all there is to read: the pages of the settings, changed files.
pub fn listed_name() -> Rgba { rgb(0xc4c4cb) }
pub fn placeholder() -> Rgba { rgb(0x8f9097) }
pub fn link() -> Rgba { rgb(0x4d96ee) }
/// A button that looks like a link.
pub fn link_button() -> Rgba { rgb(0x8ca0fd) }
pub fn link_button_hover() -> Rgba { rgb(0xa9b7ff) }
/// Text on a filled button, count or picture.
pub fn on_fill() -> Rgba { rgb(0xffffff) }

// ---------- accents ----------

/// Main button, switch on, checked.
pub fn brand() -> Rgba { rgb(0x5865f2) }
pub fn brand_hover() -> Rgba { rgb(0x4452bb) }
pub fn brand_pressed() -> Rgba { rgb(0x3a48a3) }
pub fn brand_disabled() -> Rgba { rgb(0x3e458d) }
/// Running, saved, ready.
pub fn green_text() -> Rgba { rgb(0x5eb479) }
pub fn green() -> Rgba { rgb(0x3d9e60) }
pub fn save() -> Rgba { rgb(0x008545) }
pub fn save_hover() -> Rgba { rgb(0x006c37) }
pub fn save_pressed() -> Rgba { rgb(0x00592d) }
/// Needs a look.
pub fn yellow() -> Rgba { rgb(0xfdb833) }
pub fn yellow_text() -> Rgba { rgb(0xea9800) }
/// Danger and counts.
pub fn red() -> Rgba { rgb(0xd22d39) }
pub fn red_hover() -> Rgba { rgb(0xb3262f) }
pub fn red_pressed() -> Rgba { rgb(0x971f28) }
pub fn red_text() -> Rgba { rgb(0xf87e7a) }
pub fn offline() -> Rgba { rgb(0x9d9ea5) }
/// The track of a switch that is off: a grey lighter than what it lies on.
pub fn switch_off() -> Rgba { at(0x97979f, 0.24) }
pub fn switch_off_hover() -> Rgba { at(0x97979f, 0.30) }
pub fn switch_off_pressed() -> Rgba { at(0x97979f, 0.36) }
/// The edge of a switch, checkbox or radio that is off.
/// 3:1 on the page, the panel, a card, a bar, and a row of choices on a card.
pub fn off_edge() -> Rgba { rgb(0x7f808a) }
/// A mention, and a chip that is ours.
pub fn mention() -> Rgba { at(0x5865f2, 0.24) }
pub fn code() -> Rgba { at(0x5865f2, 0.08) }
pub fn code_border() -> Rgba { rgb(0x373845) }
/// The parts of a line of code. None is red or green: those say what a diff removed and added.
pub fn code_comment() -> Rgba { rgb(0x9b9ca4) }
pub fn code_string() -> Rgba { rgb(0x9ecbff) }
pub fn code_number() -> Rgba { rgb(0xf0b673) }
pub fn code_keyword() -> Rgba { rgb(0xc3a6ff) }
/// The close button of the window under the pointer (Windows' own red).
pub fn close_hover() -> Rgba { rgb(0xc42b1c) }

/// A wash of an accent behind a banner or a mark.
pub fn wash(accent: Rgba) -> Rgba { Rgba { a: 0.10, ..accent } }
/// The same for a tag, where the word must carry on a small surface.
pub fn tag(accent: Rgba) -> Rgba { Rgba { a: 0.16, ..accent } }
/// The edge that goes with [`wash`].
pub fn wash_border(accent: Rgba) -> Rgba { Rgba { a: 0.32, ..accent } }

/// The colours a picture without an image can have. All carry white initials.
const PICTURES: [u32; 14] = [0xb24d42, 0x865eb3, 0xb84a72, 0x277b70, 0x9e6320, 0x5b782f, 0x4e54a7, 0x4073ae, 0x1d6776, 0xa250a0, 0x2d744c, 0x796619, 0x793e84, 0x794f39];

/// The colour of a name: always the same one for the same name, on every page.
pub fn picture(name: &str) -> Rgba {
    let sum = name.to_lowercase().bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    // Names that are alike differ in the high bits of the sum, so those are added to the low ones.
    rgb(PICTURES[(sum ^ (sum >> 16)) as usize % PICTURES.len()])
}

// ---------- sizes ----------

pub const RADIUS_4: Pixels = px(4.);
pub const RADIUS_8: Pixels = px(8.);
pub const RADIUS_12: Pixels = px(12.);
pub const RADIUS_16: Pixels = px(16.);

pub const WINDOW: (f32, f32) = (1280., 800.);
pub const WINDOW_MIN: (f32, f32) = (940., 620.);
pub const TITLE_BAR: Pixels = px(32.);
/// The rail without the line at its right edge; the sidebar starts one pixel later.
pub const RAIL: Pixels = px(76.);
pub const SIDEBAR: Pixels = px(250.);
pub const HEADER: Pixels = px(48.);
/// The people column, and the window width under which it closes.
pub const PEOPLE: Pixels = px(264.);
pub const PEOPLE_FROM: Pixels = px(1100.);
pub const COMPOSER: Pixels = px(56.);
pub const USER_PANEL: Pixels = px(56.);
/// The gap between a floating panel and the edge of the window.
pub const FLOAT: Pixels = px(8.);
pub const RAIL_BUTTON: Pixels = px(44.);
pub const ROW: Pixels = px(32.);
/// Rows follow each other every 33 px: 32 and a gap of 1.
pub const ROW_GAP: Pixels = px(1.);
pub const MENU_ROW: Pixels = px(34.);
pub const BUTTON: Pixels = px(32.);
pub const BUTTON_LARGE: Pixels = px(40.);
pub const INPUT: Pixels = px(40.);
pub const DIALOG: Pixels = px(480.);
pub const SETTINGS: Pixels = px(660.);
pub const UNSAVED: Pixels = px(54.);
pub const TABLE_ROW: Pixels = px(61.);
pub const PEOPLE_ROW: Pixels = px(42.);
/// The space between the edge of a page and what is on it.
pub const PAGE_PAD: Pixels = px(16.);

// ---------- text styles ----------

/// The weights, by what the words are. Segoe UI has a 400 and a 600 and nothing between: a 500 is
/// drawn as Semibold and looks too heavy. A test keeps raw weights out of `ui/`, so change one here.
///
/// Messages, help, descriptions, times, names of a group in the sidebar: 400.
pub const WEIGHT_TEXT: FontWeight = FontWeight::NORMAL;
/// Rows of the sidebar, of lists and of menus, selected or not: 400. Only the colour changes.
pub const WEIGHT_ROW: FontWeight = FontWeight::NORMAL;
/// A row that is unread or waits for the person, and a warning in a text: 600.
pub const WEIGHT_ATTENTION: FontWeight = FontWeight::SEMIBOLD;
/// Names of pages, sections, cards, fields and people: 600.
pub const WEIGHT_NAME: FontWeight = FontWeight::SEMIBOLD;
/// The word on a button: 600.
pub const WEIGHT_BUTTON: FontWeight = FontWeight::SEMIBOLD;
/// Tags and counts: 600.
pub const WEIGHT_TAG: FontWeight = FontWeight::SEMIBOLD;
/// Bold text of a program in a terminal. Consolas has no weight between this and normal.
pub const WEIGHT_TERMINAL_BOLD: FontWeight = FontWeight::BOLD;

/// The text styles of the contract, for anything that can be styled:
/// `div().type_body().child("Hello")`. They set size, line height and weight, never a colour.
pub trait TypeStyles: Styled + Sized {
    /// 24/30 semibold: the title of an empty page or a large dialog.
    fn type_display(self) -> Self { self.text_size(px(24.)).line_height(px(30.)).font_weight(WEIGHT_NAME) }
    /// 20/24 semibold: the title of a dialog or a section of settings.
    fn type_title(self) -> Self { self.text_size(px(20.)).line_height(px(24.)).font_weight(WEIGHT_NAME) }
    /// 16/20 semibold: section titles, names, the title in the header.
    fn type_heading(self) -> Self { self.text_size(px(16.)).line_height(px(20.)).font_weight(WEIGHT_NAME) }
    /// 16/22: messages and rows.
    fn type_body(self) -> Self { self.text_size(px(16.)).line_height(px(22.)).font_weight(WEIGHT_TEXT) }
    /// 14/18: help text, navigation, buttons.
    fn type_label(self) -> Self { self.text_size(px(14.)).line_height(px(18.)).font_weight(WEIGHT_TEXT) }
    /// 12/16: time, tags, category headers.
    fn type_small(self) -> Self { self.text_size(px(12.)).line_height(px(16.)).font_weight(WEIGHT_TEXT) }
    /// One line that ends in dots when there is no room. `truncate` also clips, which takes the tails
    /// of g and y: the lines of the contract are lower than the letters of Segoe UI.
    fn cut(self) -> Self { self.min_w_0().whitespace_nowrap().text_ellipsis() }
    /// One line of 14 or 16 in the middle of a control or beside an icon. Segoe UI has its capitals
    /// one pixel under the middle of their line, so the line goes up by that.
    fn in_middle(self) -> Self { self.relative().top(px(-1.)) }
    /// Consolas 14/18.
    fn type_code(self) -> Self { self.font_family(MONO).text_size(px(14.)).line_height(px(18.)).font_weight(WEIGHT_TEXT) }
}

impl<T: Styled + Sized> TypeStyles for T {}

// ---------- the terminal ----------

/// The 16 colours a program in a terminal names: black, red, green, yellow, blue, magenta, cyan,
/// white, and the same ones bright. All but black can be read as text on [`chrome`].
pub fn terminal_palette() -> [Rgba; 16] {
    [0x1d1d1f, 0xf87e7a, 0x5eb479, 0xea9800, 0x4d96ee, 0xc58af0, 0x3fb8c4, 0xc7c8ce, 0x96979e, 0xff9f9b, 0x84d49b, 0xfdb833, 0x8cbcff, 0xdcb0ff, 0x73dbe6, 0xfbfbfb].map(rgb)
}
/// What is selected with the mouse, behind the text.
pub fn terminal_selection() -> Rgba { at(0x5865f2, 0.45) }

// ---------- the component library ----------

/// The colours gpui-component's text fields take from its one global theme. The overlay reads
/// the same theme, so the main window puts its own in only while it draws itself.
struct Lent(Hsla, Hsla, Hsla);
impl Global for Lent {}

/// At the start of a frame of the main window: its placeholder, cursor and selection colours.
pub fn lend_fields(cx: &mut App) {
    use gpui_kit::component::Theme;
    if cx.has_global::<Lent>() {
        return;
    }
    let theme = Theme::global_mut(cx);
    let kept = Lent(theme.muted_foreground, theme.caret, theme.selection);
    theme.muted_foreground = placeholder().into();
    theme.caret = text().into();
    theme.selection = at(0x5865f2, 0.45).into();
    cx.set_global(kept);
}

/// At the end of that frame: everything as the overlay knows it.
pub fn return_fields(cx: &mut App) {
    use gpui_kit::component::Theme;
    if !cx.has_global::<Lent>() {
        return;
    }
    let Lent(muted, caret, selection) = cx.remove_global::<Lent>();
    cx.update_global::<Theme, _>(|theme, _| {
        theme.muted_foreground = muted;
        theme.caret = caret;
        theme.selection = selection;
    });
}

// ---------- the overlay, frozen ----------

// The override layer at the end of overlay.css. Only `ui/overlay*.rs` use these.
pub fn o_ink() -> Rgba { rgb(0xf0eeec) }
pub fn o_muted() -> Rgba { rgb(0xb4afab) }
pub fn o_accent() -> Rgba { rgb(0x61b9ed) }
pub fn o_line() -> Rgba { rgba(0xffffff17) }
pub fn o_card_top() -> Rgba { rgb(0x434141) }
pub fn o_card_bottom() -> Rgba { rgb(0x343333) }
pub fn o_card_border() -> Rgba { rgba(0xffffff24) }
pub fn o_backdrop() -> Rgba { rgb(0x20262e) }

pub fn with_alpha(color: Rgba, alpha: f32) -> Hsla {
    let mut c: Hsla = color.into();
    c.a *= alpha;
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A colour as it looks on another one.
    fn over(top: Rgba, under: Rgba) -> Rgba {
        let mix = |t: f32, u: f32| t * top.a + u * (1. - top.a);
        Rgba { r: mix(top.r, under.r), g: mix(top.g, under.g), b: mix(top.b, under.b), a: 1. }
    }

    /// The contrast of WCAG: 4.5 for words, 3 for the edge of a control.
    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let part = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let light = |c: Rgba| 0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b) + 0.05;
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn a_name_always_has_the_same_colour() {
        assert_eq!(picture("Acme-Tools"), picture("acme-tools"));
        let names = ["acme-tools", "globex", "lena-fischer", "octo-labs", "Personal"];
        for (n, name) in names.iter().enumerate() {
            assert!(names[..n].iter().all(|other| picture(other) != picture(name)), "{name} looks like another one");
        }
    }

    #[test]
    fn white_letters_can_be_read_on_every_picture() {
        for (n, color) in PICTURES.iter().enumerate() {
            assert!(contrast(rgb(*color), on_fill()) >= 4.5, "{color:06x}");
            assert!(!PICTURES[..n].contains(color), "{color:06x} is there twice");
        }
    }

    #[test]
    fn what_is_off_can_be_seen_on_every_surface() {
        for surface in [page(), panel(), card(), toast(), over(hover(), card())] {
            assert!(contrast(off_edge(), surface) >= 3., "{surface:?}");
            assert!(contrast(over(switch_off(), surface), surface) >= 1.3, "{surface:?}");
        }
    }
}
