//! Window management: the workspace window and the overlay (`openApplication`,
//! `createOverlay`, `resizeOverlay`, `moveOverlay`, `resetOverlayLayout` in `src/main.ts`).
use std::time::Duration;

use gpui_kit::*;

use crate::controller::{Action, Store, StoreEvent};
use crate::ui::overlay::{OverlayView, overlay_width};
use crate::ui::workspace::WorkspaceView;
use crate::win;

const INITIAL_HEIGHT: f32 = 140.;

pub struct AppWindows {
    pub store: Entity<Store>,
    pub workspace: Option<(AnyWindowHandle, Entity<WorkspaceView>, isize)>,
    pub overlay: Option<(AnyWindowHandle, Entity<OverlayView>, isize)>,
}

impl Global for AppWindows {}

fn overlay_options(x: f32, y: f32, width: f32, height: f32) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(x), px(y)), size(px(width), px(height))))),
        titlebar: None,
        focus: false,
        // GPUI on Windows applies `window_bounds` only when the window is shown at
        // creation; a hidden window keeps a default size. Show it unfocused, then hide.
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}

pub fn workspace_options(x: f32, y: f32) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(x), px(y)), size(px(crate::theme::WINDOW.0), px(crate::theme::WINDOW.1))))),
        titlebar: Some(TitlebarOptions { title: Some(commit_bird_platform::APP_NAME.into()), appears_transparent: true, traffic_light_position: None }),
        window_min_size: Some(size(px(crate::theme::WINDOW_MIN.0), px(crate::theme::WINDOW_MIN.1))),
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        app_id: Some("commit-bird".into()),
        ..Default::default()
    }
}

/// Opens the overlay window (hidden) and returns its handle, view and HWND.
pub fn create_overlay(store: Entity<Store>, backdrop: bool, bounds: Option<(f32, f32, f32)>, cx: &mut App) -> anyhow::Result<(AnyWindowHandle, Entity<OverlayView>, isize)> {
    let (_, _, aw, _) = win::work_area_at(0, 0);
    let width = overlay_width(store.read(cx).state.workbench.settings.overlay_layout, false);
    let (x, y, h) = bounds.unwrap_or((((aw as f32 - width) / 2.).max(0.), 32., INITIAL_HEIGHT));
    let (handle, view) = gpui_kit::open_window(overlay_options(x, y, width, h), cx, |window, cx| {
        cx.new(|cx| {
            let mut v = OverlayView::new(store.clone(), window, cx);
            v.backdrop = backdrop;
            v
        })
    })?;
    let hwnd = handle
        .update(cx, |_, window, cx| {
            // No DWM-drawn frame line around the transparent overlay.
            if let Some(h) = win::hwnd_of(window) {
                win::make_popup(h);
            }

            gpui_kit::base::Root::update(window, cx, |root, _, cx| {
                root.style().background = Some(transparent_black().into());
                cx.notify();
            });
            win::hwnd_of(window)
        })?
        .unwrap_or_default();
    Ok((handle, view, hwnd))
}

pub fn create_workspace(store: Entity<Store>, x: f32, y: f32, cx: &mut App) -> anyhow::Result<(AnyWindowHandle, Entity<WorkspaceView>, isize)> {
    let _ = &store;
    let (handle, stage) = gpui_kit::open_window(workspace_options(x, y), cx, |window, cx| {
        // GPUI's explicit quit mode otherwise destroys only this window and
        // leaves a live process, global shortcuts and the overlay behind.
        window.on_window_should_close(cx, |window, cx| {
            request_close(window, cx);
            false
        });
        let view = cx.new(|cx| WorkspaceView::new(store.clone(), window, cx));
        cx.new(|_| crate::ui::code::Stage::new(view))
    })?;
    let view = stage.read(cx).workspace.clone();
    let hwnd = handle.update(cx, |_, window, _| win::hwnd_of(window))?.unwrap_or_default();
    Ok((handle, view, hwnd))
}

