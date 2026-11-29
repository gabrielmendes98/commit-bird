//! Colour and size tokens ported from `src/application/app.css` and `src/overlay/overlay.css`.
#![allow(dead_code)]
use gpui_kit::{Hsla, Rgba, rgb, rgba};

pub const FONT: &str = "Segoe UI";
pub const MONO: &str = "Consolas";

// Workspace (`:root` in app.css).
pub fn ink() -> Rgba { rgb(0xeeedeb) }
pub fn surface() -> Rgba { rgb(0x272525) }
pub fn sidebar() -> Rgba { rgb(0x2e2b2a) }
pub fn muted() -> Rgba { rgb(0xa39e9b) }
pub fn line() -> Rgba { rgb(0x403b39) }
pub fn accent() -> Rgba { rgb(0x2699d9) }
pub fn accent_hover() -> Rgba { rgb(0x37abea) }
pub fn focus_ring() -> Rgba { rgb(0x42aeec) }
pub fn card() -> Rgba { rgb(0x2d2a29) }
pub fn settings_card() -> Rgba { rgb(0x2d2a28) }
pub fn secondary_bg() -> Rgba { rgb(0x393533) }
pub fn secondary_hover() -> Rgba { rgb(0x45403c) }
pub fn secondary_border() -> Rgba { rgb(0x534b47) }
pub fn secondary_text() -> Rgba { rgb(0xe6dfdb) }
pub fn text_button() -> Rgba { rgb(0xbcb4af) }
pub fn kbd() -> Rgba { rgb(0xa9a19c) }
pub fn kbd_on_primary() -> Rgba { rgb(0xd4efff) }
pub fn input_bg() -> Rgba { rgb(0x37322e) }
pub fn input_border() -> Rgba { rgb(0x504841) }
pub fn input_text() -> Rgba { rgb(0xeee7e1) }
pub fn placeholder() -> Rgba { rgb(0x958a81) }
pub fn label_small() -> Rgba { rgb(0xa5988d) }
pub fn nav_text() -> Rgba { rgb(0xb5afac) }
pub fn nav_icon() -> Rgba { rgb(0xc6c0bc) }
pub fn nav_hover() -> Rgba { rgb(0x383433) }
pub fn nav_label() -> Rgba { rgb(0x827c78) }
pub fn count_bg() -> Rgba { rgb(0x48413d) }
pub fn count_text() -> Rgba { rgb(0xcbc4c0) }
pub fn footer_text() -> Rgba { rgb(0xaaa39f) }
pub fn footer_small() -> Rgba { rgb(0x837c77) }
pub fn dot_ready() -> Rgba { rgb(0x9cba9c) }
pub fn dot_listening() -> Rgba { rgb(0xeaac71) }
pub fn titlebar_text() -> Rgba { rgb(0xe4dfdc) }
pub fn privacy_label() -> Rgba { rgb(0x8d8581) }
pub fn eyebrow() -> Rgba { rgb(0x8c8580) }
pub fn waveform_bg() -> Rgba { rgb(0x373330) }
pub fn waveform_bar() -> Rgba { rgb(0xc5bcb6) }
pub fn reply_empty() -> Rgba { rgb(0x918983) }
pub fn conversation_q() -> Rgba { rgb(0xd1c4bb) }
pub fn inline_check() -> Rgba { rgb(0xc2b7ae) }
pub fn banner_bg() -> Rgba { rgb(0x393126) }
pub fn banner_border() -> Rgba { rgb(0x60513d) }
pub fn banner_text() -> Rgba { rgb(0xd6c3a5) }
pub fn banner_button() -> Rgba { rgb(0xdfcfb8) }
pub fn warning_text() -> Rgba { rgb(0xc5b397) }
pub fn warning_bg() -> Rgba { rgb(0x353026) }
pub fn warning_border() -> Rgba { rgb(0x544a39) }
pub fn notice_bg() -> Rgba { rgb(0x423b35) }
pub fn notice_error_bg() -> Rgba { rgb(0x573a30) }
pub fn notice_text() -> Rgba { rgb(0xf0e5dc) }
pub fn notice_border() -> Rgba { rgb(0x635347) }
pub fn badge_bg() -> Rgba { rgb(0x34362e) }
pub fn badge_border() -> Rgba { rgb(0x4c4940) }
pub fn badge_text() -> Rgba { rgb(0xb9c3a8) }
pub fn file_row() -> Rgba { rgb(0x302d2b) }
pub fn file_icon_bg() -> Rgba { rgb(0x403a36) }
pub fn file_icon_text() -> Rgba { rgb(0xd2c8c1) }
pub fn file_error() -> Rgba { rgb(0xe9b7a1) }
// Danger: the error text above, the error notice's background and a border between it and
// the notice's own.
pub fn danger_text() -> Rgba { rgb(0xe9b7a1) }
pub fn danger_bg() -> Rgba { rgb(0x573a30) }
pub fn danger_border() -> Rgba { rgb(0x7a5143) }

// Overlay (the override layer at the end of overlay.css).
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
