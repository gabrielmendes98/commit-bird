//! Captures the primary display to PNG, a 2048-px-scaled PNG (a no-op at 1920x1080), a
//! 1024-px-scaled PNG (to exercise the resize), and a crop of the whole-desktop capture.
//! Pass an output directory as the first argument (default: the temp directory).
#[path = "common/mod.rs"]
mod common;

#[cfg(not(windows))]
fn main() {
    println!("SKIP probe_screen: Windows only");
}

#[cfg(windows)]
fn main() {
    use commit_bird_core::Rect;
    use commit_bird_platform::screen::*;
    use std::time::Instant;

    let dir = common::out_dir();
    let dims = |png: &[u8]| image::load_from_memory(png).map(|i| (i.width(), i.height())).unwrap_or((0, 0));
    let save = |name: &str, png: &[u8]| {
        let path = dir.join(name);
        std::fs::write(&path, png).expect("write png");
        path
    };

    let displays = displays().expect("displays");
    for d in &displays {
        println!("display {}: {} bounds {:?} work area {:?} primary {}", d.index, d.name, d.bounds, d.work_area, d.is_primary);
    }
    let primary = displays.iter().find(|d| d.is_primary).expect("primary display");
    let (w, h) = (primary.bounds.width as u32, primary.bounds.height as u32);

    let t = Instant::now();
    let full = primary_display_png().expect("primary_display_png");
    let full_ms = t.elapsed().as_millis();
    let full_dims = dims(&full);
    let decoded = image::load_from_memory(&full).expect("decode").to_rgb8();
    let distinct: std::collections::HashSet<[u8; 3]> = decoded.pixels().step_by(97).map(|p| p.0).collect();
    println!("primary: {:?} {} bytes in {full_ms} ms -> {} ({} distinct sampled colors)", full_dims, full.len(), save("probe-primary.png", &full).display(), distinct.len());

    let t = Instant::now();
    let scaled = display_png_scaled(primary.index, CONTEXT_MAX_SIDE).expect("display_png_scaled 2048");
    let scaled_dims = dims(&scaled);
    println!("scaled to {CONTEXT_MAX_SIDE}: {:?} {} bytes in {} ms -> {}", scaled_dims, scaled.len(), t.elapsed().as_millis(), save("probe-primary-2048.png", &scaled).display());

    let small = display_png_scaled(primary.index, 1024).expect("display_png_scaled 1024");
    let small_dims = dims(&small);
    println!("scaled to 1024: {:?} {} bytes -> {}", small_dims, small.len(), save("probe-primary-1024.png", &small).display());

    let all = capture_all_rgba().expect("capture_all_rgba");
    let region = Rect { x: all.bounds.x + 100, y: all.bounds.y + 50, width: 320, height: 200 };
    let crop = crop_png(&all, region).expect("crop_png");
    let crop_dims = dims(&crop);
    println!("all displays {:?}; crop {:?} -> {:?} {}", all.bounds, region, crop_dims, save("probe-crop.png", &crop).display());

    let expected_scaled = scaled_size(w, h, CONTEXT_MAX_SIDE);
    let ok = full_dims == (w, h)
        && scaled_dims == expected_scaled
        && small_dims == scaled_size(w, h, 1024)
        && crop_dims == (320, 200)
        && distinct.len() > 1;
    common::verdict(
        "probe_screen",
        ok,
        &format!(
            "primary {}x{} ({} bytes), 2048-scaled {}x{} ({} bytes), 1024-scaled {}x{}, crop {}x{}",
            full_dims.0, full_dims.1, full.len(), scaled_dims.0, scaled_dims.1, scaled.len(), small_dims.0, small_dims.1, crop_dims.0, crop_dims.1
        ),
    );
}
