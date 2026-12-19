//! The system tray (`createTray` / `trayTemplate` in `src/main.ts:690`).
use copilot_platform::tray::{Tray, TrayItem};
use gpui_kit::*;

use crate::windows::AppWindows;

pub struct TrayState {
    pub tray: Option<Tray>,
    last: Vec<TrayItem>,
    appearance: crate::theme::Appearance,
}

impl Global for TrayState {}

fn items(cx: &App) -> Vec<TrayItem> {
    let windows = cx.global::<AppWindows>();
    let state = &windows.store.read(cx).state;
    let stealth_key = crate::ui::kit::shortcut_chip(&state.setting("STEALTH_HOTKEY"));
    vec![
        TrayItem::item("open", "Open Meeting Copilot", true),
        TrayItem::item("stealth", &format!("Enter stealth mode: {stealth_key}"), state.stealth_available),
        TrayItem::item("settings", "Settings", true),
        TrayItem::item("history", "History", true),
        TrayItem::Separator,
        TrayItem::item("stop", "Stop listening", state.listening),
        TrayItem::Separator,
        TrayItem::item("quit", "Quit", true),
    ]
}

pub fn create(cx: &mut App) {
    let items = items(cx);
    let tray = Tray::new(crate::assets::tray_icon_png(), &items).ok();
    cx.set_global(TrayState { tray, last: items, appearance: crate::theme::appearance() });
    refresh(cx);
}

/// Keeps menu enablement and the tooltip in sync (`refreshTray`, `setTrayRecording`).
pub fn refresh(cx: &mut App) {
    if !cx.has_global::<TrayState>() {
        return;
    }
    let next = items(cx);
    let (listening, busy) = {
        let s = &cx.global::<AppWindows>().store.read(cx).state;
        (s.listening, s.busy)
    };
    let state = cx.global_mut::<TrayState>();
    let Some(tray) = state.tray.as_mut() else { return };
    let appearance = crate::theme::appearance();
    if state.appearance != appearance && tray.set_icon(crate::assets::tray_icon_png()).is_ok() {
        state.appearance = appearance;
    }
    if state.last != next {
        let _ = tray.set_items(&next);
        state.last = next;
    }
    let _ = tray.set_tooltip(if listening { "Meeting Copilot — listening" } else if busy { "Meeting Copilot — working" } else { "Meeting Copilot" });
}

pub fn set_visible(visible: bool, cx: &mut App) {
    if visible {
        if cx.has_global::<TrayState>() && cx.global::<TrayState>().tray.is_some() {
            return;
        }
        create(cx);
    } else if cx.has_global::<TrayState>() {
        cx.global_mut::<TrayState>().tray = None;
    }
}

pub fn poll(cx: &mut App) -> Vec<String> {
    if !cx.has_global::<TrayState>() {
        return Vec::new();
    }
    cx.global_mut::<TrayState>().tray.as_mut().map(|t| t.poll()).unwrap_or_default()
}