pub fn request_close(window: &mut Window, cx: &mut App) {
    use crate::ui::kit;
    let windows = cx.global::<AppWindows>();
    let Some((_, view, _)) = &windows.workspace else { return };
    let store = windows.store.clone();
    let state = &store.read(cx).state;
    let session = state.session_open();
    let agent = state.workbench.agent.active().is_some() || state.workbench.agent.sending;
    let room = state.workbench.room.active().is_some();
    let view = view.clone();
    view.update(cx, |v, cx| {
        v.desktop.flush();
        v.page_state.recap.flush(cx);
    });
    let dirty = view.read(cx).has_unsaved_edits(None, cx);
    if !session && !agent && !room && !dirty {
        Store::dispatch(&store, Action::Quit, cx);
        return;
    }
    open_workspace(cx);
    kit::open_dialog("close-app", window, cx, move |_, cx| {
        let store = store.clone();
        let mut details = Vec::new();
        if session { details.push("Your transcript will be saved on this PC. Unfinished notes and draft tickets resume when you reopen the app."); }
        if room { details.push("You’ll leave the voice room."); }
        if agent { details.push("Quitting won’t recall a meeting agent. You can recover its transcript when you reopen the app."); }
        if dirty { details.push("Unsaved changes will be discarded."); }
        let mut dialog = kit::dialog("Quit Commit Bird?").sentence(details.join(" "));
        if session && !store.read(cx).state.access.locked() && crate::tray::available(cx) {
            dialog = dialog.body(kit::button("close-to-tray", "Keep meeting in tray").raised().probe("closeToTray")
                .on_click(|_, window, cx| {
                    kit::close_dialog("close-app", window, cx);
                    crate::tray::background(cx);
                }));
        }
        dialog.action(kit::button("confirm-quit", if session { "End and quit" } else { "Quit" })
            .danger().probe("confirmQuit").disabled(session && store.read(cx).state.busy)
            .on_click(move |_, window, cx| {
                kit::close_dialog("close-app", window, cx);
                store.update(cx, |s, cx| s.finish_and_quit(cx));
            }))
    });
}

/// Overlay max height in logical pixels: 55% of the work area (`overlayMaxHeight`).
pub fn overlay_max_height(hwnd: isize, scale: f32) -> f32 {
    let (x, y, _, _) = win::window_rect(hwnd);
    let (_, _, _, ah) = win::work_area_at(x, y);
    max_height_for_work_area(ah, scale)
}

fn max_height_for_work_area(height: i32, scale: f32) -> f32 {
    (height as f32 / scale * 0.55).round()
}

/// Resizes the overlay to its content (`resizeOverlay`) and keeps it on the work area.
/// Height changes go through GPUI's own `resize` (it ignores sizes set behind its back).
pub fn fit_overlay(window: &mut Window, width: f32, content: f32) {
    let Some(hwnd) = win::hwnd_of(window) else { return };
    if content <= 0. || !win::visible(hwnd) {
        return;
    }
    let scale = crate::win::desktop_scale(window);
    let (x, y, w, h) = win::client_rect(hwnd);
    let (ax, ay, aw, ah) = win::work_area_at(x, y);
    let width = width.min((aw as f32 / scale).floor());
    let height = content.min(max_height_for_work_area(ah, scale)).ceil();
    let target = ((width * scale).round() as i32, (height * scale).round() as i32);
    if (target.0 - w).abs() <= 1 && (target.1 - h).abs() <= 1 {
        return;
    }
    // Keep the top centre steady when a layout changes or the panel collapses.
    window.resize(size(px(width), px(height)));
    let r = commit_bird_layout(x + (w - target.0) / 2, y, target.0, target.1, ax, ay, aw, ah);
    if (r.0, r.1) != (x, y) {
        win::move_client(hwnd, r.0, r.1);
    }
}

/// Catches content changes the view did not report (a window shown again, a new display).
pub fn start_overlay_autosize(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(40)).await;
            cx.update(|cx| {
                let Some(windows) = cx.try_global::<AppWindows>() else { return };
                let Some((handle, view, hwnd)) = windows.overlay.clone() else { return };
                if win::visible(hwnd) {
                    let (width, content) = (view.read(cx).content_width, view.read(cx).content_height);
                    let _ = handle.update(cx, |_, window, _| fit_overlay(window, width, content));
                }
            });
        }
    })
    .detach();
}

/// `constrainOverlay` from `src/overlay-layout.ts`.
#[allow(clippy::too_many_arguments)]
pub fn commit_bird_layout(x: i32, y: i32, w: i32, h: i32, ax: i32, ay: i32, aw: i32, ah: i32) -> (i32, i32, i32, i32) {
    let width = w.min(aw);
    let height = h.min(ah);
    (x.max(ax).min(ax + aw - width), y.max(ay).min(ay + ah - height), width, height)
}

pub fn show_overlay(cx: &mut App) {
    if let Some(windows) = cx.try_global::<AppWindows>() {
        if let Some((_, _, hwnd)) = windows.overlay {
            win::show_no_activate(hwnd, true);
        }
    }
}

