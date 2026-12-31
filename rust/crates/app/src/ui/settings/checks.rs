//! No microphone access from a provider check. The device test has no transcriber.
mod headset;

use super::Section;
use crate::diagnostics::{Check, Snapshot};
use crate::model::{AppState, Page};
use crate::ui::{kit, workspace::WorkspaceView};
use commit_bird_ai::stt::{CloudTranscriber, SttTarget};
use commit_bird_core::config::{self, SttProvider};
use commit_bird_platform::audio;
use gpui_kit::*;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub(crate) struct Panel {
    speech: Speech,
    inventory: Option<Task<()>>,
    devices: Option<audio::Inventory>,
    inventory_failed: bool,
    mouse: Mouse,
    headset: Option<headset::Run>,
    signal: headset::Progress,
}

#[derive(Default)]
struct Speech {
    confirming: bool,
    pending: Option<CancellationToken>,
    result: Option<Result<&'static str, &'static str>>,
}

impl Drop for Speech {
    fn drop(&mut self) {
        if let Some(token) = self.pending.take() {
            token.cancel();
        }
    }
}

fn occupied(s: &AppState) -> bool {
    s.work_locked()
        || s.busy
        || s.session_open()
        || s.listening
        || s.stealth
        || s.workbench.room.active().is_some()
        || s.workbench.agent.active().is_some()
}

pub(in crate::ui) fn follow(v: &mut WorkspaceView, cx: &Context<WorkspaceView>) {
    let state = &v.store.read(cx).state;
    let section = v.settings.place.section;
    if state.page != Page::Settings || state.work_locked() || v.onboarding.showing(state) {
        v.checks = Panel::default();
        return;
    }
    if section != Section::Transcription
        || occupied(state)
        || v.checks
            .speech
            .pending
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
        || v.settings_changed(state, cx)
    {
        v.checks.speech = Speech::default();
    }
    if section != Section::Diagnostics || occupied(state) || v.audio.testing() {
        v.checks.stop();
    }
}

pub(super) fn speech_controls(
    v: &WorkspaceView,
    s: &AppState,
    cloud: bool,
    cx: &Context<WorkspaceView>,
) -> Div {
    let speech = &v.checks.speech;
    let dirty = v.settings_changed(s, cx);
    let busy = occupied(s);
    let unavailable = dirty || busy || (cloud && !s.has_stt_key);
    let label = if dirty {
        "Save or reset edits before testing the saved settings."
    } else if busy {
        "Finish the current session or operation before testing."
    } else if cloud && !s.has_stt_key {
        "Save a transcription key first."
    } else if speech.pending.is_some() {
        "Checking the saved provider…"
    } else if speech.confirming {
        "Send one second of generated silence to the saved provider? Charges may apply. No microphone or meeting audio is used."
    } else if s.local_transcription() {
        s.speech.hint()
    } else if let Some(result) = speech.result {
        result.unwrap_or_else(|s| s)
    } else if cloud {
        "Check model access without uploading audio. This does not verify quota."
    } else {
        "Review access on this device without sending audio."
    };
    let mut controls = div().flex().flex_wrap().gap(px(8.));
    if speech.pending.is_some() || speech.confirming {
        controls = controls.child(
            kit::button("cancel-provider-check", "Cancel")
                .probe("cancelSpeechCheck")
                .on_click(cx.listener(|v, _, _, cx| {
                    v.checks.speech = Speech::default();
                    cx.notify();
                })),
        );
        if speech.confirming {
            controls = controls.child(
                kit::button("send-provider-check", "Send silence")
                    .raised()
                    .probe("sendSilence")
                    .disabled(unavailable)
                    .on_click(cx.listener(|v, _, _, cx| check_speech(v, true, cx))),
            );
        }
    } else {
        controls = controls.child(
            kit::button("check-provider", "Test connection")
                .raised()
                .probe("checkSpeech")
                .disabled(unavailable)
                .on_click(cx.listener(|v, _, _, cx| check_speech(v, false, cx))),
        );
        if cloud {
            controls = controls.child(
                kit::button("try-provider", "Test audio…")
                    .probe("sampleSpeech")
                    .disabled(unavailable)
                    .on_click(cx.listener(|v, _, _, cx| {
                        if v.checks.speech.pending.is_none() {
                            v.checks.speech.confirming = true;
                            cx.notify();
                        }
                    })),
            );
        }
    }
    super::rows().child(
        kit::settings_row("Provider check", label)
            .control(controls)
            .width(super::CONTROL),
    )
}

