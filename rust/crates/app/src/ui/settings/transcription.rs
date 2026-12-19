//! "Transcription": what is heard, by which service, and in which language.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::Action;
use crate::model::AppState;
use crate::ui::fields;
use crate::ui::kit;
use crate::ui::workspace::WorkspaceView;

pub(super) fn section(view: &WorkspaceView, state: &AppState, cx: &App) -> Div {
    let f = &view.settings;
    let cloud = fields::select_value(&f.stt_provider, cx) != "macos";
    let permissions = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .when(state.microphone_denied, |d| d.child(kit::button("allow-microphone", "Allow microphone").link().on_click(view.act(Action::OpenMicrophoneSettings))))
        .child(kit::button("check-permissions", "Check").raised().probe("checkPermissions").on_click(view.act(Action::CheckPermissions)));
    let says = state.permission_status.clone().unwrap_or_else(|| "Whether this app may use the microphone, system audio and screen capture.".into());
    div()
        .child(
            super::fields()
                .child(kit::select(&f.stt_provider).label("Speech provider"))
                .when(cloud, |d| {
                    d.child(kit::text_field(&f.stt_key).label("Transcription API key").help(if state.has_stt_key {
                        "A key is configured. Leave blank to keep it, or enter a replacement."
                    } else {
                        "Use a key from your selected transcription provider."
                    }))
                }),
        )
        .child(super::rows().child(kit::settings_row("Audio source", "What the copilot hears.").control(kit::select(&f.audio_source)).width(super::CONTROL))
            .child(
                kit::settings_row("Auto-answer interview prompts", "Answers a question as soon as it is heard. Works with system audio only.")
                    .control(kit::switch("auto-answer", f.auto_answer).probe("autoAnswer").on_change(view.edit(|f, on| f.auto_answer = on))),
            )
            .child(kit::settings_row("Meeting audio language", "The language people speak in the meeting.").control(kit::select(&f.meeting_language)).width(super::CONTROL))
            .child(kit::settings_row("AI output language", "The language of answers and notes.").control(kit::select(&f.output_language)).width(super::CONTROL))
            .child(kit::settings_row("Windows permissions", says).control(permissions).last()))
}