pub fn hide_overlay(cx: &mut App) {
    if let Some(windows) = cx.try_global::<AppWindows>() {
        if let Some((_, _, hwnd)) = windows.overlay {
            win::hide(hwnd);
        }
    }
}

/// Apply protection to all our windows before publishing the new UI state.
/// A failed call can still change a window, so roll it back as well.
fn apply_to_windows(
    handles: &[isize],
    enabled: bool,
    mut set: impl FnMut(isize, bool) -> Result<(), String>,
) -> Result<(), String> {
    for (index, &handle) in handles.iter().enumerate() {
        if let Err(cause) = set(handle, enabled) {
            let mut error = format!("Could not change screen-share protection. {cause}");
            for &prior in handles[..=index].iter().rev() {
                if let Err(rollback) = set(prior, !enabled) {
                    error.push_str(&format!(" Could not restore a window. {rollback}"));
                }
            }
            return Err(error);
        }
    }
    Ok(())
}

pub fn set_protection(enabled: bool, cx: &App) -> Result<(), String> {
    let windows = cx.global::<AppWindows>();
    let panel = cx.try_global::<crate::tray::TrayState>().and_then(|s| s.panel).map(|p| p.1);
    let handles = [windows.overlay.as_ref().map(|o| o.2), windows.workspace.as_ref().map(|w| w.2), panel];
    let handles: Vec<_> = handles.into_iter().flatten().chain(crate::ui::recorder::handles(cx)).collect();
    apply_to_windows(&handles, enabled, commit_bird_platform::window::set_exclude_from_capture)
}

/// Always attempt every restore operation, even if the previous one failed.
pub fn configure_stealth(enabled: bool, cx: &App) -> Result<(), String> {
    use commit_bird_platform::window;
    let windows = cx.global::<AppWindows>();
    let mut result = Ok(());
    if let Some((_, _, hwnd)) = &windows.overlay {
        result = result.and(window::set_click_through(*hwnd, enabled));
        result = result.and(window::set_no_activate(*hwnd, enabled));
    } else if enabled {
        return Err("The floating overlay could not be created.".into());
    }
    if let Some((_, _, hwnd)) = &windows.workspace {
        result = result.and(window::set_tool_window(*hwnd, enabled));
    }
    #[cfg(target_os = "macos")]
    {
        result = result.and(window::set_accessory(enabled));
    }
    if enabled && result.is_ok() && let Some((_, _, hwnd)) = &windows.workspace {
        window::hide(*hwnd)?;
    }
    result
}

/// Handles window-level store events.
pub fn on_store_event(event: &StoreEvent, cx: &mut App) {
    match event {
        StoreEvent::OverlayVisibility(true) => show_overlay(cx),
        StoreEvent::OverlayVisibility(false) => hide_overlay(cx),
        // `overlay.focus()`: the keyboard goes to the composer, not to the app in front.
        StoreEvent::FocusComposer => {
            if let Some((_, _, hwnd)) = cx.try_global::<AppWindows>().and_then(|w| w.overlay.clone()) {
                if !commit_bird_platform::window::focus(hwnd) {
                    win::show_and_focus(hwnd);
                }
            }
        }
        StoreEvent::MoveOverlay(dx, dy) => {
            if let Some((_, _, hwnd)) = cx.try_global::<AppWindows>().and_then(|w| w.overlay.clone()) {
                let (x, y, w, h) = win::client_rect(hwnd);
                let (ax, ay, aw, ah) = win::work_area_at(x + dx, y + dy);
                let r = commit_bird_layout(x + dx, y + dy, w, h, ax, ay, aw, ah);
                win::move_client(hwnd, r.0, r.1);
            }
        }
        StoreEvent::ResetOverlay => {
            if let Some((_, _, hwnd)) = cx.try_global::<AppWindows>().and_then(|w| w.overlay.clone()) {
                let (_, _, w, h) = win::client_rect(hwnd);
                let (ax, ay, aw, ah) = overlay_work_area(cx);
                let r = commit_bird_layout(ax + (aw - w) / 2, ay + 32, w, h, ax, ay, aw, ah);
                win::move_client(hwnd, r.0, r.1);
            }
        }
        StoreEvent::WorkspaceRequested | StoreEvent::OpenPage(_) => open_workspace(cx),
        StoreEvent::StealthChanged(enabled) => crate::tray::set_visible(!enabled, cx),
        StoreEvent::Quit => {
            if let Some((_, v, _)) = cx.global::<AppWindows>().workspace.clone() {
                v.update(cx, |v, cx| {
                    v.desktop.flush();
                    v.page_state.recap.flush(cx);
                });
            }
            cx.quit()
        },
        _ => {}
    }
}

