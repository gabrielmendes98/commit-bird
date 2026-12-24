//! Screen capture: the replacement for `/usr/sbin/screencapture` (`src/screenshot.ts`) and
//! `desktopCapturer` (`captureContextDisplay`, `src/main.ts:634-647`).
//!
//! Windows captures with GDI `BitBlt(SRCCOPY | CAPTUREBLT)` from the screen DC, like Chromium's
//! GDI capturer: windows with `WDA_EXCLUDEFROMCAPTURE` (see `window::set_exclude_from_capture`)
//! are left out. Coordinates are physical pixels of the virtual desktop. Capture functions can
//! run on any thread on Windows. On macOS enumerate displays on the main
//! thread, then capture the selected rectangle on a worker in desktop points.

use commit_bird_core::Rect;

/// One display (`screen.getAllDisplays()` entry), in physical pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayInfo {
    /// Position in [`displays`] order; the `display_index` for [`display_png_scaled`].
    pub index: usize,
    /// Device name such as `\\.\DISPLAY1`.
    pub name: String,
    pub bounds: Rect,
    /// Bounds minus the taskbar and docked bars.
    pub work_area: Rect,
    pub is_primary: bool,
}

/// An RGBA capture of part of the virtual desktop. `rgba` holds `bounds.width * bounds.height`
/// pixels, row by row from the top-left of `bounds` (which is in screen coordinates).
#[derive(Clone, Debug)]
pub struct ScreenImage {
    pub bounds: Rect,
    pub rgba: Vec<u8>,
}

/// The longest side of a context screenshot (`captureContextDisplay`, `src/main.ts:637`).
pub const CONTEXT_MAX_SIDE: u32 = 2048;

/// Size after scaling so the longer side is at most `max_side`, never upscaling:
/// `factor = min(1, max_side / max(w, h))`, each side rounded (`src/main.ts:637-640`).
pub fn scaled_size(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    let longer = width.max(height);
    if longer == 0 {
        return (width, height);
    }
    let factor = (f64::from(max_side) / f64::from(longer)).min(1.0);
    let scale = |side: u32| ((f64::from(side) * factor).round() as u32).max(1);
    (scale(width), scale(height))
}

/// The intersection of two rectangles, if not empty.
pub fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (right > left && bottom > top).then_some(Rect { x: left, y: top, width: right - left, height: bottom - top })
}

/// Encode RGBA pixels as an RGB PNG (screenshots are opaque, so alpha is dropped).
pub fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    if rgba.len() != width as usize * height as usize * 4 {
        return Err("Screenshot buffer has the wrong size.".into());
    }
    let rgb: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("Could not encode the screenshot: {e}"))?;
    Ok(png)
}

/// Scale `image` so its longer side is at most `max_side` (see [`scaled_size`]) and encode it.
pub fn scaled_png(image: &ScreenImage, max_side: u32) -> Result<Vec<u8>, String> {
    let (width, height) = (image.bounds.width as u32, image.bounds.height as u32);
    let (target_w, target_h) = scaled_size(width, height, max_side);
    if (target_w, target_h) == (width, height) {
        return encode_png(&image.rgba, width, height);
    }
    let source = image::RgbaImage::from_raw(width, height, image.rgba.clone())
        .ok_or_else(|| "Screenshot buffer has the wrong size.".to_string())?;
    let resized = image::imageops::resize(&source, target_w, target_h, image::imageops::FilterType::Triangle);
    encode_png(resized.as_raw(), target_w, target_h)
}

/// Cut `region` (screen coordinates, like `image.bounds`) out of a capture and encode it, for
/// the region selector. The region is clipped to the capture.
pub fn crop_png(image: &ScreenImage, region: Rect) -> Result<Vec<u8>, String> {
    let crop = crop_rgba(image, region)?;
    encode_png(&crop.rgba, crop.bounds.width as u32, crop.bounds.height as u32)
}

/// [`crop_png`] without the encoding.
pub fn crop_rgba(image: &ScreenImage, region: Rect) -> Result<ScreenImage, String> {
    let area = intersect(image.bounds, region).ok_or_else(|| "The selected region is empty.".to_string())?;
    let stride = image.bounds.width as usize * 4;
    let mut rgba = Vec::with_capacity(area.width as usize * area.height as usize * 4);
    for row in 0..area.height {
        let y = (area.y - image.bounds.y + row) as usize;
        let x = (area.x - image.bounds.x) as usize;
        let start = y * stride + x * 4;
        rgba.extend_from_slice(&image.rgba[start..start + area.width as usize * 4]);
    }
    Ok(ScreenImage { bounds: area, rgba })
}

