//! Commit Bird exports come from brand/commit-bird/export.cjs. The rail supplies its own corner mask.
use std::sync::{Arc, OnceLock};
use gpui_kit::{Image, ImageFormat};
use crate::theme::{Appearance, appearance};

macro_rules! commit_bird_bytes {
    ($mode:expr, $file:literal) => {{
        let png: &'static [u8] = match $mode {
            Appearance::Original => include_bytes!(concat!("../../../../brand/commit-bird/icons/", $file)),
            Appearance::White => include_bytes!(concat!("../../../../brand/commit-bird/icons/white/", $file)),
            Appearance::Dark => include_bytes!(concat!("../../../../brand/commit-bird/icons/dark/", $file)),
        };
        png
    }};
}

// Cache by both file and appearance. Switching back reuses the same GPUI image.
macro_rules! commit_bird {
    ($mode:expr, $file:literal) => {{
        static IMAGES: [OnceLock<Arc<Image>>; 3] = [const { OnceLock::new() }; 3];
        let choice = $mode;
        IMAGES[choice as usize].get_or_init(|| {
            Arc::new(Image::from_bytes(ImageFormat::Png, commit_bird_bytes!(choice, $file).to_vec()))
        }).clone()
    }};
}

/// The untiled mark for the Meeting page and overlay, using the same colors as the app tiles.
pub fn brand_bird() -> Arc<Image> {
    static BIRDS: [OnceLock<Arc<Image>>; 3] = [const { OnceLock::new() }; 3];
    let choice = appearance();
    BIRDS[choice as usize].get_or_init(|| {
        let master = include_str!("../../../../brand/commit-bird/bird.svg");
        let svg = match choice {
            Appearance::Original => master.to_owned(),
            Appearance::Dark => master.replace("#FFAD00", "#FFC35A"),
            Appearance::White => master.replace("#FFAD00", "#D46B00").replace("#FFF2DC", "#3F0248"),
        };
        Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
    }).clone()
}

pub fn commit_bird_wordmark() -> Arc<Image> {
    static MARKS: [OnceLock<Arc<Image>>; 3] = [const { OnceLock::new() }; 3];
    let choice = appearance();
    MARKS[choice as usize].get_or_init(|| {
        let svg = if choice == Appearance::White {
            include_bytes!("../../../../brand/commit-bird/wordmark.svg").as_slice()
        } else {
            include_bytes!("../../../../brand/commit-bird/wordmark-light.svg").as_slice()
        };
        Arc::new(Image::from_bytes(ImageFormat::Svg, svg.to_vec()))
    }).clone()
}

pub fn preview(mode: Appearance) -> Arc<Image> {
    commit_bird!(mode, "commit-bird-64.png")
}

pub fn app_tile(scale: f32) -> Arc<Image> {
    if scale > 1. { commit_bird!(appearance(), "tile-88.png") } else { commit_bird!(appearance(), "tile-44.png") }
}

pub fn app_mark(in_message: bool, scale: f32) -> Arc<Image> {
    match (in_message, scale > 1.) {
        (false, false) => commit_bird!(appearance(), "commit-bird-18.png"),
        (false, true) => commit_bird!(appearance(), "commit-bird-18@2x.png"),
        (true, false) => commit_bird!(appearance(), "commit-bird-30.png"),
        (true, true) => commit_bird!(appearance(), "commit-bird-60.png"),
    }
}

#[cfg(windows)]
pub fn window_icon_png() -> &'static [u8] {
    commit_bird_bytes!(appearance(), "commit-bird-128.png")
}

pub fn tray_icon_png() -> &'static [u8] {
    commit_bird_bytes!(appearance(), "commit-bird-16@2x.png")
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
