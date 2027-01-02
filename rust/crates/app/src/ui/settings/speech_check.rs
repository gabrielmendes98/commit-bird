//! Test the saved transcription provider without opening an audio device.

use super::Section;
use crate::model::{AppState, Page};
use crate::ui::{kit, workspace::WorkspaceView};
use commit_bird_ai::stt::{CloudTranscriber, SttTarget};
use commit_bird_core::config::{self, SttProvider};
use gpui_kit::*;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub(crate) struct SpeechCheck {
    confirming: bool,
    pending: Option<CancellationToken>,
    result: Option<Result<&'static str, &'static str>>,
}

impl Drop for SpeechCheck {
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

impl SpeechCheck {
    pub(crate) fn successful(&self) -> Option<bool> {
        self.result.map(|result| result.is_ok())
    }
}

pub(in crate::ui) fn follow(v: &mut WorkspaceView, cx: &Context<WorkspaceView>) {
    let state = &v.store.read(cx).state;
    if state.page != Page::Settings
        || v.settings.place.section != Section::Transcription
        || occupied(state)
        || v.onboarding.showing(state)
        || v.speech_check
            .pending
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
        || v.settings_changed(state, cx)
    {
        v.speech_check = SpeechCheck::default();
    }
}

pub(in crate::ui) fn escape(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) -> bool {
    if v.speech_check.pending.is_none() && !v.speech_check.confirming {
        return false;
    }
    v.speech_check = SpeechCheck::default();
    cx.notify();
    true
}

pub(super) fn controls(
    v: &WorkspaceView,
    s: &AppState,
    cloud: bool,
    cx: &Context<WorkspaceView>,
) -> Div {
    let speech = &v.speech_check;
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
                    v.speech_check = SpeechCheck::default();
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
                        if v.speech_check.pending.is_none() {
                            v.speech_check.confirming = true;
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
        || v.speech_check.pending.is_some()
        || sample != v.speech_check.confirming
    {
        return;
    }
    let Some(access) = store.device_action() else {
        return;
    };
    let Some(svc) = &store.services else { return };
    let speech = &mut v.speech_check;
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
    let language = svc
        .env
        .get("MEETING_AUDIO_LANGUAGE")
        .cloned()
        .unwrap_or_default();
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
            let speech = &mut v.speech_check;
            speech.pending = None;
            speech.result = Some(result.map(|_| {
                if sample {
                    "Provider accepted the silent sample. Speech accuracy remains unverified."
                } else {
                    "Model accessible. No audio sent. Quota and transcription access remain unverified."
                }
            }));
            cx.notify();
        });
    })
    .detach();
}