fn check_speech(v: &mut WorkspaceView, sample: bool, cx: &mut Context<WorkspaceView>) {
    cx.notify();
    let store = v.store.read(cx);
    let s = &store.state;
    if v.settings.place.section != Section::Transcription
        || occupied(s)
        || v.settings_changed(s, cx)
        || v.checks.speech.pending.is_some()
        || sample != v.checks.speech.confirming
    {
        return;
    }
    let Some(access) = store.device_action() else {
        return;
    };
    let Some(svc) = &store.services else { return };
    let speech = &mut v.checks.speech;
    speech.confirming = false;
    let Ok(cfg) = config::read_transcription_config(&svc.env) else {
        speech.result = Some(Err("Check the saved provider settings."));
        return;
    };
    match cfg.provider {
        SttProvider::Included => {
            speech.result = Some(if s.transcription_ready() {
                Ok("Signed in with access. Remaining usage is verified by the service.")
            } else {
                Err("Sign in and check your included access.")
            });
            return;
        }
        SttProvider::Macos => {
            // The system helper already reports installation and language support.
            // Refresh it on demand without opening a microphone.
            speech.result = None;
            v.store.update(cx, |store, cx| {
                store.inspect_speech(cx);
                cx.notify();
            });
            return;
        }
        _ => {}
    }
    let target = SttTarget {
        provider: cfg.provider.as_str().into(),
        model: cfg.model,
        api_key: cfg.api_key,
        url: cfg.url,
    };
    let language = svc.env.get("MEETING_AUDIO_LANGUAGE").cloned().unwrap_or_default();
    speech.result = None;
    speech.pending = Some(access.clone());
    let token = access.clone();
    let job = svc.runtime.spawn(async move {
        CloudTranscriber::new(target, &language)
            .with_timeout(Duration::from_secs(12))
            .check(sample, token)
            .await
    });
    cx.spawn(async move |this, cx| {
        let result = job.await.unwrap_or(Err("Provider check interrupted."));
        let _ = this.update(cx, |v, cx| {
            if access.is_cancelled() {
                return;
            }
            let speech = &mut v.checks.speech;
            speech.pending = None;
            speech.result = Some(result.map(|_| {
                if sample {
                    "Provider accepted the silent sample. This checks access, not speech accuracy."
                } else {
                    "Model accessible. No audio sent. Quota and transcription access remain unverified."
                }
            }));
            cx.notify();
        });
    })
    .detach();
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
enum Mouse {
    #[default]
    Idle,
    Back,
    Forward,
    Right,
    Dismiss,
    Done,
    Stopped,
}

impl Mouse {
    fn active(self) -> bool {
        matches!(self, Self::Back | Self::Forward | Self::Right | Self::Dismiss)
    }
    fn prompt(self) -> &'static str {
        match self {
            Self::Idle => "Check Back, Forward, right-click and Escape without leaving Settings.",
            Self::Back => "1 of 4 · Press the Back button on your mouse here.",
            Self::Forward => "2 of 4 · Now press Forward.",
            Self::Right => "3 of 4 · Right-click here.",
            Self::Dismiss => "4 of 4 · Press Escape to dismiss this test.",
            Self::Done => "Passed. Back, Forward, right-click and Escape received.",
            Self::Stopped => "Stopped before completion.",
        }
    }
    fn press(&mut self, button: MouseButton) {
        *self = match (*self, button) {
            (Self::Back, MouseButton::Navigate(NavigationDirection::Back)) => Self::Forward,
            (Self::Forward, MouseButton::Navigate(NavigationDirection::Forward)) => Self::Right,
            (Self::Right, MouseButton::Right) => Self::Dismiss,
            _ => *self,
        };
    }
}

