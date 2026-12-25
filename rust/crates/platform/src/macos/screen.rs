use super::{DisplayInfo, ScreenImage};
use commit_bird_core::Rect;
use std::process::Command;

unsafe extern "C" {
    fn mc_display(index: u32, bounds: *mut Rect, work: *mut Rect) -> bool;
}

/// AppKit's first screen contains the menu bar. Call on the GUI thread.
pub fn displays() -> Result<Vec<DisplayInfo>, String> {
    let mut displays = Vec::new();
    let (mut bounds, mut work_area) = (Rect::default(), Rect::default());
    while unsafe { mc_display(displays.len() as u32, &mut bounds, &mut work_area) } {
        let index = displays.len();
        displays.push(DisplayInfo {
            index,
            name: format!("Display {}", index + 1),
            bounds,
            work_area,
            is_primary: index == 0,
        });
    }
    if displays.is_empty() {
        return Err("No display available on the main thread.".into());
    }
    Ok(displays)
}

pub fn virtual_screen() -> Result<Rect, String> {
    let displays = displays()?;
    let x = displays.iter().map(|d| d.bounds.x).min().unwrap_or(0);
    let y = displays.iter().map(|d| d.bounds.y).min().unwrap_or(0);
    let right = displays
        .iter()
        .map(|d| d.bounds.x + d.bounds.width)
        .max()
        .unwrap_or(0);
    let bottom = displays
        .iter()
        .map(|d| d.bounds.y + d.bounds.height)
        .max()
        .unwrap_or(0);
    Ok(Rect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

/// Native selection supports multiple displays and preserves Retina detail.
/// As in the original CLI, an interactive cancellation produces no image.
pub fn capture_screenshot(full: bool) -> Result<Option<Vec<u8>>, String> {
    capture(if full { "-m" } else { "-i" })
}

fn capture(mode: &str) -> Result<Option<Vec<u8>>, String> {
    let capture = commit_bird_core::capture_temp::TemporaryCapture::screenshot()
        .map_err(|_| "Could not create a private screenshot folder. Check temporary folder access.")?;
    let path = capture.path();
    let result = Command::new("/usr/sbin/screencapture")
        .env_clear().envs(commit_bird_core::child_env::native_environment())
        .args(["-x", "-t", "png", mode])
        .arg(path)
        .output()
        .map_err(|_| "Could not start the macOS screen capture tool.")?;
    if mode == "-i" && result.stderr.is_empty() && !path.is_file() {
        return Ok(None);
    }
    if !result.status.success() {
        return Err(
            "Could not capture the screen. Check Screen Recording access in System Settings."
                .into(),
        );
    }
    let png = std::fs::read(path).map_err(|_| "Could not read the screenshot.")?;
    if png.is_empty() && mode == "-i" {
        return Ok(None);
    }
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("The screenshot was incomplete.".into());
    }
    Ok(Some(png))
}

/// Use the same system utility as the Electron app. The temporary directory
/// is private and removed on every return path, including permission failures.
pub fn capture_rect_rgba(rect: Rect) -> Result<ScreenImage, String> {
    let Rect {
        x,
        y,
        width,
        height,
    } = rect;
    if width <= 0 || height <= 0 {
        return Err("The capture area is empty.".into());
    }
    let png = capture(&format!("-R{x},{y},{width},{height}"))?.ok_or("No screenshot received.")?;
    let image =
        image::load_from_memory(&png).map_err(|e| format!("Could not read the screenshot: {e}"))?;
    // A Retina screenshot can have twice as many pixels per dimension as
    // the desktop rectangle. Region selection and cropping use the latter.
    let (width, height) = (width as u32, height as u32);
    let rgba = if (image.width(), image.height()) == (width, height) {
        image.into_rgba8()
    } else {
        image
            .resize_exact(width, height, image::imageops::FilterType::Triangle)
            .into_rgba8()
    };
    Ok(ScreenImage {
        bounds: rect,
        rgba: rgba.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_selection_never_launches_capture() {
        assert!(capture_rect_rgba(Rect::default()).is_err());
    }
}