/// `capturePrimaryDisplay()`: the whole primary display as PNG, full resolution.
pub fn primary_display_png() -> Result<Vec<u8>, String> {
    let primary = displays()?
        .into_iter()
        .find(|d| d.is_primary)
        .ok_or_else(|| "Could not capture the primary display.".to_string())?;
    let image = capture_rect_rgba(primary.bounds).map_err(|_| "Could not capture the primary display.".to_string())?;
    encode_png(&image.rgba, image.bounds.width as u32, image.bounds.height as u32)
}

/// `captureContextDisplay()`: display `display_index` (see [`displays`]) scaled so its longer
/// side is at most `max_side` (the app passes [`CONTEXT_MAX_SIDE`]).
pub fn display_png_scaled(display_index: usize, max_side: u32) -> Result<Vec<u8>, String> {
    let display = displays()?
        .into_iter()
        .nth(display_index)
        .ok_or_else(|| "Could not read this display.".to_string())?;
    let image = capture_rect_rgba(display.bounds).map_err(|_| "Could not read this display.".to_string())?;
    scaled_png(&image, max_side)
}

/// The whole virtual desktop (every display) as one RGBA image, for the region selector.
pub fn capture_all_rgba() -> Result<ScreenImage, String> {
    capture_rect_rgba(virtual_screen()?)
}

/// The display containing the point, else the nearest one (`getDisplayNearestPoint`).
pub fn display_index_at(x: i32, y: i32) -> Result<usize, String> {
    nearest_display(x, y).map(|display| display.index)
}

/// Keep the bounds and work area from the same monitor snapshot.
pub fn nearest_display(x: i32, y: i32) -> Result<DisplayInfo, String> {
    let all = displays()?;
    let distance = |r: Rect| {
        let dx = if x < r.x { r.x - x } else if x >= r.x + r.width { x - (r.x + r.width - 1) } else { 0 };
        let dy = if y < r.y { r.y - y } else if y >= r.y + r.height { y - (r.y + r.height - 1) } else { 0 };
        i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy)
    };
    all.into_iter()
        .min_by_key(|d| distance(d.bounds))
        .ok_or_else(|| "No display found.".to_string())
}

pub use imp::{capture_rect_rgba, displays, virtual_screen};
#[cfg(target_os = "macos")]
pub use imp::capture_screenshot;

#[cfg(windows)]
mod imp {
    use super::{DisplayInfo, ScreenImage};
    use crate::win::{os_error, rect_from};
    use commit_bird_core::Rect;
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, MONITORINFOF_PRIMARY, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };
    use windows::core::BOOL;

    /// Every display, in `EnumDisplayMonitors` order.
    pub fn displays() -> Result<Vec<DisplayInfo>, String> {
        unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
            let monitors = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
            monitors.push(monitor);
            BOOL(1)
        }
        let mut monitors: Vec<HMONITOR> = Vec::new();
        let ok = unsafe { EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut monitors as *mut _ as isize)) };
        if !ok.as_bool() {
            return Err("Could not list the displays.".into());
        }
        let mut result = Vec::with_capacity(monitors.len());
        for monitor in monitors {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if !unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) }.as_bool() {
                continue;
            }
            let len = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
            result.push(DisplayInfo {
                index: result.len(),
                name: String::from_utf16_lossy(&info.szDevice[..len]),
                bounds: rect_from(info.monitorInfo.rcMonitor),
                work_area: rect_from(info.monitorInfo.rcWork),
                is_primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        if result.is_empty() {
            return Err("No display found.".into());
        }
        Ok(result)
    }

    /// The bounding rectangle of all displays.
    pub fn virtual_screen() -> Result<Rect, String> {
        let rect = unsafe {
            Rect {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                width: GetSystemMetrics(SM_CXVIRTUALSCREEN),
                height: GetSystemMetrics(SM_CYVIRTUALSCREEN),
            }
        };
        if rect.width <= 0 || rect.height <= 0 {
            return Err("No display found.".into());
        }
        Ok(rect)
    }

    /// Capture `rect` (screen coordinates) as RGBA.
    pub fn capture_rect_rgba(rect: Rect) -> Result<ScreenImage, String> {
        if rect.width <= 0 || rect.height <= 0 {
            return Err("The capture area is empty.".into());
        }
        unsafe {
            let screen = GetDC(None);
            if screen.is_invalid() {
                return Err("Could not open the screen for capture.".into());
            }
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, rect.width, rect.height);
            let previous = SelectObject(memory, bitmap.into());
            let blit = BitBlt(memory, 0, 0, rect.width, rect.height, Some(screen), rect.x, rect.y, SRCCOPY | CAPTUREBLT);
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: rect.width,
                    biHeight: -rect.height, // top-down rows
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; rect.width as usize * rect.height as usize * 4];
            SelectObject(memory, previous);
            let rows = if blit.is_ok() {
                GetDIBits(
                    memory,
                    bitmap,
                    0,
                    rect.height as u32,
                    Some(pixels.as_mut_ptr().cast()),
                    &mut info,
                    DIB_RGB_COLORS,
                )
            } else {
                0
            };
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            blit.map_err(|e| os_error("BitBlt", e))?;
            if rows != rect.height {
                return Err("Could not read the captured pixels.".into());
            }
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2); // BGRA -> RGBA
                pixel[3] = 255;
            }
            Ok(ScreenImage { bounds: rect, rgba: pixels })
        }
    }
}

