//! Native helpers the app needs alongside `commit-bird-platform::window`:
//! raw HWND access and screen capture of a window's client area for reference stills.
use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub fn hwnd_of(window: &Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        #[cfg(target_os = "macos")]
        RawWindowHandle::AppKit(h) => {
            // SAFETY: GPUI owns this view throughout the borrow on the main thread.
            unsafe { commit_bird_platform::window::number_for_view(h.ns_view.as_ptr()) }
        }
        _ => None,
    }
}

/// Wake the GPUI subview itself, not the surrounding AppKit content view.
#[cfg(target_os = "macos")]
pub fn request_display(window: &Window) {
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::AppKit(view) = handle.as_raw()
    {
        // SAFETY: GPUI owns the borrowed NSView on the main thread. AppKit
        // schedules display later and the bridge retains no pointer.
        unsafe { commit_bird_platform::window::request_display(view.ns_view.as_ptr()); }
    }
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    fn h(hwnd: isize) -> HWND {
        HWND(hwnd as *mut core::ffi::c_void)
    }

    struct Icon(HICON);

    impl Drop for Icon {
        fn drop(&mut self) {
            unsafe { let _ = DestroyIcon(self.0); }
        }
    }

    // Windows borrows these handles. Replace both before releasing the previous pair.
    struct WorkspaceIcons { small: Icon, large: Icon }
    impl gpui_kit::Global for WorkspaceIcons {}

    pub fn set_workspace_icons(hwnd: isize, cx: &mut gpui_kit::App) {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        if hwnd == 0 { return; }
        let decode = |png: &[u8]| unsafe {
            CreateIconFromResourceEx(png, true, 0x00030000, 0, 0, LR_DEFAULTCOLOR).map(Icon)
        };
        let Ok(small) = decode(crate::assets::tray_icon_png()) else { return };
        let Ok(large) = decode(crate::assets::window_icon_png()) else { return };
        let icons = WorkspaceIcons { small, large };
        for (role, icon) in [(ICON_SMALL, icons.small.0), (ICON_BIG, icons.large.0)] {
            unsafe {
                SendMessageW(h(hwnd), WM_SETICON, Some(WPARAM(role as usize)), Some(LPARAM(icon.0 as isize)));
            }
        }
        cx.set_global(icons);
    }

    pub fn hide(hwnd: isize) {
        unsafe {
            let _ = ShowWindow(h(hwnd), SW_HIDE);
        }
    }

    /// Hides a window without the fade-out animation, so a capture right after it does not
    /// contain the window.
    pub fn hide_now(hwnd: isize) {
        set_animations(hwnd, false);
        hide(hwnd);
    }

    /// Shows a window hidden by [`hide_now`] again, in its previous state and Z order.
    pub fn show_again(hwnd: isize, focus: bool) {
        unsafe {
            let _ = ShowWindow(h(hwnd), SW_SHOWNA);
            if focus {
                let _ = SetForegroundWindow(h(hwnd));
            }
        }
        commit_bird_platform::window::realign(hwnd);
        set_animations(hwnd, true);
    }

    /// Waits until the compositor has shown the current window state.
    pub fn flush_composition() {
        unsafe {
            let _ = windows::Win32::Graphics::Dwm::DwmFlush();
        }
    }

    pub fn set_animations(hwnd: isize, on: bool) {
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
        let disabled = windows::core::BOOL::from(!on);
        unsafe {
            let _ = DwmSetWindowAttribute(h(hwnd), DWMWA_TRANSITIONS_FORCEDISABLED, (&disabled as *const _) as *const core::ffi::c_void, std::mem::size_of_val(&disabled) as u32);
        }
    }

    pub fn show_no_activate(hwnd: isize, topmost: bool) {
        unsafe {
            // SW_SHOWNOACTIVATE would also restore a maximized or minimized window.
            let _ = ShowWindow(h(hwnd), SW_SHOWNA);
            let after = if topmost { HWND_TOPMOST } else { HWND_TOP };
            let _ = SetWindowPos(h(hwnd), Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        // The display affinity may have changed while the window was hidden.
        commit_bird_platform::window::realign(hwnd);
    }

    pub fn show_and_focus(hwnd: isize) {
        unsafe {
            if IsIconic(h(hwnd)).as_bool() {
                let _ = ShowWindow(h(hwnd), SW_RESTORE);
            } else {
                let _ = ShowWindow(h(hwnd), SW_SHOW);
            }
            let _ = SetForegroundWindow(h(hwnd));
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetActiveWindow(h(hwnd));
        }
        commit_bird_platform::window::realign(hwnd);
    }

    pub fn restore_normal(hwnd: isize) {
        unsafe {
            let _ = ShowWindow(h(hwnd), SW_RESTORE);
        }
    }
    pub fn maximize(hwnd: isize) {
        unsafe {
            let _ = ShowWindow(h(hwnd), SW_MAXIMIZE);
        }
    }
    pub fn minimized(hwnd: isize) -> bool {
        unsafe { IsIconic(h(hwnd)).as_bool() }
    }
    pub fn visible(hwnd: isize) -> bool {
        unsafe { IsWindowVisible(h(hwnd)).as_bool() }
    }

    pub fn foreground() -> isize {
        unsafe { GetForegroundWindow().0 as isize }
    }

    pub fn window_rect(hwnd: isize) -> (i32, i32, i32, i32) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(h(hwnd), &mut r);
        }
        (r.left, r.top, r.right - r.left, r.bottom - r.top)
    }

    pub fn client_rect(hwnd: isize) -> (i32, i32, i32, i32) {
        let mut r = RECT::default();
        let mut p = POINT::default();
        unsafe {
            let _ = GetClientRect(h(hwnd), &mut r);
            let _ = ClientToScreen(h(hwnd), &mut p);
        }
        (p.x, p.y, r.right - r.left, r.bottom - r.top)
    }

    /// Move/resize the window so its *client* area has these screen bounds.
    pub fn set_client_bounds(hwnd: isize, x: i32, y: i32, w: i32, height: i32, topmost: bool) {
        let (wx, wy, ww, wh) = window_rect(hwnd);
        let (cx, cy, cw, ch) = client_rect(hwnd);
        let (dl, dt) = (cx - wx, cy - wy);
        let (dw, dh) = (ww - cw, wh - ch);
        unsafe {
            let after = if topmost { Some(HWND_TOPMOST) } else { None };
            let flags = SWP_NOACTIVATE | if topmost { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOZORDER };
            let _ = SetWindowPos(h(hwnd), after, x - dl, y - dt, w + dw, height + dh, flags);
        }
    }

    /// Moves the window so its client area's top-left is at (x, y), keeping its size.
    pub fn move_client(hwnd: isize, x: i32, y: i32) {
        let (wx, wy, _, _) = window_rect(hwnd);
        let (cx, cy, _, _) = client_rect(hwnd);
        unsafe {
            let _ = SetWindowPos(h(hwnd), None, x - (cx - wx), y - (cy - wy), 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    /// Asks DWM not to render non-client parts (the 1 px frame line) for the overlay.
    pub fn make_popup(hwnd: isize) {
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY};
        unsafe {
            let policy = DWMNCRP_DISABLED;
            let _ = DwmSetWindowAttribute(h(hwnd), DWMWA_NCRENDERING_POLICY, (&policy as *const _) as *const core::ffi::c_void, std::mem::size_of_val(&policy) as u32);
        }
        // The overlay appears and disappears at once.
        set_animations(hwnd, false);
    }

    pub fn cursor_position() -> (i32, i32) {
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        (p.x, p.y)
    }

    /// Work area of the monitor containing the point.
    pub fn work_area_at(x: i32, y: i32) -> (i32, i32, i32, i32) {
        unsafe {
            let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let r = info.rcWork;
            (r.left, r.top, r.right - r.left, r.bottom - r.top)
        }
    }

    /// Copy a screen rectangle (BGRA → RGBA).
    pub fn capture_screen(x: i32, y: i32, w: i32, height: i32) -> Option<Vec<u8>> {
        unsafe {
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            let bmp = CreateCompatibleBitmap(screen, w, height);
            let old = SelectObject(mem, bmp.into());
            let ok = BitBlt(mem, 0, 0, w, height, Some(screen), x, y, SRCCOPY | CAPTUREBLT).is_ok();
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut buf = vec![0u8; (w * height * 4) as usize];
            let lines = GetDIBits(mem, bmp, 0, height as u32, Some(buf.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            if !ok || lines == 0 {
                return None;
            }
            for px in buf.chunks_exact_mut(4) {
                px.swap(0, 2);
                px[3] = 255;
            }
            Some(buf)
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    pub fn set_workspace_icons(_: isize, _: &mut gpui_kit::App) {}
    pub fn hide(_: isize) {}
    pub fn show_no_activate(_: isize, _: bool) {}
    pub fn show_and_focus(_: isize) {}
    pub fn restore_normal(_: isize) {}
    pub fn maximize(_: isize) {}
    pub fn minimized(_: isize) -> bool {
        false
    }
    pub fn visible(_: isize) -> bool {
        true
    }
    pub fn foreground() -> isize {
        0
    }
    pub fn window_rect(_: isize) -> (i32, i32, i32, i32) {
        (0, 0, 0, 0)
    }
    pub fn client_rect(_: isize) -> (i32, i32, i32, i32) {
        (0, 0, 0, 0)
    }
    pub fn set_client_bounds(_: isize, _: i32, _: i32, _: i32, _: i32, _: bool) {}
    pub fn move_client(_: isize, _: i32, _: i32) {}
    pub fn make_popup(_: isize) {}
    pub fn cursor_position() -> (i32, i32) {
        (0, 0)
    }
    pub fn work_area_at(_: i32, _: i32) -> (i32, i32, i32, i32) {
        (0, 0, 1920, 1040)
    }
    pub fn capture_screen(_: i32, _: i32, _: i32, _: i32) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod imp;

pub use imp::*;

/// Win32 positions are physical pixels. AppKit already measures in GPUI points.
pub fn desktop_scale(window: &Window) -> f32 {
    if cfg!(target_os = "macos") { 1. } else { window.scale_factor() }
}

/// The primary monitor as a frozen screenshot for the region selector.
#[cfg(not(target_os = "macos"))]
pub fn primary_screenshot() -> Option<crate::ui::region::Screenshot> {
    let (x, y, w, h) = primary_monitor();
    let rgba = capture_screen(x, y, w, h)?;
    Some(crate::ui::region::Screenshot { width: w as u32, height: h as u32, rgba: std::sync::Arc::new(rgba) })
}

#[cfg(windows)]
pub fn primary_monitor() -> (i32, i32, i32, i32) {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    unsafe { (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn primary_monitor() -> (i32, i32, i32, i32) {
    (0, 0, 1920, 1080)
}
