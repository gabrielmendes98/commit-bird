//! "Transcription": what is heard, by which service, and in which language.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::Action;
use commit_bird_platform::permissions::PermissionKind;
use crate::model::AppState;
use crate::ui::fields;
use crate::ui::kit;
use crate::ui::workspace::WorkspaceView;

pub(super) fn section(view: &WorkspaceView, state: &AppState, cx: &App) -> Div {
    let f = &view.settings;
    let selected = fields::select_value(&f.stt_provider, cx);
    let cloud = matches!(selected.as_str(), "openai" | "groq") || (selected == "auto" && state.has_stt_key);
    let permissions = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .when(state.microphone_denied, |d| d.child(kit::button("allow-microphone", "Allow microphone").link().on_click(view.act(Action::OpenPrivacy(PermissionKind::Microphone)))))
        .when(cfg!(target_os = "macos"), |d| d.child(kit::button("screen-settings", "Screen access").link().on_click(view.act(Action::OpenPrivacy(PermissionKind::Screen)))))
        .child(kit::button("check-permissions", "Check").raised().probe("checkPermissions").on_click(view.act(Action::CheckPermissions)));
    let says = state.permission_status.clone().unwrap_or_else(|| "Whether this app may use the microphone, system audio and screen capture.".into());
    div()
        .child(crate::ui::account::panel(&state.account, |cmd| {
            let store = view.store.clone();
            let dirty = view.settings_changed(state, cx);
            Box::new(move |_, _, cx| {
                use crate::account::Command;
                if dirty && matches!(cmd, Command::Open(_) | Command::SignOut | Command::Delete) {
                    store.update(cx, |s, cx| s.notify_user("Save or reset your settings before changing profiles.", true, cx));
                } else {
                    crate::controller::Store::dispatch(&store, Action::Account(cmd), cx);
                }
            })
        }))
        .child(
            super::fields()
                .child(kit::select(&f.stt_provider).label("Speech provider").probe("speechProvider"))
                .when(cloud, |d| {
                    d.child(super::field(super::key::key_field(&f.stt_key, "Transcription API key", state.has_stt_key, "transcriptionKey"), super::key_help(state.has_stt_key)))
                }),
        )
        .when(!cloud && selected!="included", |d| d.child(kit::help(state.speech.hint()).mb(px(10.))))
        .when(cloud, |d| d.child(kit::help("When listening, the selected cloud provider receives meeting audio. Device checks stay local.").mb(px(10.))))
        .when(!crate::readiness::mic_supported(), |d| d.child(kit::help(crate::readiness::MIC_LIMIT).mb(px(10.))))
        .child(super::rows().child(kit::settings_row("Audio source", "What Commit Bird hears.").control(kit::select(&f.audio_source)).width(super::CONTROL))
            .child(
                kit::settings_row("Auto-answer interview prompts", "Answers a question as soon as it is heard. Works with system audio only.")
                    .control(kit::switch("auto-answer", f.auto_answer).probe("autoAnswer").on_change(view.edit(|f, on| f.auto_answer = on))),
            )
            .child(kit::settings_row("Meeting audio language", "The language people speak in the meeting.").control(kit::select(&f.meeting_language)).width(super::CONTROL))
            .child(kit::settings_row("AI output language", "The language of answers and notes.").control(kit::select(&f.output_language)).width(super::CONTROL))
            .when(cfg!(target_os = "macos"), |d| d.child(
                kit::settings_row("Speech Recognition", "Allow Commit Bird Speech for on-device transcription. First use may download language assets.")
                    .control(kit::button("speech-settings", "Speech access").link().on_click(view.act(Action::OpenPrivacy(PermissionKind::Speech)))),
            ))
            .child(kit::settings_row(if cfg!(target_os = "macos") { "macOS permissions" } else { "Windows permissions" }, says).control(permissions).last()))
}
