//! Small Win32 helpers shared by the modules.

use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, RECT};
use windows::core::PCWSTR;

use commit_bird_core::Rect;

pub(crate) fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut c_void)
}

/// NUL-terminated UTF-16 for `PCWSTR` arguments. Keep the `Vec` alive while the pointer is used.
pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn pcwstr(buffer: &[u16]) -> PCWSTR {
    PCWSTR(buffer.as_ptr())
}

pub(crate) fn rect_from(r: RECT) -> Rect {
    Rect { x: r.left, y: r.top, width: r.right - r.left, height: r.bottom - r.top }
}

pub(crate) fn rect_to(r: Rect) -> RECT {
    RECT { left: r.x, top: r.y, right: r.x + r.width, bottom: r.y + r.height }
}

/// `"{what} failed: {OS message}"` from a `windows::core::Error`.
pub(crate) fn os_error(what: &str, error: windows::core::Error) -> String {
    format!("{what} failed: {}", error.message())
}

/// `"{what} failed: {OS message}"` from `GetLastError`.
pub(crate) fn last_error(what: &str) -> String {
    os_error(what, windows::core::Error::from_thread())
}