pub(in crate::ui) fn escape(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) -> bool {
    if v.checks.mouse == Mouse::Dismiss {
        v.checks.mouse = Mouse::Done;
    } else if v.checks.mouse.active() || v.checks.headset.is_some() {
        v.checks.stop();
    } else if v.checks.speech.pending.is_some() || v.checks.speech.confirming {
        v.checks.speech = Speech::default();
    } else {
        return false;
    }
    cx.notify();
    true
}

pub(super) fn mouse(
    v: &mut WorkspaceView,
    e: &MouseDownEvent,
    _: &mut Window,
    cx: &mut Context<WorkspaceView>,
) {
    if v.checks.mouse.active() && v.settings.place.section == Section::Diagnostics {
        cx.stop_propagation();
        v.checks.mouse.press(e.button);
        cx.notify();
    }
}

impl Panel {
    pub(crate) fn summary(&self) -> serde_json::Value {
        serde_json::json!({
            "mouse": format!("{:?}",self.mouse),
            "headsetRunning": self.headset.is_some(),
            "localComplete": self.devices.is_some() || self.inventory_failed,
            "connection": self.speech.result.map(|r|r.is_ok()),
        })
    }

    fn stop(&mut self) {
        if self.mouse.active() {
            self.mouse = Mouse::Stopped;
        }
        if self.headset.take().is_some() {
            self.signal.stop();
        }
        self.inventory = None;
    }
    fn snapshot(&self, s: &AppState, choice: &audio::Selection) -> Snapshot {
        let device = |k| {
            let Some(list) = &self.devices else {
                return if self.inventory_failed {
                    Check::Unavailable
                } else {
                    Check::Unchecked
                };
            };
            let selected = choice.get(k).as_ref().or(list.defaults.get(k).as_ref());
            if selected.is_some_and(|d| list.available.get(k).iter().any(|item| item.id == d.id)) {
                Check::Available
            } else {
                Check::Unavailable
            }
        };
        let configured = |ready| {
            if ready {
                Check::Configured
            } else {
                Check::Incomplete
            }
        };
        Snapshot {
            microphone: if s.microphone_denied {
                Check::Unavailable
            } else {
                device(commit_bird_core::CaptureDevice::Microphone)
            },
            output: device(commit_bird_core::CaptureDevice::System),
            transcription: configured(s.transcription_ready()),
            assistant: configured(s.agent_ready),
            mouse: match self.mouse {
                Mouse::Idle => Check::Unchecked,
                Mouse::Done => Check::Passed,
                _ => Check::Incomplete,
            },
            headset: self.signal.result(),
        }
    }
}

fn scan(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    if occupied(&v.store.read(cx).state) || v.checks.inventory.is_some() {
        return;
    }
    let job = cx.background_executor().spawn(async { audio::inventory() });
    v.checks.inventory_failed = false;
    v.checks.devices = None;
    v.checks.inventory = Some(cx.spawn(async move |this, cx| {
        let result = job.await;
        let _ = this.update(cx, |v, cx| {
            v.checks.inventory = None;
            v.checks.inventory_failed = result.is_err();
            v.checks.devices = result.ok();
            cx.notify();
        });
    }));
    cx.notify();
}

