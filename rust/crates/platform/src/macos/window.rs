//! Main-thread AppKit operations. Resolving a window number or requesting
//! a display pass borrows a live GPUI view for the call only.
use commit_bird_core::Rect;
use std::ffi::c_void;

unsafe extern "C" {
    fn mc_register_app_icon();
    fn mc_window_number(view: *mut c_void) -> isize;
    fn mc_request_display(view: *mut c_void) -> bool;
    fn mc_foreground() -> isize;
    fn mc_hide(number: isize) -> bool;
    fn mc_show(number: isize, focus: bool) -> bool;
    fn mc_visible(number: isize) -> bool;
    fn mc_minimized(number: isize) -> bool;
    fn mc_zoom(number: isize, maximize: bool);
    fn mc_bounds(number: isize, client: bool, output: *mut Rect) -> bool;
    fn mc_set_bounds(number: isize, client: bool, rect: Rect) -> bool;
    fn mc_topmost(number: isize, on: bool) -> bool;
    fn mc_click_through(number: isize, on: bool) -> bool;
    fn mc_click_through_enabled(number: isize) -> bool;
    fn mc_protection(number: isize, on: bool) -> bool;
    fn mc_protection_requested(number: isize) -> bool;
    fn mc_tool(number: isize, on: bool) -> bool;
    fn mc_tool_enabled(number: isize) -> bool;
    fn mc_accessory(on: bool) -> bool;
    fn mc_no_activate(number: isize, on: bool) -> bool;
    fn mc_popup(number: isize) -> bool;
    fn mc_cursor(x: *mut i32, y: *mut i32) -> bool;
    fn mc_flush();
}

fn require(ok: bool, action: &str) -> Result<(), String> {
    ok.then_some(())
        .ok_or_else(|| format!("AppKit could not {action}."))
}

/// # Safety
/// The view must be a live AppKit NSView on its main thread for this call.
pub unsafe fn number_for_view(view: *mut c_void) -> Option<isize> {
    let number = unsafe { mc_window_number(view) };
    (number > 0).then_some(number)
}

/// Make the bundled icon available before AppKit constructs window tabs.
pub fn register_app_icon() {
    // SAFETY: The bridge checks the main thread and owns the image.
    unsafe { mc_register_app_icon() }
}

pub fn foreground() -> Option<isize> {
    let number = unsafe { mc_foreground() };
    (number > 0).then_some(number)
}

pub fn hide(number: isize) -> Result<(), String> {
    require(unsafe { mc_hide(number) }, "hide the window")
}

pub fn show_no_activate(number: isize) -> Result<(), String> {
    require(unsafe { mc_show(number, false) }, "show the window")
}

pub fn focus(number: isize) -> bool {
    unsafe { mc_show(number, true) }
}

/// Mark the backing layer for an asynchronous display pass without focusing it.
///
/// # Safety
/// The NSView must be live on its main thread for the duration of the call.
pub unsafe fn request_display(view: *mut c_void) -> bool {
    unsafe { mc_request_display(view) }
}

pub fn is_visible(number: isize) -> bool {
    unsafe { mc_visible(number) }
}

pub fn minimized(number: isize) -> bool {
    unsafe { mc_minimized(number) }
}

pub fn zoom(number: isize, maximize: bool) {
    unsafe { mc_zoom(number, maximize) }
}

fn read_bounds(number: isize, client: bool) -> Result<Rect, String> {
    let mut rect = Rect::default();
    require(
        unsafe { mc_bounds(number, client, &mut rect) },
        "read window bounds",
    )?;
    Ok(rect)
}

pub fn bounds(number: isize) -> Result<Rect, String> {
    read_bounds(number, false)
}

pub fn client_bounds(number: isize) -> Result<Rect, String> {
    read_bounds(number, true)
}

pub fn set_bounds(number: isize, rect: Rect) -> Result<(), String> {
    require(
        unsafe { mc_set_bounds(number, false, rect) },
        "set window bounds",
    )
}

pub fn set_client_bounds(number: isize, rect: Rect) -> Result<(), String> {
    require(
        unsafe { mc_set_bounds(number, true, rect) },
        "set content bounds",
    )
}

pub fn set_topmost(number: isize, on: bool) -> Result<(), String> {
    require(unsafe { mc_topmost(number, on) }, "set the window level")
}

pub fn set_click_through(number: isize, on: bool) -> Result<(), String> {
    require(
        unsafe { mc_click_through(number, on) },
        "change mouse handling",
    )
}

pub fn is_click_through(number: isize) -> Result<bool, String> {
    bounds(number)?;
    Ok(unsafe { mc_click_through_enabled(number) })
}

pub fn set_exclude_from_capture(number: isize, on: bool) -> Result<(), String> {
    require(
        unsafe { mc_protection(number, on) },
        "set window sharing preferences",
    )
}

/// Reports the requested flag only. Actual receiver behavior depends on the capturing app.
pub fn is_excluded_from_capture(number: isize) -> Result<bool, String> {
    bounds(number)?;
    Ok(unsafe { mc_protection_requested(number) })
}

pub fn set_tool_window(number: isize, on: bool) -> Result<(), String> {
    require(unsafe { mc_tool(number, on) }, "change window cycling")
}

pub fn is_tool_window(number: isize) -> Result<bool, String> {
    bounds(number)?;
    Ok(unsafe { mc_tool_enabled(number) })
}

pub fn set_accessory(on: bool) -> Result<(), String> {
    require(unsafe { mc_accessory(on) }, "change Dock visibility")
}

pub fn set_no_activate(number: isize, on: bool) -> Result<(), String> {
    require(
        unsafe { mc_no_activate(number, on) },
        "change window activation",
    )
}

pub fn make_popup(number: isize) -> Result<(), String> {
    require(unsafe { mc_popup(number) }, "configure the floating window")
}

pub fn cursor_position() -> Result<(i32, i32), String> {
    let (mut x, mut y) = (0, 0);
    require(
        unsafe { mc_cursor(&mut x, &mut y) },
        "read the mouse position",
    )?;
    Ok((x, y))
}

pub fn work_area_for(bounds: Rect) -> Result<Rect, String> {
    crate::screen::nearest_display(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2)
        .map(|display| display.work_area)
}

pub fn flush_composition() {
    unsafe { mc_flush() }
}
