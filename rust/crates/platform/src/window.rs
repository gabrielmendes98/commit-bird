//! Window control on raw `HWND`s (as `isize`, e.g. from `raw-window-handle`'s
//! `Win32WindowHandle::hwnd`): the Electron `BrowserWindow` calls the original used
//! (`show`/`showInactive`/`hide`/`setBounds`/`setAlwaysOnTop`/`setIgnoreMouseEvents`/
//! `setContentProtection`/`setSkipTaskbar`/`setFocusable`) and `screen` helpers
//! (`getCursorScreenPoint`, `getDisplayMatching(..).workArea`).
//!
//! Windows uses physical pixels. macOS uses AppKit window numbers and logical points.
//! Run window operations on the main thread.

use commit_bird_core::Rect;

pub use imp::*;

#[cfg(windows)]
mod imp {
    use commit_bird_core::Rect;
    use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect};
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::*;

    use crate::win::{hwnd as to_hwnd, last_error, os_error, pcwstr, rect_from, rect_to, wide};

    /// Window property recording that [`set_click_through`] added `WS_EX_LAYERED` itself.
    const ADDED_LAYERED_PROP: &str = "MeetingCopilot.AddedLayered";

    fn window(raw: isize) -> Result<HWND, String> {
        let hwnd = to_hwnd(raw);
        if raw == 0 || !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return Err("Invalid window handle.".into());
        }
        Ok(hwnd)
    }

    fn ex_style(hwnd: HWND) -> WINDOW_EX_STYLE {
        WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32)
    }

    fn set_ex_style(hwnd: HWND, style: WINDOW_EX_STYLE) -> Result<(), String> {
        unsafe {
            windows::Win32::Foundation::SetLastError(windows::Win32::Foundation::WIN32_ERROR(0));
            if SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style.0 as isize) == 0
                && windows::Win32::Foundation::GetLastError().0 != 0
            {
                return Err(last_error("SetWindowLongPtrW"));
            }
            // Make the frame/style change take effect without moving, resizing or activating.
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
            )
            .map_err(|e| os_error("SetWindowPos", e))
        }
    }

    fn update_ex_style(hwnd: HWND, add: WINDOW_EX_STYLE, remove: WINDOW_EX_STYLE) -> Result<(), String> {
        let current = ex_style(hwnd);
        let next = (current & !remove) | add;
        if next == current {
            return Ok(());
        }
        set_ex_style(hwnd, next)
    }

    /// The window's extended style bits (`GWL_EXSTYLE`), for checks and diagnostics.
    pub fn ex_style_bits(raw: isize) -> Result<u32, String> {
        Ok(ex_style(window(raw)?).0)
    }

    /// `win.hide()`.
    pub fn hide(raw: isize) -> Result<(), String> {
        let hwnd = window(raw)?;
        let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
        Ok(())
    }

    /// `win.showInactive()`: show in the most recent size and position without activating it,
    /// so the foreground window (and keyboard focus) stays where it was.
    pub fn show_no_activate(raw: isize) -> Result<(), String> {
        let hwnd = window(raw)?;
        // SW_SHOWNOACTIVATE would also restore a maximized or minimized window.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNA) };
        Ok(())
    }

    /// Whether the window is visible (`WS_VISIBLE`).
    pub fn is_visible(raw: isize) -> bool {
        window(raw).is_ok_and(|hwnd| unsafe { IsWindowVisible(hwnd) }.as_bool())
    }

    /// `win.setBounds(rect)` in physical pixels, without activating or changing Z order.
    pub fn set_bounds(raw: isize, bounds: Rect) -> Result<(), String> {
        let hwnd = window(raw)?;
        unsafe {
            SetWindowPos(
                hwnd,
                None,
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
        }
        .map_err(|e| os_error("SetWindowPos", e))
    }

    /// `win.getBounds()`: the window rectangle in physical screen pixels.
    pub fn bounds(raw: isize) -> Result<Rect, String> {
        let hwnd = window(raw)?;
        let mut rect = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut rect) }.map_err(|e| os_error("GetWindowRect", e))?;
        Ok(rect_from(rect))
    }

    /// `win.setAlwaysOnTop(on)`.
    pub fn set_topmost(raw: isize, on: bool) -> Result<(), String> {
        let hwnd = window(raw)?;
        let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe { SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }
            .map_err(|e| os_error("SetWindowPos", e))
    }

    /// `win.setIgnoreMouseEvents(on)`: mouse input passes through to the windows below.
    ///
    /// Uses `WS_EX_LAYERED | WS_EX_TRANSPARENT` like Electron. When the window was not already
    /// layered, `WS_EX_LAYERED` is added with `SetLayeredWindowAttributes(255, LWA_ALPHA)` so it
    /// keeps painting, and is removed again when click-through is turned off.
    pub fn set_click_through(raw: isize, on: bool) -> Result<(), String> {
        let hwnd = window(raw)?;
        let prop = wide(ADDED_LAYERED_PROP);
        let style = ex_style(hwnd);
        if on {
            if style.contains(WS_EX_TRANSPARENT) && style.contains(WS_EX_LAYERED) {
                return Ok(());
            }
            let added_layered = !style.contains(WS_EX_LAYERED);
            update_ex_style(hwnd, WS_EX_LAYERED | WS_EX_TRANSPARENT, WINDOW_EX_STYLE(0))?;
            if added_layered {
                unsafe {
                    SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)
                        .map_err(|e| os_error("SetLayeredWindowAttributes", e))?;
                    SetPropW(hwnd, pcwstr(&prop), Some(HANDLE(1 as _))).map_err(|e| os_error("SetPropW", e))?;
                }
            }
            Ok(())
        } else {
            let added_layered = !unsafe { GetPropW(hwnd, pcwstr(&prop)) }.is_invalid();
            let remove = if added_layered { WS_EX_TRANSPARENT | WS_EX_LAYERED } else { WS_EX_TRANSPARENT };
            update_ex_style(hwnd, WINDOW_EX_STYLE(0), remove)?;
            if added_layered {
                let _ = unsafe { RemovePropW(hwnd, pcwstr(&prop)) };
            }
            Ok(())
        }
    }

    /// Whether mouse input passes through the window (`WS_EX_TRANSPARENT` and `WS_EX_LAYERED`).
    pub fn is_click_through(raw: isize) -> Result<bool, String> {
        let style = ex_style(window(raw)?);
        Ok(style.contains(WS_EX_TRANSPARENT) && style.contains(WS_EX_LAYERED))
    }

    /// `win.setContentProtection(on)`: `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` hides the
    /// window from screen capture and sharing (Windows 10 2004+); older systems fall back to
    /// `WDA_MONITOR` (captured as black) like Electron. The window must belong to this process.
    pub fn set_exclude_from_capture(raw: isize, on: bool) -> Result<(), String> {
        let hwnd = window(raw)?;
        let mut before = 0u32;
        let _ = unsafe { GetWindowDisplayAffinity(hwnd, &mut before) };
        let result = if on {
            unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) }
                .or_else(|_| unsafe { SetWindowDisplayAffinity(hwnd, WDA_MONITOR) })
        } else {
            unsafe { SetWindowDisplayAffinity(hwnd, WDA_NONE) }
        };
        if on || before != 0 {
            realign(raw);
        }
        result.map_err(|e| os_error("SetWindowDisplayAffinity", e))
    }

    /// After a display-affinity change DWM draws a window with a custom frame from its outer
    /// edge (8 px too far left, with a see-through strip on the right) until it next moves.
    pub fn realign(raw: isize) {
        let Ok(hwnd) = window(raw) else { return };
        let mut rect = RECT::default();
        if !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
            return;
        }
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        for x in [rect.left + 1, rect.left] {
            let _ = unsafe { SetWindowPos(hwnd, None, x, rect.top, 0, 0, flags) };
        }
    }

    /// The window's display affinity (`GetWindowDisplayAffinity`): `0` none, `1` monitor,
    /// `0x11` exclude from capture.
    pub fn display_affinity(raw: isize) -> Result<u32, String> {
        let hwnd = window(raw)?;
        let mut affinity = 0u32;
        unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) }
            .map_err(|e| os_error("GetWindowDisplayAffinity", e))?;
        Ok(affinity)
    }

    /// Whether [`set_exclude_from_capture`] is in effect (`WDA_EXCLUDEFROMCAPTURE` or `WDA_MONITOR`).
    pub fn is_excluded_from_capture(raw: isize) -> Result<bool, String> {
        Ok(display_affinity(raw)? != WDA_NONE.0)
    }

    /// `win.setSkipTaskbar(on)` plus hiding from Alt+Tab: toggles `WS_EX_TOOLWINDOW` (and clears
    /// `WS_EX_APPWINDOW`). The taskbar only re-reads the style when a window is shown, so a visible
    /// window is hidden and re-shown without activation around the change.
    pub fn set_tool_window(raw: isize, on: bool) -> Result<(), String> {
        let hwnd = window(raw)?;
        let (add, remove) =
            if on { (WS_EX_TOOLWINDOW, WS_EX_APPWINDOW) } else { (WINDOW_EX_STYLE(0), WS_EX_TOOLWINDOW) };
        let current = ex_style(hwnd);
        if (current & !remove) | add == current {
            return Ok(());
        }
        let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
        if visible {
            let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
        let result = update_ex_style(hwnd, add, remove);
        if visible {
            let _ = unsafe { ShowWindow(hwnd, SW_SHOWNA) };
        }
        result
    }

    /// Whether the window is a tool window (no taskbar button, not in Alt+Tab).
    pub fn is_tool_window(raw: isize) -> Result<bool, String> {
        Ok(ex_style(window(raw)?).contains(WS_EX_TOOLWINDOW))
    }

    /// `win.setFocusable(!on)`: `WS_EX_NOACTIVATE` keeps clicks from activating the window.
    pub fn set_no_activate(raw: isize, on: bool) -> Result<(), String> {
        let hwnd = window(raw)?;
        if on {
            update_ex_style(hwnd, WS_EX_NOACTIVATE, WINDOW_EX_STYLE(0))
        } else {
            update_ex_style(hwnd, WINDOW_EX_STYLE(0), WS_EX_NOACTIVATE)
        }
    }

    /// `screen.getCursorScreenPoint()` in physical pixels.
    pub fn cursor_position() -> Result<(i32, i32), String> {
        let mut point = POINT::default();
        unsafe { GetCursorPos(&mut point) }.map_err(|e| os_error("GetCursorPos", e))?;
        Ok((point.x, point.y))
    }

    /// The foreground window, if any.
    pub fn foreground() -> Option<isize> {
        let hwnd = unsafe { GetForegroundWindow() };
        (!hwnd.is_invalid()).then_some(hwnd.0 as isize)
    }

    /// `screen.getDisplayMatching(bounds).workArea`: the work area (screen minus taskbar) of the
    /// monitor that overlaps `bounds` most, or the nearest one.
    pub fn work_area_for(bounds: Rect) -> Result<Rect, String> {
        let rect = rect_to(bounds);
        let monitor = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            return Err(last_error("GetMonitorInfoW"));
        }
        Ok(rect_from(info.rcWork))
    }

    /// Bring `hwnd` to the foreground and give it keyboard focus (`win.show()` + `win.focus()`),
    /// restoring it if minimized. Windows only lets the foreground process change the foreground
    /// window, so this briefly attaches to the foreground thread's input queue when needed.
    /// Returns whether `hwnd` ended up in the foreground.
    pub fn focus(raw: isize) -> bool {
        let Ok(hwnd) = window(raw) else { return false };
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else if !IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
                return true;
            }
            let foreground = GetForegroundWindow();
            let foreground_thread = GetWindowThreadProcessId(foreground, None);
            let this_thread = GetCurrentThreadId();
            let attached = foreground_thread != 0
                && foreground_thread != this_thread
                && AttachThreadInput(this_thread, foreground_thread, true).as_bool();
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            if attached {
                let _ = AttachThreadInput(this_thread, foreground_thread, false);
            }
            GetForegroundWindow() == hwnd
        }
    }
}