fn headset(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    if v.checks.headset.is_some() {
        v.checks.stop();
        cx.notify();
        return;
    }
    let store = v.store.read(cx);
    if occupied(&store.state) || v.audio.testing() || v.settings.place.section != Section::Diagnostics {
        return;
    }
    let Some(cancel) = store.device_action() else {
        return;
    };
    v.checks.signal = headset::Progress::opening();
    if let Ok(receiver) = headset::launch(store.audio_devices.clone(), cancel.clone()) {
        let task = cx.spawn(async move |this, cx| {
            while let Ok(update) = receiver.recv().await {
                if this
                    .update(cx, |v, cx| {
                        v.checks.signal = update;
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = this.update(cx, |v, cx| {
                v.checks.headset = None;
                cx.notify();
            });
        });
        v.checks.headset = Some(headset::Run { cancel, _task: task });
    } else {
        v.checks.signal.stop();
    }
    cx.notify();
}

pub(super) fn section(v: &WorkspaceView, s: &AppState, cx: &Context<WorkspaceView>) -> Div {
    let p = &v.checks;
    let snap = p.snapshot(s, &v.store.read(cx).audio_devices);
    let running = p.headset.is_some();
    let scanning = p.inventory.is_some();
    let busy = occupied(s) || v.audio.testing();
    let detail = if busy {
        "Finish the active operation first."
    } else if p.inventory_failed {
        "Could not list devices. Check system permissions and retry."
    } else {
        "Uses saved settings. Checks device availability and configuration without recording or contacting a provider."
    };
    let summary = format!(
        "Microphone {:?} · Output {:?}{}",
        snap.microphone,
        snap.output,
        if s.microphone_denied {
            " · Microphone permission denied"
        } else {
            ""
        }
    );
    let services = format!(
        "Transcription {:?} · Assistant {:?}",
        snap.transcription, snap.assistant
    );
    let row = |title, detail| kit::settings_row(title, detail).width(super::CONTROL);
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            super::rows()
                .child(
                    row("Readiness", detail).control(
                        kit::button(
                            "local-scan",
                            if scanning {
                                "Checking…"
                            } else {
                                "Run local check"
                            },
                        )
                        .raised()
                        .probe("runLocalCheck")
                        .disabled(busy || scanning || running || p.mouse.active())
                        .on_click(cx.listener(|v, _, _, cx| scan(v, cx))),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .py(px(10.))
                        .child(kit::help(summary))
                        .child(kit::help(services))
                        .child(kit::help(format!("Meeting detection · {}", s.detection_status())))
                        .child(
                            kit::button("go-to-check", "Open transcription settings")
                                .link()
                                .on_click(
                                    cx.listener(|v, _, _, cx| v.show_section(Section::Transcription, cx)),
                                ),
                        ),
                )
                .child(
                    row("Mouse", p.mouse.prompt()).control(
                        kit::button(
                            "mouse-check",
                            if p.mouse.active() {
                                "Stop check"
                            } else {
                                "Test mouse"
                            },
                        )
                        .probe("mouseCheck")
                        .disabled(busy || running || scanning)
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.checks.mouse = if v.checks.mouse.active() {
                                Mouse::Stopped
                            } else {
                                Mouse::Back
                            };
                            cx.notify();
                        })),
                    ),
                )
                .child(
                    kit::settings_row("Headset recovery", p.signal.text())
                        .control(
                            kit::button(
                                "headset-check",
                                if running { "Stop test" } else { "Test headset" },
                            )
                            .probe("headsetCheck")
                            .disabled(busy || scanning || p.mouse.active())
                            .on_click(cx.listener(|v, _, _, cx| headset(v, cx))),
                        )
                        .width(super::CONTROL)
                        .last(),
                ),
        )
        .child(super::updates::diagnostics(v, s, Some(snap)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn mouse_requires_every_button_in_order_before_dismissal() {
        let mut m = Mouse::Back;
        let forward = MouseButton::Navigate(NavigationDirection::Forward);
        m.press(forward);
        m.press(MouseButton::Right);
        assert_eq!(m, Mouse::Back);
        m.press(MouseButton::Navigate(NavigationDirection::Back));
        m.press(forward);
        assert_eq!(m, Mouse::Right);
        m.press(MouseButton::Right);
        assert_eq!(m, Mouse::Dismiss);
        let mut p = Panel {
            mouse: m,
            ..Default::default()
        };
        p.stop();
        assert_eq!(p.mouse, Mouse::Stopped);
        assert!(!p.mouse.active());
    }
}
