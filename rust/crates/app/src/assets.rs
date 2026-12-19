//! Embedded images.
use std::sync::{Arc, OnceLock};

use gpui_kit::{Image, ImageFormat};

static ICON: OnceLock<Arc<Image>> = OnceLock::new();

/// The app icon (`build/icon.png`, shown as `../assets/app.png` in the original).
pub fn app_icon() -> Arc<Image> {
    ICON.get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../../../../build/icon.png").to_vec()))).clone()
}

/// The icon as a whole tile of 44 with square corners, for the rail, which rounds them. One
/// picture for a screen at 100%, one of twice the size for the others.
pub fn app_tile(scale: f32) -> Arc<Image> {
    static TILES: [OnceLock<Arc<Image>>; 2] = [const { OnceLock::new() }; 2];
    let sharp = usize::from(scale > 1.);
    let bytes: &[u8] = if sharp == 0 { include_bytes!("../assets/tile-44.png") } else { include_bytes!("../assets/tile-88.png") };
    TILES[sharp].get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))).clone()
}

pub fn app_icon_png() -> &'static [u8] {
    include_bytes!("../../../../build/icon.png")
}

/// The tray icon: the app icon (Windows shows colour tray icons).
pub fn tray_icon_png() -> &'static [u8] {
    include_bytes!("../../../../build/icon.png")
}
