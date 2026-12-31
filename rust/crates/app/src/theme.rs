//! Every colour, size, radius and text style of the main window, by role, as written in
//! `rust/docs/UI.md`. Pages take what they need from here and never write a colour.
//!
//! All windows use the same saved appearance. Overlay opacity is independent.
#![allow(dead_code)]
use gpui_kit::{FontWeight, Hsla, Pixels, Rgba, Styled, px, rgb};

pub const FONT: &str = if cfg!(target_os = "macos") { ".SystemUIFont" } else { "Segoe UI" };
pub const MONO: &str = if cfg!(target_os = "macos") { "Menlo" } else { "Consolas" };

/// A colour at a strength between 0 and 1.
fn at(hex: u32, strength: f32) -> Rgba {
    Rgba { a: strength, ..rgb(hex) }
}

// The UI, including popovers and the overlay, renders on GPUI's main thread.
// Keep the role helpers free of window references, including in render callbacks.
pub use commit_bird_core::workbench::settings::Appearance;
thread_local! {
    static APPEARANCE: std::cell::Cell<Appearance> = std::cell::Cell::new(Appearance::default());
}

pub fn appearance() -> Appearance { APPEARANCE.get() }
pub fn set_appearance(value: Appearance) { APPEARANCE.set(value); }

// SystemPalette resolves Auto before rendering. Fall back to the original plum
// palette if a caller has no system reading yet.
fn choose(mode: Appearance, white: u32, dark: u32) -> Rgba {
    rgb(match mode {
        Appearance::White => white,
        Appearance::Dark | Appearance::Auto => dark,
    })
}

fn tone(white: u32, dark: u32) -> Rgba {
    choose(appearance(), white, dark)
}

fn soft(white: f32, dark: f32) -> Rgba {
    if appearance() == Appearance::White { at(0x35233d, white) } else { at(0xffffff, dark) }
}

// Surfaces also supply the previews, without changing the active theme.
pub fn chrome_for(mode: Appearance) -> Rgba { choose(mode, 0xf3f1f5, 0x161117) }
pub fn page_for(mode: Appearance) -> Rgba { choose(mode, 0xffffff, 0x201b22) }
pub fn brand_for(mode: Appearance) -> Rgba { choose(mode, 0x560e61, 0xffad00) }
pub fn chrome() -> Rgba { chrome_for(appearance()) }
pub fn page() -> Rgba { page_for(appearance()) }
pub fn panel() -> Rgba { tone(0xfaf9fb, 0x28222b) }
pub fn card() -> Rgba { tone(0xffffff, 0x302831) }
pub fn menu() -> Rgba { tone(0xffffff, 0x352d37) }
pub fn toast() -> Rgba { tone(0xf6f3f8, 0x382f39) }
pub fn input() -> Rgba { if appearance() == Appearance::White { rgb(0xffffff) } else { at(0, 0.16) } }
pub fn rail_button() -> Rgba { tone(0xe6e2eb, 0x251e29) }
pub fn secondary() -> Rgba { tone(0xedeaf0, 0x39303c) }
pub fn secondary_raised() -> Rgba { soft(0.08, 0.07) }
pub fn secondary_fill_hover() -> Rgba { tone(0xe1dce6, 0x463a48) }
pub fn secondary_fill_pressed() -> Rgba { tone(0xd8d1de, 0x504455) }
pub fn secondary_raised_hover() -> Rgba { soft(0.13, 0.12) }
pub fn secondary_raised_pressed() -> Rgba { soft(0.18, 0.16) }
pub fn scrim() -> Rgba { at(0x09050c, if appearance() == Appearance::White { 0.36 } else { 0.72 }) }

// States and lines
pub fn hover() -> Rgba { soft(0.065, 0.075) }
pub fn hover_strong() -> Rgba { soft(0.095, 0.105) }
pub fn selected() -> Rgba { soft(0.12, 0.13) }
pub fn divider() -> Rgba { soft(0.12, 0.085) }
pub fn message_hover() -> Rgba { soft(0.04, 0.04) }
pub fn border() -> Rgba { soft(0.21, 0.15) }
pub fn border_panel() -> Rgba { soft(0.12, 0.06) }
pub fn focus_ring() -> Rgba { tone(0x791b83, 0xffce73) }
pub fn input_focus() -> Rgba { brand() }
pub fn scroll_thumb() -> Rgba { tone(0x8e8494, 0x867989) }
pub fn button_edge() -> Rgba { soft(0.09, 0.08) }
pub fn transparent() -> Rgba { at(0, 0.) }
pub fn shadow() -> Rgba { at(0, if appearance() == Appearance::White { 0.14 } else { 0.24 }) }

// Text
pub fn strong() -> Rgba { tone(0x24182a, 0xfff9f0) }
pub fn text() -> Rgba { tone(0x2c2331, 0xf3edf4) }
pub fn help() -> Rgba { tone(0x514857, 0xc7bbc9) }
pub fn muted() -> Rgba { tone(0x615969, 0xb8abbc) }
pub fn listed_name() -> Rgba { tone(0x44394b, 0xd2c7d5) }
pub fn placeholder() -> Rgba { tone(0x6f6575, 0xb3a6b7) }
pub fn link() -> Rgba { tone(0x692274, 0xffc353) }
pub fn link_button() -> Rgba { link() }
pub fn link_button_hover() -> Rgba { tone(0x3f0248, 0xffdd95) }
pub fn on_fill() -> Rgba { rgb(0xffffff) }
pub fn on_brand() -> Rgba { tone(0xffffff, 0x321339) }

