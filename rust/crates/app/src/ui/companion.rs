//! The menu bar or notification-area panel controls the existing meeting.
//! Meters only read handles owned by the live transcription session.
use super::{
    audio, home,
    kit::{self, icons},
    probe,
};
use crate::controller::{Action, Store};
use crate::model::Page;
use crate::theme::{self as t, TypeStyles as _};
use crate::{tray, win, windows::AppWindows};
use commit_bird_core::{AudioSource, CaptureDevice};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::Duration;

struct Companion {
    store: Entity<Store>,
    mic: Entity<home::Waveform>,
    system: Entity<home::Waveform>,
}

/// Keep the popup inside the monitor's work area, including on a left-hand monitor.
fn position(
    (x, y, w, h): (i32, i32, i32, i32),
    width: i32,
    height: i32,
    margin: i32,
    menu_x: Option<i32>,
) -> (i32, i32) {
    if let Some(cursor) = menu_x {
        let right = x + (w - width - margin).max(0);
        return (
            (cursor - width / 2).clamp((x + margin).min(right), right),
            y + margin.min((h - height).max(0)),
        );
    }
    (
        x + (w - width - margin).max(0),
        y + (h - height - margin).max(0),
    )
}

pub fn show(cx: &mut App) {
    if !cx.has_global::<tray::TrayState>() {
        return;
    }
    let store = cx.global::<AppWindows>().store.clone();
    if store.read(cx).state.stealth { return; }
    if store.read(cx).state.access.locked() { return crate::windows::open_workspace(cx); }
    if let Some((_, hwnd)) = cx.global::<tray::TrayState>().panel {
        win::show_and_focus(hwnd);
        return;
    }
    let (mx, my) = win::cursor_position();
    let area = win::work_area_at(mx, my);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(mx as f32), px(my as f32)),
            size(px(356.), px(if crate::agents::CAN_SEND_AGENT { 384. } else { 332. })),
        ))),
        titlebar: None,
        kind: WindowKind::PopUp,
        focus: true,
        show: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let result = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx: &mut Context<Companion>| {
            cx.observe(&store, |_, _, cx| cx.notify()).detach();
            cx.observe_window_activation(window, |_, window, _| {
                if !window.is_window_active() {
                    window.remove_window();
                }
            })
            .detach();
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this
                        .update(cx, |panel, cx| {
                            if panel.store.read(cx).state.session_open() {
                                cx.notify();
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
            Companion {
                mic: cx.new(|_| home::Waveform::input(store.clone(), CaptureDevice::Microphone)),
                system: cx.new(|_| home::Waveform::input(store.clone(), CaptureDevice::System)),
                store: store.clone(),
            }
        })
    });
    let Ok((handle, _)) = result else {
        return crate::windows::open_workspace(cx);
    };
    let Ok(Some(hwnd)) = handle.update(cx, |_, window, _| {
        let hwnd = win::hwnd_of(window)?;
        win::make_popup(hwnd);
        let _ = commit_bird_platform::window::set_tool_window(hwnd, true);
        let (_, _, w, h) = win::client_rect(hwnd);
        let menu_x = cfg!(target_os = "macos").then_some(mx);
        let (x, y) = position(area, w, h, (12. * crate::win::desktop_scale(window)) as i32, menu_x);
        win::move_client(hwnd, x, y);
        Some(hwnd)
    }) else {
        return crate::windows::open_workspace(cx);
    };
    if store.read(cx).state.screen_share_protection
        && let Err(e) = commit_bird_platform::window::set_exclude_from_capture(hwnd, true)
    {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        store.update(cx, |s, cx| s.notify_user(format!("Could not protect the companion window. {e}"), true, cx));
        return crate::windows::open_workspace(cx);
    }
    cx.global_mut::<tray::TrayState>().panel = Some((handle, hwnd));
    win::show_and_focus(hwnd);
}

#[derive(Clone, Copy)]
enum Destination {
    Meeting,
    Devices,
    Agent,
}

