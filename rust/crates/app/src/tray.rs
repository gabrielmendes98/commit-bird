//! The system tray (`createTray` / `trayTemplate` in `src/main.ts:690`).
use commit_bird_platform::tray::{Tray, TrayItem};
use gpui_kit::*;

use crate::{win, windows::AppWindows};

pub struct TrayState {
    pub tray: Option<Tray>,
    last: Vec<TrayItem>,
    appearance: crate::theme::Appearance,
    session: Option<bool>,
    pub panel: Option<(AnyWindowHandle, isize)>,
}

impl Global for TrayState {}

fn items(cx: &App) -> Vec<TrayItem> {
    let windows = cx.global::<AppWindows>();
    let state = &windows.store.read(cx).state;
    if state.access.locked() {
        return vec![
            TrayItem::item("open", "Check device access", true),
            TrayItem::Separator,
            TrayItem::item("quit", "Quit", true),
        ];
    }
    let stealth_key = crate::ui::kit::shortcut_chip(&state.setting("STEALTH_HOTKEY"));
    vec![
        TrayItem::item("open", "Open Commit Bird", true),
        TrayItem::item("companion", "Tray companion", true),
        TrayItem::item("stealth", &format!("Enter stealth mode: {stealth_key}"), state.stealth_available),
        TrayItem::item("settings", "Settings", true),
        TrayItem::item("history", "History", true),
        TrayItem::Separator,
        TrayItem::item("toggle", if state.listening { "Pause listening" } else if state.session_open() { "Resume listening" } else { "Background listener…" }, !state.busy),
        TrayItem::item("stop", "End meeting", state.session_open() && !state.busy),
        TrayItem::Separator,
        TrayItem::item("quit", "Quit", true),
    ]
}

pub fn create(cx: &mut App) {
    let items = items(cx);
    let (mut tray, error) = match Tray::new(crate::assets::tray_icon_png(), &items) {
        Ok(tray) => (Some(tray), None),
        Err(error) => (None, Some(error)),
    };
    if let Some(t) = tray.as_mut() { t.on_left_click("companion"); }
    cx.set_global(TrayState { tray, last: items, appearance: crate::theme::appearance(), session: None, panel: None });
    if let Some(error) = error {
        eprintln!("{error}");
        let store = cx.global::<AppWindows>().store.clone();
        store.update(cx, |s, cx| s.notify_user(error, true, cx));
    }
    refresh(cx);
}

/// Keeps menu enablement and the tooltip in sync (`refreshTray`, `setTrayRecording`).
pub fn refresh(cx: &mut App) {
    if !cx.has_global::<TrayState>() {
        return;
    }
    let next = items(cx);
    let (session, busy, label) = {
        let s = &cx.global::<AppWindows>().store.read(cx).state;
        (s.session_open().then_some(s.listening), s.busy, format!("Commit Bird — {} {}", s.capture_label(), s.clock().unwrap_or_default()))
    };
    let state = cx.global_mut::<TrayState>();
    let Some(tray) = state.tray.as_mut() else { return };
    let appearance = crate::theme::appearance();
    if state.appearance != appearance || state.session != session {
        let png = crate::assets::tray_icon_png();
        let updated = match session {
            Some(listening) => tray.set_session_icon(png, !listening),
            None => tray.set_icon(png),
        };
        match updated {
            Ok(()) => {
                state.appearance = appearance;
                state.session = session;
            }
            Err(error) => eprintln!("Could not update the tray icon: {error}"),
        }
    }
    if state.last != next {
        match tray.set_items(&next) {
            Ok(()) => state.last = next,
            Err(error) => eprintln!("{error}"),
        }
    }
    if let Err(error) = tray.set_tooltip(match session {
        Some(_) => &label,
        None if busy => "Commit Bird — working",
        None => commit_bird_platform::APP_NAME,
    }) {
        eprintln!("{error}");
    }
}

pub fn available(cx: &App) -> bool {
    cx.try_global::<TrayState>().is_some_and(|state| state.tray.is_some())
}

pub fn background(cx: &mut App) {
    if !available(cx) { return; }
    let windows = cx.global::<AppWindows>();
    if windows.store.read(cx).state.access.locked() {
        return crate::windows::open_workspace(cx);
    }
    if let Some((_, _, hwnd)) = &windows.workspace {
        win::hide(*hwnd);
    }
    let store = windows.store.clone();
    crate::controller::Store::dispatch(&store, crate::controller::Action::DismissOverlay, cx);
    cx.defer(crate::ui::companion::show);
}

pub fn dismiss(cx: &mut App) {
    if cx.has_global::<TrayState>()
        && let Some((handle, _)) = cx.global_mut::<TrayState>().panel.take() {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

pub fn set_visible(visible: bool, cx: &mut App) {
    if visible {
        if cx.has_global::<TrayState>() && cx.global::<TrayState>().tray.is_some() {
            return;
        }
        create(cx);
    } else if cx.has_global::<TrayState>() {
        dismiss(cx);
        cx.global_mut::<TrayState>().tray = None;
    }
}

pub fn poll(cx: &mut App) -> Vec<String> {
    if !cx.has_global::<TrayState>() {
        return Vec::new();
    }
    cx.global_mut::<TrayState>().tray.as_mut().map(|t| t.poll()).unwrap_or_default()
}