#[cfg(target_os = "macos")]
#[path = "macos/window.rs"]
mod imp;

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use commit_bird_core::Rect;

    fn unsupported<T>() -> Result<T, String> {
        Err(crate::not_supported("Window control"))
    }

    pub fn ex_style_bits(_hwnd: isize) -> Result<u32, String> { unsupported() }
    pub fn hide(_hwnd: isize) -> Result<(), String> { unsupported() }
    pub fn show_no_activate(_hwnd: isize) -> Result<(), String> { unsupported() }
    pub fn is_visible(_hwnd: isize) -> bool { false }
    pub fn set_bounds(_hwnd: isize, _bounds: Rect) -> Result<(), String> { unsupported() }
    pub fn bounds(_hwnd: isize) -> Result<Rect, String> { unsupported() }
    pub fn set_topmost(_hwnd: isize, _on: bool) -> Result<(), String> { unsupported() }
    pub fn set_click_through(_hwnd: isize, _on: bool) -> Result<(), String> { unsupported() }
    pub fn is_click_through(_hwnd: isize) -> Result<bool, String> { unsupported() }
    pub fn set_exclude_from_capture(_hwnd: isize, _on: bool) -> Result<(), String> { unsupported() }
    pub fn display_affinity(_hwnd: isize) -> Result<u32, String> { unsupported() }
    pub fn is_excluded_from_capture(_hwnd: isize) -> Result<bool, String> { unsupported() }
    pub fn set_tool_window(_hwnd: isize, _on: bool) -> Result<(), String> { unsupported() }
    pub fn is_tool_window(_hwnd: isize) -> Result<bool, String> { unsupported() }
    pub fn set_no_activate(_hwnd: isize, _on: bool) -> Result<(), String> { unsupported() }
    pub fn cursor_position() -> Result<(i32, i32), String> { unsupported() }
    pub fn foreground() -> Option<isize> { None }
    pub fn work_area_for(_bounds: Rect) -> Result<Rect, String> { unsupported() }
    pub fn focus(_hwnd: isize) -> bool { false }
    pub fn realign(_hwnd: isize) {}
}

/// Whether `inner` lies entirely inside `outer`.
pub fn rect_contains(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.width <= outer.x + outer.width
        && inner.y + inner.height <= outer.y + outer.height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_edges() {
        let outer = Rect { x: 0, y: 0, width: 100, height: 50 };
        assert!(rect_contains(outer, outer));
        assert!(rect_contains(outer, Rect { x: 10, y: 10, width: 90, height: 40 }));
        assert!(!rect_contains(outer, Rect { x: 10, y: 10, width: 91, height: 40 }));
        assert!(!rect_contains(outer, Rect { x: -1, y: 0, width: 10, height: 10 }));
    }

    #[cfg(windows)]
    #[test]
    fn invalid_handles_are_rejected() {
        assert_eq!(hide(0).unwrap_err(), "Invalid window handle.");
        assert_eq!(bounds(0x7fff_fff0).unwrap_err(), "Invalid window handle.");
        assert!(!focus(0));
    }

    #[cfg(windows)]
    #[test]
    fn work_area_is_inside_some_monitor() {
        let area = work_area_for(Rect { x: 0, y: 0, width: 10, height: 10 }).unwrap();
        assert!(area.width > 0 && area.height > 0);
    }
}