fn open(target: Destination, window: &mut Window, cx: &mut App) {
    window.remove_window();
    let windows = cx.global::<AppWindows>();
    let store = windows.store.clone();
    let workspace = windows.workspace.clone();
    Store::dispatch(&store, Action::OpenPage(Page::Meeting), cx);
    if let Some((handle, view, _)) = workspace {
        let _ = handle.update(cx, |_, window, cx| match target {
            Destination::Devices => view.update(cx, audio::open_devices),
            Destination::Agent => home::open_agent(&view, window, cx),
            Destination::Meeting => {}
        });
    }
}

fn row() -> Div {
    div().flex().items_center().gap(px(8.)).min_w_0()
}
fn measured(id: &'static str, control: impl IntoElement) -> Div {
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .child(control)
        .child(probe::companion(id))
}

impl Render for Companion {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        probe::clear_companion();
        let store = self.store.read(cx);
        let s = &store.state;
        let active = s.session_open();
        let remote = s.workbench.agent.active().is_some() || s.workbench.agent.sending;
        let room = s.workbench.room.active().is_some();
        let heading = if active {
            s.capture_label()
        } else if room {
            "Voice room in progress"
        } else if remote {
            "Meeting agent active"
        } else if s.call_prompt().is_some() {
            "Possible call detected"
        } else {
            "Background listener"
        };
        let mast = row()
            .child(img(crate::assets::app_mark(false, 1.)).size(px(24.)))
            .child(kit::section_title(commit_bird_platform::APP_NAME).flex_1())
            .child(
                kit::icon_button("tray-full", icons::WINDOW_MAX, "Open meeting")
                    .on_click(|_, window, cx| open(Destination::Meeting, window, cx)),
            )
            .child(
                kit::icon_button("tray-hide", icons::DOWN, "Hide controls")
                    .on_click(|_, window, _| window.remove_window()),
            );
        let mut body = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .bg(t::page())
            .font_family(t::FONT)
            .text_color(t::text())
            .type_body()
            .border_1()
            .border_color(t::border())
            .p(px(16.))
            .child(mast)
            .child(kit::divider())
            .child(
                row()
                    .child(
                        div()
                            .type_heading()
                            .flex_1()
                            .text_color(if active {
                                s.capture_health().color()
                            } else {
                                t::strong()
                            })
                            .child(heading),
                    )
                    .children(s.clock().map(kit::help))
                    .children(s.call_prompt().map(|prompt| {
                        let store = self.store.clone();
                        div().relative()
                            .child(kit::icon_button("tray-dismiss-call", icons::CLOSE, "Dismiss this call")
                                .on_click(move |_, _, cx| Store::dispatch(&store, Action::DismissDetected(prompt), cx)))
                            .child(probe::companion("dismissCall"))
                    })),
            );
        let expand = measured(
            "open",
            kit::button("tray-open", "Open meeting")
                .full()
                .quiet()
                .on_click(|_, window, cx| open(Destination::Meeting, window, cx)),
        );
        if (room || remote) && !active {
            return body
                .child(kit::help("Open the meeting for its status and controls."))
                .child(row().child(expand));
        }
        body = body.child(kit::small(format!("Save to {}", s.workbench.listening_destination().name)).cut());
        let audio = s.audio_source();
        let mut inputs = div()
            .flex()
            .flex_col()
            .gap(px(9.))
            .p(px(11.))
            .bg(t::card())
            .rounded(t::RADIUS_8);
        for (kind, name, icon, wave, enabled) in [
            (
                CaptureDevice::Microphone,
                "Microphone",
                icons::MIC,
                &self.mic,
                audio != AudioSource::System,
            ),
            (
                CaptureDevice::System,
                "System audio",
                icons::LISTEN,
                &self.system,
                audio != AudioSource::Microphone,
            ),
        ] {
            if !enabled {
                continue;
            }
            let selected = store
                .audio_devices
                .get(kind)
                .as_ref()
                .map(|e| e.name.as_str())
                .unwrap_or(audio::DEFAULT_DEVICE);
            let right = if s.listening {
                let meter = store
                    .services
                    .as_ref()
                    .and_then(|svc| svc.capture.as_ref())
                    .and_then(|c| c.input(kind));
                if meter.is_none_or(|m| m.read().disconnected) {
                    kit::small("Offline").text_color(t::yellow_text())
                } else {
                    div().w(px(105.)).h(px(24.)).child(wave.clone())
                }
            } else {
                kit::small(selected).cut().flex_1().text_right()
            };
            inputs = inputs.child(
                row()
                    .child(kit::icon(icon, 16.))
                    .child(div().type_label().child(name))
                    .child(div().flex_1())
                    .child(right),
            );
        }
        let edit = measured(
            "devices",
            kit::button(
                "tray-audio",
                if s.listening {
                    "Audio controls"
                } else {
                    "Device check"
                },
            )
            .quiet()
            .full()
            .icon(icons::MODES)
            .on_click(|_, window, cx| open(Destination::Devices, window, cx)),
        );
        let toggle = self.store.clone();
        let failed = !s.listen_problem.is_empty();
        body = body.child(inputs).child(if failed {
            kit::small("Audio needs attention. Open the meeting to reconnect.")
                .text_color(t::yellow_text())
        } else if active {
            kit::small(home::audio_label(audio))
        } else {
            kit::small("No bot joins. Let everyone know before starting.")
        });
        let primary = if !s.transcription_ready() {
            kit::button("tray-setup", "Set up transcription")
                .primary()
                .full()
                .on_click(|_, window, cx| open(Destination::Devices, window, cx))
        } else {
            kit::button(
                "tray-toggle",
                if s.listening {
                    "Pause"
                } else if active {
                    "Resume"
                } else {
                    "Start listening"
                },
            )
            .icon(if s.listening {
                icons::PAUSE
            } else {
                icons::AUDIO
            })
            .primary()
            .full()
            .disabled(s.busy)
            .on_click(move |_, _, cx| {
                if let Some((_, v, _)) = cx.global::<AppWindows>().workspace.clone() {
                    v.update(cx, |v, cx| {
                        if v.audio.testing() {
                            v.audio.stop();
                            cx.notify();
                        }
                    });
                }
                Store::dispatch(&toggle, Action::OverlayAudio, cx);
                if toggle.read(cx).state.listening {
                    Store::dispatch(&toggle, Action::DismissOverlay, cx);
                }
            })
        };
        let end = self.store.clone();
        body = body
            .child(div().flex_1())
            .child(row().child(measured("toggle", primary)).when(active, |d| {
                d.child(measured(
                    "end",
                    kit::button("tray-end", "End meeting")
                        .full()
                        .danger()
                        .disabled(s.busy)
                        .on_click(move |_, _, cx| Store::dispatch(&end, Action::EndSession, cx)),
                ))
            }));
        body.child(row().child(edit).child(expand))
            .when(crate::agents::CAN_SEND_AGENT && !active, |d| d
                .child(kit::divider())
                .child(
                    row().child(kit::help("Can’t attend?")).child(measured(
                        "agent",
                        kit::button("tray-agent", "Send a meeting agent")
                            .quiet()
                            .full()
                            .icon(icons::AGENT)
                            .on_click(|_, window, cx| open(Destination::Agent, window, cx)),
                    )),
                )
            )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn positions_remain_inside_the_work_area() {
        assert_eq!(
            super::position((-1920, 0, 1920, 1032), 356, 354, 12, None),
            (-368, 666)
        );
        for menu_x in [None, Some(100)] {
            assert_eq!(super::position((30, 20, 330, 340), 356, 354, 12, menu_x), (30, 20));
        }
        assert_eq!(super::position((-1920, 24, 1920, 1010), 356, 354, 12, Some(-10)), (-368, 36));
        assert_eq!(super::position((0, 24, 1920, 1010), 356, 354, 12, Some(960)), (782, 36));
    }
}
