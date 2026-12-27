use super::*;
use core::prelude::v1::test;

fn fresh() -> AppState {
    AppState {
        agent_ready: false,
        has_agent_key: false,
        has_stt_key: false,
        ..crate::shots::base_state()
    }
}

#[test]
fn sample_only_appears_for_unconfigured_profiles() {
    let dir = tempfile::tempdir().unwrap();
    let launch = |s| initial(dir.path(), &s).0;
    assert_eq!(launch(fresh()), Sample);
    assert_eq!(launch(AppState { agent_ready: true, ..fresh() }), Off);
    assert_eq!(launch(AppState { has_stt_key: true, ..fresh() }), Off);
    std::fs::write(dir.path().join("settings.json"), "{}").unwrap();
    assert_eq!(launch(fresh()), Off);
    std::fs::write(dir.path().join("onboarding.json"), "{").unwrap();
    assert_eq!(launch(fresh()), Off);
}

#[test]
fn a_profile_with_only_saved_meetings_skips_the_sample() {
    let dir = tempfile::tempdir().unwrap();
    let history = commit_bird_core::history::MeetingHistory::new(dir.path().join("meetings"));
    let recording = history.add_past("Existing notes", 10, 60_010, "Keep this transcript.").unwrap();
    assert_eq!(initial(dir.path(), &fresh()).0, Off);
    assert_eq!(history.get(&recording.id).unwrap(), recording);
}

#[test]
fn explicit_progress_overrides_first_run_and_survives_partial_setup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("onboarding.json");
    let audio = Some("microphone".to_owned());
    for (position, expected) in [(Position::Checklist, List), (Position::Deferred, Later), (Position::Finished, Off)] {
        let p = Progress { position, audio: audio.clone() };
        commit_bird_core::history::write_private_json(&path, &p).unwrap();
        let (next, loaded) = initial(dir.path(), &crate::shots::base_state());
        assert_eq!(next, expected);
        assert_eq!(loaded.audio, audio);
        assert_eq!(initial(dir.path(), &fresh()).0, expected);
    }
}

#[test]
fn local_recognition_and_saved_cloud_keys_are_independent() {
    let mut state = fresh();
    state.settings.insert("STT_PROVIDER".into(), "auto".into());
    // Readiness depends on a completed device probe, independently of the CI host.
    state.speech = crate::readiness::Speech::Checking;
    assert!(!state.transcription_ready());
    state.speech = crate::readiness::Speech::Installed;
    assert_eq!(state.transcription_ready(), cfg!(target_os = "macos"));
    state.has_stt_key = true;
    assert!(state.transcription_ready() && !state.local_transcription());
    state.settings.insert("STT_PROVIDER".into(), "macos".into());
    assert_eq!(state.local_transcription(), cfg!(target_os = "macos"));
    state.speech = crate::readiness::Speech::Unsupported;
    assert!(!state.transcription_ready(), "a saved cloud key must not override an explicit local choice");
    state.speech = crate::readiness::Speech::Download;
    assert_eq!(state.transcription_ready(), cfg!(target_os = "macos"));
    state.has_stt_key = false;
    assert_eq!(state.transcription_ready(), cfg!(target_os = "macos"));
    state.settings.insert("STT_PROVIDER".into(), "groq".into());
    assert!(!state.transcription_ready());
}

#[test]
fn cursor_provider_is_recognized_as_ready_and_labelled_in_onboarding() {
    let mut state = fresh();
    state.settings.insert("AGENT_PROVIDER".into(), "cursor".into());
    assert!(!assistant_ready(&state, None, None));
    assert_eq!(screen::details(&state, Assistant), "Cursor");
    state.agent_ready = true;
    assert!(assistant_ready(&state, None, None));
    state.settings.insert("AGENT_PROVIDER".into(), "openai".into());
    assert!(assistant_ready(&state, None, None));
    assert_eq!(screen::details(&state, Assistant), "OpenAI API");
    state.settings.insert("AGENT_PROVIDER".into(), "codex".into());
    assert!(!assistant_ready(&state, Some(false), None));
    assert!(assistant_ready(&state, Some(true), None));
    assert_eq!(screen::details(&state, Assistant), "Codex CLI");
}

#[test]
fn included_speech_requires_only_its_own_signed_in_allowance() {
    let mut state = fresh();
    state.settings.insert("STT_PROVIDER".into(), "included".into());
    state.has_stt_key = true;
    assert!(!state.transcription_ready());
    state.has_stt_key = false;
    state.account.signed_in = true;
    assert!(!state.transcription_ready());
    state.account.active = true;
    assert!(state.transcription_ready());
    assert!(!state.local_transcription());
    assert_eq!(screen::details(&state, Transcription), "Commit Bird");
}

#[test]
fn included_answers_can_be_chosen_only_with_a_plan_that_has_them() {
    let mut state = fresh();
    state.account.signed_in = true;
    state.settings.insert("AGENT_PROVIDER".into(), "included".into());
    assert_eq!(AssistantChoice::configured(&state), Some(AssistantChoice::Included));
    assert!(!assistant_ready(&state, Some(true), Some(true)), "no other assistant stands in");
    state.agent_ready = true;
    assert!(assistant_ready(&state, None, None));
    assert_eq!(screen::details(&state, Assistant), "Commit Bird");
    let access = |included: Option<u64>, left: u64| serde_json::from_value::<crate::account::client::Access>(serde_json::json!({
        "id": uuid::Uuid::nil(), "email": "a@example.test", "plan": "plus", "state": "active", "remainingSeconds": 0, "includedSeconds": 60,
        "resetsAt": "2027-01-01T00:00:00Z", "speechProvider": "Example", "includedAnswers": included, "remainingAnswers": left
    })).unwrap();
    for (access, text) in [(access(None, 0), "aren't available yet"), (access(Some(0), 0), "no AI answers"), (access(Some(9), 0), "reset on Jan 1 (UTC)")] {
        assert!(access.answers_blocked().unwrap().contains(text), "{text}");
    }
    // Used up transcription is another matter.
    assert_eq!(access(Some(9), 1).answers_blocked(), None);
}

#[test]
fn claude_detection_is_independent_of_codex() {
    use AssistantChoice::*;
    assert_eq!(AssistantChoice::preferred(Some(false), Some(true)), Claude);
    assert_eq!(AssistantChoice::preferred(Some(true), Some(true)), Codex);
    assert_eq!(AssistantChoice::preferred(Some(false), Some(false)), OpenAi);
    let mut state = fresh();
    state.settings.insert("AGENT_PROVIDER".into(), "claude".into());
    assert_eq!(AssistantChoice::configured(&state), Some(Claude));
    assert!(assistant_ready(&state, None, Some(true)));
    assert!(!assistant_ready(&state, Some(true), Some(false)));
    assert_eq!(screen::details(&state, Assistant), "Claude Code");
}
