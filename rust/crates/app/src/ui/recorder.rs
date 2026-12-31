//! A call hint never owns capture. The full window and edge controls both
//! observe the workspace's live checkpoint, including stops from other windows.
mod desk;
mod dock;
mod panel;
mod replay;
mod tools;
pub(crate) use replay::replay;

use super::{
    fields, home,
    kit::{self, icons},
    settings::Section,
};
use crate::{
    call_detection::Prompt,
    controller::{Action, Store, StoreEvent},
    model::Page,
    theme::{self as t, TypeStyles as _},
    win,
    windows::{self, AppWindows},
};
use desk::Desk;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::{path::PathBuf, time::Duration};

#[derive(Default)]
struct Windows {
    pending: bool,
    compact: bool,
    card: Option<(AnyWindowHandle, isize, Prompt)>,
    dock: Option<(AnyWindowHandle, isize, Entity<dock::Dock>)>,
    desk: Option<(AnyWindowHandle, isize, Entity<Desk>)>,
    failed: Option<Prompt>,
}
impl Global for Windows {}

pub(crate) fn handles(cx: &App) -> impl Iterator<Item = isize> + use<> {
    let state = cx.try_global::<Windows>();
    [
        state.and_then(|w| w.dock.as_ref().map(|d| d.1)),
        state.and_then(|w| w.card.map(|c| c.1)),
        state.and_then(|w| w.desk.as_ref().map(|d| d.1)),
    ]
    .into_iter()
    .flatten()
}
pub(crate) fn restore(hidden: Vec<(isize, bool)>, cx: &App) {
    for (hwnd, focused) in hidden {
        if let Some(w) = cx.try_global::<Windows>() {
            if w.card.is_some_and(|c| c.1 == hwnd) || w.dock.as_ref().is_some_and(|d| d.1 == hwnd) {
                win::show_no_activate(hwnd, true)
            }
            if !w.compact && w.desk.as_ref().is_some_and(|d| d.1 == hwnd) {
                win::show_again(hwnd, focused)
            }
        }
    }
}

pub(crate) fn install(store: Entity<Store>, cx: &mut App) {
    cx.set_global(Windows::default());
    cx.defer(sync);
    cx.observe(&store, |_, cx| cx.defer(sync)).detach();
    cx.on_window_closed(|cx, id| {
        let w = cx.global_mut::<Windows>();
        if w.desk.as_ref().is_some_and(|d| d.0.window_id() == id) {
            w.desk = None;
            w.compact = false;
            cx.defer(sync);
        } else if let Some((_, _, prompt)) = w.card.filter(|c| c.0.window_id() == id) {
            w.card = None;
            w.failed = Some(prompt);
        } else if w.dock.as_ref().is_some_and(|d| d.0.window_id() == id) {
            w.dock = None;
            cx.defer(sync);
        }
    })
    .detach();
}

