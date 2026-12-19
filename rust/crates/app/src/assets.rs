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

/// The icon at 18 for the title bar and at 30 for a message, from pictures of just that size: scaled
/// down from the large one by the window, its edges are jagged.
pub fn app_mark(in_message: bool, scale: f32) -> Arc<Image> {
    static MARKS: [OnceLock<Arc<Image>>; 4] = [const { OnceLock::new() }; 4];
    let (at, bytes): (usize, &[u8]) = match (in_message, scale > 1.) {
        (false, false) => (0, include_bytes!("../assets/mark-18.png")),
        (false, true) => (1, include_bytes!("../assets/mark-36.png")),
        (true, false) => (2, include_bytes!("../assets/mark-30.png")),
        (true, true) => (3, include_bytes!("../assets/mark-60.png")),
    };
    MARKS[at].get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))).clone()
}

/// The tray icon: the app icon (Windows shows colour tray icons).
pub fn tray_icon_png() -> &'static [u8] {
    include_bytes!("../../../../build/icon.png")
}
