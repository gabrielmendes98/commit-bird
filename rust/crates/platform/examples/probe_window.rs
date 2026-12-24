//! Creates a plain magenta Win32 window and exercises `commit_bird_platform::window`: hide, show
//! without activation (the foreground window must not change), set_bounds, topmost,
//! click-through (checked with `WindowFromPoint` and that the window still paints),
//! exclude-from-capture (`GetWindowDisplayAffinity` plus a real screen capture), tool window and
//! no-activate, then focus (and gives the foreground back). The window is destroyed at the end.
#[path = "common/mod.rs"]
mod common;

#[cfg(not(windows))]
fn main() {
    println!("SKIP probe_window: Windows only");
}

#[cfg(windows)]
fn main() {
    use commit_bird_core::Rect;
    use commit_bird_platform::{screen, window};
    use std::time::Duration;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::CreateSolidBrush;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool| {
        println!("  {} {name}", if ok { "ok  " } else { "FAIL" });
        checks.push((name.to_string(), ok));
    };

    let instance = unsafe { GetModuleHandleW(None) }.expect("module handle");
    let class = w!("CommitBirdPlatformProbeWindow");
    let brush = unsafe { CreateSolidBrush(COLORREF(0x00FF00FF)) }; // magenta (BGR)
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance.into(),
        lpszClassName: class,
        hbrBackground: brush,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        ..Default::default()
    };
    unsafe { RegisterClassW(&wc) };
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!("Commit Bird window probe"),
            WS_POPUP | WS_BORDER,
            200,
            200,
            400,
            300,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
    .expect("CreateWindowExW");
    let raw = hwnd.0 as isize;
    let settle = || common::pump_for(Duration::from_millis(250));
    let center = |r: Rect| (r.x + r.width / 2, r.y + r.height / 2);
    let pixel = |x: i32, y: i32| {
        screen::capture_rect_rgba(Rect { x, y, width: 1, height: 1 }).map(|i| [i.rgba[0], i.rgba[1], i.rgba[2]]).unwrap_or([0, 0, 0])
    };
    let is_magenta = |p: [u8; 3]| p[0] > 230 && p[1] < 30 && p[2] > 230;
    let ex = |bit: WINDOW_EX_STYLE| window::ex_style_bits(raw).map(|s| s & bit.0 != 0).unwrap_or(false);

    let foreground_before = window::foreground();
    println!("foreground before: {foreground_before:?}; probe window {raw:#x}");
    // "The foreground must not change" because of us: our process must never become the
    // foreground. A switch to another process's window is the user working meanwhile; it is
    // reported but not counted against the probe.
    let ours = |h: Option<isize>| {
        h.is_some_and(|h| {
            let mut pid = 0u32;
            unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(HWND(h as _), Some(&mut pid)) };
            pid == std::process::id()
        })
    };
    let foreground_kept = || {
        let now = window::foreground();
        if now != foreground_before {
            println!("    note: foreground is now {now:?} (ours: {})", ours(now));
        }
        !ours(now)
    };
    // Screen pixels can be covered for a moment by the user's own windows; retry briefly.
    let pixel_magenta = |x: i32, y: i32, want: bool| {
        let mut last = [0u8; 3];
        for _ in 0..4 {
            last = pixel(x, y);
            if is_magenta(last) == want {
                return (true, last);
            }
            common::pump_for(Duration::from_millis(250));
        }
        (false, last)
    };

    window::show_no_activate(raw).unwrap();
    settle();
    check("show_no_activate shows the window", window::is_visible(raw));
    check("show_no_activate keeps the foreground", foreground_kept());
    window::hide(raw).unwrap();
    settle();
    check("hide hides the window", !window::is_visible(raw));
    window::show_no_activate(raw).unwrap();
    settle();
    check("second show_no_activate shows again and keeps the foreground", window::is_visible(raw) && foreground_kept());

    let target = Rect { x: 320, y: 240, width: 420, height: 260 };
    window::set_bounds(raw, target).unwrap();
    let bounds = window::bounds(raw).unwrap();
    check(&format!("set_bounds -> bounds {bounds:?}"), bounds == target);
    let area = window::work_area_for(bounds).unwrap();
    check(&format!("work_area_for -> {area:?}"), area.width > 0 && window::rect_contains(area, bounds));
    check(&format!("cursor_position -> {:?}", window::cursor_position()), window::cursor_position().is_ok());

    window::set_topmost(raw, false).unwrap();
    check("set_topmost(false) clears WS_EX_TOPMOST", !ex(WS_EX_TOPMOST));
    window::set_topmost(raw, true).unwrap();
    check("set_topmost(true) sets WS_EX_TOPMOST", ex(WS_EX_TOPMOST));
    settle();
    let (cx, cy) = center(bounds);
    let (ok, seen) = pixel_magenta(cx, cy, true);
    check(&format!("window is captured normally (pixel {seen:?})"), ok);

    window::set_exclude_from_capture(raw, true).unwrap();
    settle();
    let affinity = window::display_affinity(raw).unwrap();
    check(&format!("GetWindowDisplayAffinity = {affinity:#x} (WDA_EXCLUDEFROMCAPTURE = 0x11)"), affinity == WDA_EXCLUDEFROMCAPTURE.0);
    let (ok, seen) = pixel_magenta(cx, cy, false);
    check(&format!("excluded window is absent from a screen capture (pixel {seen:?})"), ok);
    window::set_exclude_from_capture(raw, false).unwrap();
    settle();
    check("set_exclude_from_capture(false) -> WDA_NONE", window::display_affinity(raw).unwrap() == WDA_NONE.0);
    check("window is captured again", pixel_magenta(cx, cy, true).0);

    let hit = |x: i32, y: i32| unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) }.0 as isize;
    check("hit test reaches the window before click-through", hit(cx, cy) == raw);
    window::set_click_through(raw, true).unwrap();
    settle();
    check("set_click_through(true) sets WS_EX_LAYERED | WS_EX_TRANSPARENT", window::is_click_through(raw).unwrap());
    check(&format!("WindowFromPoint passes through (got {:#x})", hit(cx, cy)), hit(cx, cy) != raw);
    let (ok, seen) = pixel_magenta(cx, cy, true);
    check(&format!("click-through window still paints (pixel {seen:?})"), ok);
    window::set_exclude_from_capture(raw, true).unwrap();
    settle();
    check(
        "exclude-from-capture also works on the layered window",
        window::display_affinity(raw).unwrap() == WDA_EXCLUDEFROMCAPTURE.0 && pixel_magenta(cx, cy, false).0,
    );
    window::set_exclude_from_capture(raw, false).unwrap();
    window::set_click_through(raw, false).unwrap();
    settle();
    check("set_click_through(false) removes both styles it added", !ex(WS_EX_TRANSPARENT) && !ex(WS_EX_LAYERED));
    check("hit test reaches the window again", hit(cx, cy) == raw);

    window::set_tool_window(raw, true).unwrap();
    settle();
    check("set_tool_window(true) sets WS_EX_TOOLWINDOW", window::is_tool_window(raw).unwrap() && !ex(WS_EX_APPWINDOW));
    check("tool window stays visible and the foreground is unchanged", window::is_visible(raw) && foreground_kept());
    window::set_tool_window(raw, false).unwrap();
    settle();
    check("set_tool_window(false) clears it", !window::is_tool_window(raw).unwrap() && window::is_visible(raw));

    window::set_no_activate(raw, true).unwrap();
    check("set_no_activate(true) sets WS_EX_NOACTIVATE", ex(WS_EX_NOACTIVATE));
    window::set_no_activate(raw, false).unwrap();
    check("set_no_activate(false) clears it", !ex(WS_EX_NOACTIVATE));
    check("bounds unchanged by style changes", window::bounds(raw).unwrap() == target);
    check("foreground never changed", foreground_kept());

    // focus() must win against the foreground lock (this process is in the background), and
    // must be able to hand the foreground back afterwards.
    let focused = window::focus(raw);
    check(&format!("focus brings the window to the foreground (got {:?})", window::foreground()), focused && window::foreground() == Some(raw));
    if let Some(previous) = foreground_before {
        let restored = window::focus(previous);
        check(&format!("focus hands the foreground back to {previous:#x}"), restored);
    }

    unsafe {
        let _ = DestroyWindow(hwnd);
        let _ = UnregisterClassW(class, Some(instance.into()));
        let _ = windows::Win32::Graphics::Gdi::DeleteObject(brush.into());
    }
    common::pump_for(Duration::from_millis(50));
    check("window destroyed", window::bounds(raw).is_err());

    let failed: Vec<&str> = checks.iter().filter(|(_, ok)| !ok).map(|(n, _)| n.as_str()).collect();
    common::verdict(
        "probe_window",
        failed.is_empty(),
        &if failed.is_empty() { format!("{} checks passed", checks.len()) } else { format!("failed: {}", failed.join("; ")) },
    );
}