// Accents
pub fn brand() -> Rgba { brand_for(appearance()) }
pub fn brand_hover() -> Rgba { tone(0x681d74, 0xffc24d) }
pub fn brand_pressed() -> Rgba { tone(0x3f0248, 0xe39b0b) }
pub fn brand_disabled() -> Rgba { tone(0x986ca0, 0x987340) }
pub fn green_text() -> Rgba { tone(0x10613c, 0x77d49c) }
pub fn green() -> Rgba { tone(0x187649, 0x51bb81) }
pub fn save() -> Rgba { rgb(0x087843) }
pub fn save_hover() -> Rgba { rgb(0x006c37) }
pub fn save_pressed() -> Rgba { rgb(0x00592d) }
pub fn yellow() -> Rgba { tone(0x945700, 0xffbb39) }
pub fn yellow_text() -> Rgba { tone(0x794500, 0xffbf60) }
pub fn orange_text() -> Rgba { tone(0x923500, 0xff994d) }
pub fn red() -> Rgba { rgb(0xc92a38) }
pub fn red_hover() -> Rgba { rgb(0xb3262f) }
pub fn red_pressed() -> Rgba { rgb(0x971f28) }
pub fn red_text() -> Rgba { tone(0xa01222, 0xff908f) }
pub fn offline() -> Rgba { muted() }
pub fn switch_off() -> Rgba { soft(0.25, 0.19) }
pub fn switch_off_hover() -> Rgba { soft(0.32, 0.25) }
pub fn switch_off_pressed() -> Rgba { soft(0.38, 0.31) }
pub fn off_edge() -> Rgba { tone(0x776c7f, 0x978b9c) }
pub fn mention() -> Rgba { Rgba { a: 0.14, ..brand() } }
pub fn code() -> Rgba { soft(0.045, 0.04) }
pub fn code_border() -> Rgba { tone(0xd9d4de, 0x504253) }
pub fn code_comment() -> Rgba { muted() }
pub fn code_string() -> Rgba { tone(0x005d84, 0x9ecbff) }
pub fn code_number() -> Rgba { tone(0x844207, 0xf0b673) }
pub fn code_keyword() -> Rgba { tone(0x702b9f, 0xd6b3ff) }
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
pub const USER_PANEL: Pixels = px(48.);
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
    /// Centered heading on the empty meeting page.
    fn type_welcome(self) -> Self { self.text_size(px(32.)).line_height(px(40.)).font_weight(WEIGHT_NAME) }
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
    if appearance() == Appearance::White {
        return [0x161417, 0x9c1723, 0x145d36, 0x784309, 0x13478e, 0x67208d, 0x085962, 0x524957,
            0x685e6b, 0xb62634, 0x097145, 0x855300, 0x1856af, 0x862c97, 0x006775, 0x352e37].map(rgb);
    }
    [0x1d1d1f, 0xf87e7a, 0x5eb479, 0xea9800, 0x4d96ee, 0xc58af0, 0x3fb8c4, 0xc7c8ce, 0x96979e, 0xff9f9b, 0x84d49b, 0xfdb833, 0x8cbcff, 0xdcb0ff, 0x73dbe6, 0xfbfbfb].map(rgb)
}
/// What is selected with the mouse, behind the text.
pub fn terminal_selection() -> Rgba { Rgba { a: 0.21, ..brand() } }

// Overlay surfaces stay distinct to respect the user's opacity preference.
pub fn o_ink() -> Rgba { text() }
pub fn o_muted() -> Rgba { help() }
pub fn o_accent() -> Rgba { link() }
pub fn o_line() -> Rgba { divider() }
pub fn o_card_top() -> Rgba { tone(0xffffff, 0x352d37) }
pub fn o_card_bottom() -> Rgba { panel() }
pub fn o_card_border() -> Rgba { border() }
pub fn o_backdrop() -> Rgba { chrome() }
pub fn o_chip() -> Rgba { soft(0.07, 0.065) }
pub fn o_code() -> Rgba { if appearance() == Appearance::White { soft(0.06, 0.) } else { at(0, 0.38) } }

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
    fn previews_match_the_original_plum_and_white_palettes() {
        for (mode, sidebar, surface, accent) in [
            (Appearance::Dark, 0x161117, 0x201b22, 0xffad00),
            (Appearance::White, 0xf3f1f5, 0xffffff, 0x560e61),
        ] {
            set_appearance(mode);
            assert_eq!([chrome(), page(), brand()], [sidebar, surface, accent].map(rgb));
            assert_eq!([chrome_for(mode), page_for(mode), brand_for(mode)], [chrome(), page(), brand()]);
            assert_eq!(o_backdrop(), chrome());
            assert_eq!(o_card_bottom(), panel());
        }
        set_appearance(Appearance::default());
    }

    #[test]
    fn all_themes_keep_text_and_controls_visible() {
        for mode in [Appearance::White, Appearance::Auto, Appearance::Dark] {
            set_appearance(mode);
            for surface in [chrome(), page(), panel(), card(), toast(), o_card_top(), o_card_bottom()] {
                for ink in [text(), strong(), muted(), help(), link_button(), green_text(), red_text(), yellow_text()] {
                    assert!(contrast(ink, surface) >= 4.5, "{mode:?}: {ink:?} on {surface:?}");
                }
            }
            for fill in [brand(), brand_hover(), brand_pressed()] {
                assert!(contrast(on_brand(), fill) >= 4.5);
            }
            what_is_off_can_be_seen_on_every_surface();
        }
        set_appearance(Appearance::default());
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
