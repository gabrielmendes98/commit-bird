use super::*;
use core::prelude::v1::test;

fn fresh() -> AppState {
    AppState {
        agent_ready: false,
        has_agent_key: false,
        has_stt_key: false,
        recent_meetings: Vec::new(),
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
fn explicit_progress_overrides_first_run_and_survives_partial_setup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("onboarding.json");
    let audio = Some("microphone".to_owned());
    for (position, expected) in [(Position::Checklist, List), (Position::Deferred, Later), (Position::Finished, Off)] {
        let p = Progress { position, audio: audio.clone() };
        copilot_core::history::write_private_json(&path, &p).unwrap();
        let (next, loaded) = initial(dir.path(), &crate::shots::base_state());
        assert_eq!(next, expected);
        assert_eq!(loaded.audio, audio);
        assert_eq!(initial(dir.path(), &fresh()).0, expected);
    }
}
