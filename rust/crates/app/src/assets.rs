//! Kite exports come from brand/kite/export.cjs. The rail supplies its own corner mask.
use std::sync::{Arc, OnceLock};
use gpui_kit::{Image, ImageFormat};
use crate::theme::{Appearance, appearance};

macro_rules! kite_bytes {
    ($mode:expr, $file:literal) => {{
        let png: &'static [u8] = match $mode {
            Appearance::Original => include_bytes!(concat!("../../../../brand/kite/icons/", $file)),
            Appearance::White => include_bytes!(concat!("../../../../brand/kite/icons/white/", $file)),
            Appearance::Dark => include_bytes!(concat!("../../../../brand/kite/icons/dark/", $file)),
        };
        png
    }};
}

// Cache by both file and appearance. Switching back reuses the same GPUI image.
macro_rules! kite {
    ($mode:expr, $file:literal) => {{
        static IMAGES: [OnceLock<Arc<Image>>; 3] = [const { OnceLock::new() }; 3];
        let choice = $mode;
        IMAGES[choice as usize].get_or_init(|| {
            Arc::new(Image::from_bytes(ImageFormat::Png, kite_bytes!(choice, $file).to_vec()))
        }).clone()
    }};
}

/// The untiled mark for the Meeting page and overlay, using the same colors as the app tiles.
pub fn kite_bird() -> Arc<Image> {
    static BIRDS: [OnceLock<Arc<Image>>; 3] = [const { OnceLock::new() }; 3];
    let choice = appearance();
    BIRDS[choice as usize].get_or_init(|| {
        let master = include_str!("../../../../brand/kite/bird.svg");
        let svg = match choice {
            Appearance::Original => master.to_owned(),
            Appearance::Dark => master.replace("#FFAD00", "#FFC35A"),
            Appearance::White => master.replace("#FFAD00", "#D46B00").replace("#FFF2DC", "#3F0248"),
        };
        Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
    }).clone()
}

pub fn kite_wordmark() -> Arc<Image> {
    static MARKS: [OnceLock<Arc<Image>>; 3] = [const { OnceLock::new() }; 3];
    let choice = appearance();
    MARKS[choice as usize].get_or_init(|| {
        let svg = if choice == Appearance::White {
            include_bytes!("../../../../brand/kite/wordmark.svg").as_slice()
        } else {
            include_bytes!("../../../../brand/kite/wordmark-light.svg").as_slice()
        };
        Arc::new(Image::from_bytes(ImageFormat::Svg, svg.to_vec()))
    }).clone()
}

pub fn preview(mode: Appearance) -> Arc<Image> {
    kite!(mode, "kite-64.png")
}

pub fn app_tile(scale: f32) -> Arc<Image> {
    if scale > 1. { kite!(appearance(), "tile-88.png") } else { kite!(appearance(), "tile-44.png") }
}

pub fn app_mark(in_message: bool, scale: f32) -> Arc<Image> {
    match (in_message, scale > 1.) {
        (false, false) => kite!(appearance(), "kite-18.png"),
        (false, true) => kite!(appearance(), "kite-18@2x.png"),
        (true, false) => kite!(appearance(), "kite-30.png"),
        (true, true) => kite!(appearance(), "kite-60.png"),
    }
}

#[cfg(windows)]
pub fn window_icon_png() -> &'static [u8] {
    kite_bytes!(appearance(), "kite-128.png")
}

pub fn tray_icon_png() -> &'static [u8] {
    kite_bytes!(appearance(), "kite-16@2x.png")
}

/// Unmodified Codex Windows app icons, shared with the site. See brand/providers.
pub fn codex_mark(black: bool) -> Arc<Image> {
    static ICONS: [OnceLock<Arc<Image>>; 2] = [const { OnceLock::new() }; 2];
    ICONS[black as usize].get_or_init(|| {
        let bytes: &[u8] = if black {
            include_bytes!("../../../../brand/providers/codex-black.png")
        } else {
            include_bytes!("../../../../brand/providers/codex-white.png")
        };
        Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
    }).clone()
}
