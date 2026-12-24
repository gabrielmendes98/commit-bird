//! Smoke test: creates the tray icon with a menu on this (message-loop) thread, updates the
//! tooltip, labels and enabled states, pumps messages for a second, then removes it.
#[path = "common/mod.rs"]
mod common;

#[cfg(not(windows))]
fn main() {
    println!("SKIP probe_tray: Windows only");
}

#[cfg(windows)]
fn main() {
    use commit_bird_platform::tray::{Tray, TrayItem};
    use image::ImageEncoder;
    use std::time::Duration;

    // A 32x32 teal circle as the icon.
    let mut rgba = vec![0u8; 32 * 32 * 4];
    for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % 32) as f32 - 15.5, (i / 32) as f32 - 15.5);
        if x * x + y * y <= 15.0 * 15.0 {
            *px = [0, 150, 136, 255];
        }
    }
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png).write_image(&rgba, 32, 32, image::ExtendedColorType::Rgba8).unwrap();

    let items = [
        TrayItem::item("open", "Open Commit Bird", true),
        TrayItem::item("stealth", "Enter stealth mode: Alt+Shift+S", true),
        TrayItem::Separator,
        TrayItem::item("stop", "Stop listening", false),
        TrayItem::Separator,
        TrayItem::item("quit", "Quit", true),
    ];
    let mut tray = match Tray::new(&png, &items) {
        Ok(tray) => tray,
        Err(e) => {
            common::verdict("probe_tray", false, &e);
            return;
        }
    };
    let tooltip = tray.set_tooltip("Commit Bird — listening");
    tray.set_title("●");
    let enabled = tray.set_enabled("stop", true) && tray.is_enabled("stop") == Some(true);
    let relabel = tray.set_label("stealth", "Exit stealth mode");
    let unknown = !tray.set_enabled("nope", true);
    let rebuilt = tray.set_items(&items[..3]);
    common::pump_for(Duration::from_secs(1));
    let events = tray.poll();
    let hwnd = tray.window_handle();
    drop(tray);
    common::pump_for(Duration::from_millis(100));
    println!("tooltip {tooltip:?}, enable {enabled}, relabel {relabel}, unknown id rejected {unknown}, rebuild {rebuilt:?}, hidden window {hwnd:#x}, events {events:?}");
    common::verdict(
        "probe_tray",
        tooltip.is_ok() && enabled && relabel && unknown && rebuilt.is_ok() && hwnd != 0 && events.is_empty(),
        "tray icon created, updated, pumped for 1 s and removed",
    );
}