pub(crate) fn after_start(cx: &mut App) {
    if cx.has_global::<Windows>() {
        cx.global_mut::<Windows>().pending = true;
        cx.defer(sync);
    }
}
pub(crate) fn button() -> kit::IconButton {
    kit::icon_button(
        "open-recorder",
        icons::WINDOW_RESTORE,
        "Open meeting recorder",
    )
    .probe("openRecorder")
    .on_click(|_, _, cx| cx.defer(open_live))
}
fn allowed(s: &Store) -> bool {
    !s.state.work_locked() && !s.state.stealth && !s.stealth_transition && s.services.is_some()
}
fn sync(cx: &mut App) {
    let store = cx.global::<AppWindows>().store.clone();
    let s = store.read(cx);
    let w = cx.global::<Windows>();
    let wanted = allowed(s);
    let start = w.pending && wanted && s.state.session_open();
    let pending = w.pending && wanted && !start && s.state.busy;
    let drop_desk = w
        .desk
        .as_ref()
        .is_some_and(|d| !wanted || !d.2.read(cx).valid(s));
    let finish = w.compact && !s.state.session_open();
    let prompt = s
        .state
        .call_prompt()
        .filter(|p| wanted && Some(*p) != w.failed);
    cx.global_mut::<Windows>().pending = pending;
    if drop_desk {
        close_desk(cx);
    }
    if start {
        open_live(cx);
    }
    if finish && !drop_desk {
        expand(cx);
    }
    if cx.global::<Windows>().card.map(|c| c.2) != prompt {
        close_card(cx);
        if let Some(prompt) = prompt {
            panel::open(prompt, store.clone(), cx)
        }
    }
    dock::sync(store, cx);
}
fn close_card(cx: &mut App) {
    if let Some((handle, _, _)) = cx.global_mut::<Windows>().card.take() {
        let _ = handle.update(cx, |_, w, _| w.remove_window());
    }
}
fn close_desk(cx: &mut App) {
    cx.global_mut::<Windows>().compact = false;
    if let Some((handle, _, _)) = cx.global_mut::<Windows>().desk.take() {
        let _ = handle.update(cx, |_, w, _| w.remove_window());
    }
}
fn expand(cx: &mut App) {
    cx.global_mut::<Windows>().compact = false;
    if let Some((_, hwnd, _)) = &cx.global::<Windows>().desk {
        win::show_and_focus(*hwnd);
    }
}
fn compact(cx: &mut App) {
    if cx.global::<Windows>().dock.is_none() {
        return;
    }
    if let Some((_, hwnd, _)) = &cx.global::<Windows>().desk {
        win::hide(*hwnd);
        cx.global_mut::<Windows>().compact = true;
        sync(cx);
    }
}
fn open_live(cx: &mut App) {
    let store = cx.global::<AppWindows>().store.clone();
    let s = store.read(cx);
    if !allowed(s) {
        return;
    }
    let Some(check) = s.checkpoint.as_ref() else {
        return;
    };
    show(store.clone(), check.review.clone(), None, cx);
}

/// Reopen the same private editor from a saved recap, without starting a device.
pub(crate) fn open_saved(id: String, cx: &mut App) {
    let store = cx.global::<AppWindows>().store.clone();
    let s = store.read(cx);
    if !allowed(s) || s.state.session_open() {
        return;
    }
    let result = s.review_record(&id).and_then(|review| {
        s.services
            .as_ref()
            .unwrap()
            .history
            .get(&id)
            .map(|meeting| (review, meeting))
    });
    match result {
        Ok((review, meeting)) => show(store, review, Some(meeting), cx),
        Err(e) => store.update(cx, |s, cx| s.notify_user(e, true, cx)),
    }
}