#[cfg(target_os = "macos")]
#[path = "macos/screen.rs"]
mod imp;

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use super::{DisplayInfo, ScreenImage};
    use commit_bird_core::Rect;

    pub fn displays() -> Result<Vec<DisplayInfo>, String> {
        Err(crate::not_supported("Screen capture"))
    }
    pub fn virtual_screen() -> Result<Rect, String> {
        Err(crate::not_supported("Screen capture"))
    }
    pub fn capture_rect_rgba(_rect: Rect) -> Result<ScreenImage, String> {
        Err(crate::not_supported("Screen capture"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_size_caps_the_longer_side() {
        assert_eq!(scaled_size(3840, 2160, 2048), (2048, 1152));
        assert_eq!(scaled_size(2160, 3840, 2048), (1152, 2048));
        assert_eq!(scaled_size(1920, 1080, 2048), (1920, 1080));
        assert_eq!(scaled_size(1920, 1080, 1024), (1024, 576));
        assert_eq!(scaled_size(2560, 1600, 2048), (2048, 1280));
        assert_eq!(scaled_size(3000, 1999, 2048), (2048, 1365)); // 1364.65 rounds up
        assert_eq!(scaled_size(0, 0, 2048), (0, 0));
    }

    fn test_image() -> ScreenImage {
        // 4x3 image at (-2, 10); each pixel's red channel is its index.
        let rgba = (0..12u8).flat_map(|i| [i, 0, 0, 255]).collect();
        ScreenImage { bounds: Rect { x: -2, y: 10, width: 4, height: 3 }, rgba }
    }

    #[test]
    fn crop_uses_screen_coordinates_and_clips() {
        let image = test_image();
        let crop = crop_rgba(&image, Rect { x: -1, y: 11, width: 2, height: 2 }).unwrap();
        assert_eq!(crop.bounds, Rect { x: -1, y: 11, width: 2, height: 2 });
        let reds: Vec<u8> = crop.rgba.chunks(4).map(|p| p[0]).collect();
        assert_eq!(reds, [5, 6, 9, 10]);
        let clipped = crop_rgba(&image, Rect { x: 0, y: 0, width: 100, height: 11 }).unwrap();
        assert_eq!(clipped.bounds, Rect { x: 0, y: 10, width: 2, height: 1 });
        assert_eq!(clipped.rgba.chunks(4).map(|p| p[0]).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(crop_rgba(&image, Rect { x: 5, y: 5, width: 3, height: 3 }).unwrap_err(), "The selected region is empty.");
    }

    #[test]
    fn png_round_trips() {
        let image = test_image();
        let png = crop_png(&image, image.bounds).unwrap();
        let decoded = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (4, 3));
        assert_eq!(decoded.as_raw(), &image.rgba);
        let scaled = scaled_png(&image, 2).unwrap();
        assert_eq!(image::load_from_memory(&scaled).unwrap().to_rgba8().dimensions(), (2, 2));
    }

    #[test]
    fn encode_rejects_wrong_sizes() {
        assert!(encode_png(&[0; 7], 1, 2).is_err());
    }
}