/// Esc and the in-window shortcuts. Like `before-input-event` (`attachLocalShortcuts`) and
/// the `keydown` listener on `window` in overlay.js, this runs whichever element has the
/// focus, and before text fields use the key themselves.
pub fn intercept_keys(cx: &mut App) {
    cx.intercept_keystrokes(|event, window, cx| {
        let Some(windows) = cx.try_global::<AppWindows>() else { return };
        let is = |handle: &AnyWindowHandle| handle.window_id() == window.window_handle().window_id();
        let in_overlay = windows.overlay.as_ref().is_some_and(|o| is(&o.0));
        let in_workspace = windows.workspace.as_ref().is_some_and(|w| is(&w.0));
        let store = windows.store.clone();
        let key = &event.keystroke;
        if in_overlay && key.key == "escape" && !key.modifiers.modified() {
            Store::dispatch(&store, Action::DismissOverlay, cx);
            cx.stop_propagation();
        } else if in_workspace && key.key == "escape" && !key.modifiers.modified() && crate::ui::kit::escape(window, cx) {
            // It closed the menu or the dialog that was open.
            cx.stop_propagation();
        } else if in_workspace && !store.read(cx).shortcuts_off() && crate::ui::desktop::key(key, window, cx) {
            cx.stop_propagation();
        } else if (in_overlay || in_workspace) && crate::shortcuts::handle_local(&store, key, in_workspace, cx) {
            cx.stop_propagation();
        }
    })
    .detach();
}

pub fn open_workspace(cx: &mut App) {
    let Some(windows) = cx.try_global::<AppWindows>() else { return };
    if windows.store.read(cx).state.stealth {
        return;
    }
    if let Some((_, _, hwnd)) = windows.workspace.clone() {
        if win::visible(hwnd) || hwnd != 0 {
            win::show_and_focus(hwnd);
            return;
        }
    }
    let store = windows.store.clone();
    if let Ok(created) = create_workspace(store, 200., 120., cx) {
        created.1.read(cx).desktop.restore(created.2);
        win::set_workspace_icons(created.2, cx);
        let handle = created.0;
        cx.global_mut::<AppWindows>().workspace = Some(created);
        cx.on_window_closed(move |cx, id| {
            if id == handle.window_id() {
                if cx.has_global::<AppWindows>() {
                    cx.global_mut::<AppWindows>().workspace = None;
                }
            }
        })
        .detach();
    }
}

/// The work area for the overlay preference (`selectedDisplay()`): primary, the display
/// under the cursor, or a display index.
pub fn overlay_work_area(cx: &App) -> (i32, i32, i32, i32) {
    let preference = cx.try_global::<AppWindows>().map(|w| w.store.read(cx).state.setting("OVERLAY_DISPLAY")).unwrap_or_default();
    match preference.as_str() {
        "cursor" => {
            let (x, y) = win::cursor_position();
            win::work_area_at(x, y)
        }
        other => {
            if let Ok(index) = other.parse::<usize>() {
                if let Ok(displays) = commit_bird_platform::screen::displays() {
                    if let Some(d) = displays.iter().find(|d| d.index == index) {
                        return (d.work_area.x, d.work_area.y, d.work_area.width, d.work_area.height);
                    }
                }
            }
            win::work_area_at(0, 0)
        }
    }
}

#[cfg(test)]
mod protection_tests {
    use super::apply_to_windows;
    use core::prelude::v1::test;

    #[test]
    fn rollback_includes_partial_failure_and_stops_before_other_windows() {
        let mut attempts = Vec::new();
        let result = apply_to_windows(&[11, 22, 33], true, |handle, on| {
            attempts.push((handle, on));
            if handle == 22 && on { Err("rejected".into()) } else { Ok(()) }
        });
        assert!(result.unwrap_err().contains("rejected"));
        assert_eq!(attempts, [(11, true), (22, true), (22, false), (11, false)]);
    }

    #[test]
    fn failed_restore_is_reported() {
        let result = apply_to_windows(&[11], false, |_, on| {
            Err(if on { "restore failed" } else { "update failed" }.into())
        });
        let message = result.unwrap_err();
        assert!(message.contains("update failed") && message.contains("restore failed"));
    }
}