fn show(
    store: Entity<Store>,
    review: commit_bird_core::review::Review,
    saved: Option<commit_bird_core::history::Meeting>,
    cx: &mut App,
) {
    if let Some((_, _, desk)) = cx.global::<Windows>().desk.clone()
        && (desk.read(cx).id == review.meeting || !desk.update(cx, |v, cx| v.flush(cx)))
    {
        return expand(cx);
    }
    if saved.is_none() {
        close_card(cx);
    }
    close_desk(cx);
    let (x, y) = win::cursor_position();
    let area = win::work_area_at(x, y);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(x as f32), px(y as f32)),
            size(px(508.), px(760.)),
        ))),
        window_min_size: Some(size(px(420.), px(550.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Meeting recorder · Commit Bird".into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        show: false,
        focus: false,
        ..Default::default()
    };
    let opened = gpui_kit::open_window(options, cx, |w, cx| {
        let view = cx.new(|cx| Desk::new(store.clone(), review, saved, w, cx));
        let weak = view.downgrade();
        w.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |v, cx| v.flush(cx)).unwrap_or(true)
        });
        view
    });
    if let Ok((handle, view)) = opened
        && let Some(hwnd) = place(handle, false, area, &store, cx)
    {
        cx.global_mut::<Windows>().desk = Some((handle, hwnd, view));
        win::show_and_focus(hwnd);
        return;
    }
    windows::open_workspace(cx);
    store.update(cx, |s, cx| {
        s.notify_user(
            "Could not open the recorder. Listening controls are still available here.",
            true,
            cx,
        )
    });
}
fn place(
    handle: AnyWindowHandle,
    invitation: bool,
    area: (i32, i32, i32, i32),
    store: &Entity<Store>,
    cx: &mut App,
) -> Option<isize> {
    let protect = store.read(cx).state.screen_share_protection;
    let result = handle
        .update(cx, |_, window, cx| {
            let hwnd = win::hwnd_of(window)?;
            if protect {
                commit_bird_platform::window::set_exclude_from_capture(hwnd, true).ok()?;
            }
            if invitation {
                win::make_popup(hwnd);
                let _ = commit_bird_platform::window::set_tool_window(hwnd, true);
            }
            let scale = win::desktop_scale(window);
            let (left, top, width, height) = win::client_rect(hwnd);
            let (wx, wy, ww, wh) = win::window_rect(hwnd);
            let frame = (left - wx, top - wy, ww - width, wh - height);
            let desired = if invitation {
                ((364. * scale) as i32, (180. * scale) as i32)
            } else {
                (width, height)
            };
            let (x, y, width, height) = fit(area, desired, frame, (12. * scale) as i32, invitation);
            win::set_client_bounds(hwnd, x, y, width, height, invitation);
            window.bounds_changed(cx);
            #[cfg(target_os = "macos")]
            win::request_display(window);
            Some(hwnd)
        })
        .ok()
        .flatten();
    if result.is_none() {
        let _ = handle.update(cx, |_, w, _| w.remove_window());
    }
    result
}
fn settings(section: Section, cx: &mut App) {
    windows::open_workspace(cx);
    if let Some((_, view, _)) = cx.global::<AppWindows>().workspace.clone() {
        view.update(cx, |v, cx| v.open_settings_at(section, cx));
    }
}
fn row() -> Div {
    div().flex().items_center().gap(px(8.)).min_w_0()
}
fn column() -> Div {
    div().flex().flex_col().gap(px(10.)).min_h_0().min_w_0()
}
fn surface() -> Div {
    column()
        .size_full()
        .bg(t::page())
        .text_color(t::text())
        .font_family(t::FONT)
        .type_body()
        .border_1()
        .border_color(t::border())
}
fn mark() -> impl IntoElement {
    img(crate::assets::app_mark(false, 1.))
        .size(px(26.))
        .flex_none()
}
fn dispatch(
    store: &Entity<Store>,
    action: Action,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static + use<> {
    let store = store.clone();
    move |_, _, cx| Store::dispatch(&store, action.clone(), cx)
}

pub(crate) fn snapshot(cx: &App) -> serde_json::Value {
    let Some(w) = cx.try_global::<Windows>() else {
        return serde_json::Value::Null;
    };
    let panel = |hwnd, card| {
        serde_json::json!({
            "hwnd":hwnd, "rect":win::client_rect(hwnd), "shown":win::visible(hwnd),
            "controls":crate::ui::probe::recorder(card)
        })
    };
    serde_json::json!({
        "dock":w.dock.as_ref().map(|(_,hwnd,d)|serde_json::json!({
            "hwnd":hwnd,"rect":win::client_rect(*hwnd),"shown":win::visible(*hwnd),
            "expanded":d.read(cx).expanded,"controls":crate::ui::probe::dock()
        })),
        "card":w.card.map(|(_,hwnd,_)|panel(hwnd,true)),
        "desk":w.desk.as_ref().map(|(_,hwnd,_)|panel(*hwnd,false)),
        "state":w.desk.as_ref().map(|(_,_,v)|v.read(cx).snapshot(cx))
    })
}

/// Use the real frame after creation. Native title bars, scaling and negative
/// monitor origins all affect how much of the client can fit on screen.
fn fit(
    (x, y, w, h): (i32, i32, i32, i32),
    (cw, ch): (i32, i32),
    (left, top, dw, dh): (i32, i32, i32, i32),
    pad: i32,
    invitation: bool,
) -> (i32, i32, i32, i32) {
    let width = cw.min(w - dw - 2 * pad).max(1);
    let height = ch.min(h - dh - 2 * pad).max(1);
    let offset = if invitation {
        h - height - dh - pad
    } else {
        (h - height - dh) / 2
    };
    (
        x + left + (w - width - dw - pad).max(0),
        y + top + offset.max(0),
        width,
        height,
    )
}

#[cfg(test)]
mod tests {
    use super::fit;
    #[test]
    fn title_and_stop_fit_on_small_and_left_hand_displays() {
        let frame = (8, 32, 16, 40);
        assert_eq!(
            fit((-1366, 0, 1366, 728), (508, 760), frame, 12, false),
            (-528, 44, 508, 664)
        );
        assert_eq!(
            fit(
                (-1920, -150, 1920, 1080),
                (364, 180),
                (0, 0, 0, 0),
                12,
                true
            ),
            (-376, 738, 364, 180)
        );
    }
}
