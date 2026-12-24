//! GPUI desktop adapter in AppKit points. The shared code calls the native
//! identifier an HWND for historical reasons. On macOS it is a window number.
use commit_bird_core::Rect;
use commit_bird_platform::{screen, window};

fn tuple(r: Rect) -> (i32, i32, i32, i32) {
    (r.x, r.y, r.width, r.height)
}

pub fn set_workspace_icons(_: isize, _: &mut gpui_kit::App) {
    // macOS uses the application bundle icon.
}

pub fn hide(number: isize) {
    let _ = window::hide(number);
}

pub fn hide_now(number: isize) {
    hide(number);
}

pub fn show_again(number: isize, focus: bool) {
    if focus {
        show_and_focus(number);
    } else {
        let _ = window::show_no_activate(number);
    }
}

pub fn show_no_activate(number: isize, topmost: bool) {
    let _ = window::set_topmost(number, topmost);
    let _ = window::show_no_activate(number);
}

pub fn show_and_focus(number: isize) {
    window::focus(number);
}

pub fn restore_normal(number: isize) {
    window::zoom(number, false);
}

pub fn maximize(number: isize) {
    window::zoom(number, true);
}

pub use window::{flush_composition, is_visible as visible, minimized};

pub fn foreground() -> isize {
    window::foreground().unwrap_or_default()
}

pub fn client_rect(number: isize) -> (i32, i32, i32, i32) {
    tuple(window::client_bounds(number).unwrap_or_default())
}

pub fn window_rect(number: isize) -> (i32, i32, i32, i32) {
    tuple(window::bounds(number).unwrap_or_default())
}

pub fn set_client_bounds(number: isize, x: i32, y: i32, width: i32, height: i32, topmost: bool) {
    let _ = window::set_client_bounds(
        number,
        Rect {
            x,
            y,
            width,
            height,
        },
    );
    if topmost {
        let _ = window::set_topmost(number, true);
    }
}

pub fn move_client(number: isize, x: i32, y: i32) {
    if let Ok(rect) = window::client_bounds(number) {
        let _ = window::set_client_bounds(number, Rect { x, y, ..rect });
    }
}

pub fn make_popup(number: isize) {
    if let Err(e) = window::make_popup(number) {
        eprintln!("{e}");
    }
}

pub fn cursor_position() -> (i32, i32) {
    window::cursor_position().unwrap_or_default()
}

pub fn work_area_at(x: i32, y: i32) -> (i32, i32, i32, i32) {
    tuple(
        window::work_area_for(Rect {
            x,
            y,
            width: 1,
            height: 1,
        })
        .unwrap_or_default(),
    )
}

pub fn capture_screen(x: i32, y: i32, width: i32, height: i32) -> Option<Vec<u8>> {
    screen::capture_rect_rgba(Rect {
        x,
        y,
        width,
        height,
    })
    .ok()
    .map(|shot| shot.rgba)
}
