//! Port of `tests/meeting-history.test.cjs` (history and meeting modes).

use std::fs;

use commit_bird_core::history::{Meeting, MeetingHistory};
use commit_bird_core::modes::{BUILT_IN_MODES, MeetingModes, ModeReferences};
use regex::Regex;

fn ids(items: &[commit_bird_core::history::MeetingListItem]) -> Vec<&str> {
    items.iter().map(|item| item.id.as_str()).collect()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

#[test]
fn failed_owner_link_then_retry_and_restart_preserves_both_meeting_scopes() {
    use commit_bird_core::workbench::{MeetingWorkspaces, Workspace, WorkspaceKind, WorkspaceStore, new_id};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut owners = WorkspaceStore::new(root);
    owners.load().unwrap();
    let team = owners.add(Workspace::new(WorkspaceKind::Organization, "Acme", "alice", "acme")).unwrap();
    let mut links = MeetingWorkspaces::new(root);
    links.load().unwrap();
    let history = MeetingHistory::new(root.join("meetings"));
    let first = history.add_past("Personal", 10, 20, "Personal phrase").unwrap();
    let id = new_id();
    fs::create_dir(links.file()).unwrap();
    assert!(history.save_linked(&id, Some("Team"), 30, 40, "Team phrase", |id| links.set(id, &team.id, &owners)).is_err());
    assert!(history.get(&id).is_err());
    assert_eq!(history.list("").unwrap().len(), 1);
    assert_eq!(fs::read_dir(history.dir()).unwrap().count(), 1);
    fs::remove_dir(links.file()).unwrap();
    let second = history.save_linked(&id, Some("Team"), 30, 40, "Team phrase", |id| links.set(id, &team.id, &owners)).unwrap();
    drop(links);
    let mut loaded = MeetingWorkspaces::new(root);
    loaded.load().unwrap();
    let restored = MeetingHistory::new(root.join("meetings"));
    assert_eq!(restored.get(&id).unwrap(), second);
    assert_eq!(restored.get(&first.id).unwrap(), first);
    assert!(loaded.verify_group(&owners, &team, std::slice::from_ref(&id)));
    assert!(loaded.verify_group(&owners, &Workspace::personal(), std::slice::from_ref(&first.id)));
    assert!(!loaded.verify_group(&owners, &Workspace::personal(), &[first.id, id.clone()]));
    assert!(restored.save_linked(&id, None, 10, 30, "duplicate", |_| panic!()).is_err());
    assert_eq!(restored.list("").unwrap().len(), 2);
}

#[test]
fn a_generated_title_is_saved_with_the_recap_and_used_by_search_and_export() {
    let dir = tempfile::tempdir().unwrap();
    let history = MeetingHistory::new(dir.path());
    let pending = history.add(1_000, "Discussed checkout.").unwrap();
    assert!(pending.has_timestamp_title());
    let title = "Revisão da integração dos pagamentos no aplicativo móvel";
    let recap = history.apply_generated_recap(&pending, "## Resumo\nAprovado", Some(title)).unwrap().unwrap();
    assert_eq!(recap.title, title);
    assert!(!recap.has_timestamp_title());
    let reopened = MeetingHistory::new(dir.path());
    assert_eq!(reopened.get(&pending.id).unwrap(), recap);
    assert_eq!(reopened.list("integração").unwrap()[0].title, title);
    assert!(reopened.markdown(&pending.id).unwrap().starts_with(&format!("# {title}\n\n")));
    let rewrite = reopened.apply_generated_recap(&recap, "Updated", Some("Different")).unwrap().unwrap();
    assert_eq!(rewrite.title, title);
}

#[test]
fn invalid_titles_keep_the_timestamp_without_losing_valid_notes() {
    let dir = tempfile::tempdir().unwrap();
    let history = MeetingHistory::new(dir.path());
    let original = history.add(1_000, "We discussed the launch.").unwrap();
    let mut pending = original.clone();
    for title in [
        None, Some(" "), Some("---"), Some("Two\nlines"), Some("Embedded\0null"),
        Some("This generated meeting title has more than eight words"),
        Some("会".repeat(161).as_str()),
    ] {
        pending = history.apply_generated_recap(&pending, "Good summary", title).unwrap().unwrap();
        assert_eq!(pending.title, original.title);
        assert_eq!(pending.notes, "Good summary");
    }
    assert!(history.apply_generated_recap(&pending, "", Some("Title alone")).is_err());
    assert_eq!(history.get(&original.id).unwrap(), pending);
    let retry = history.apply_generated_recap(&pending, "Updated", Some("決済システムの見直し")).unwrap().unwrap();
    assert_eq!(retry.title, "決済システムの見直し");
}

#[test]
fn a_late_recap_respects_manual_renames_imports_edits_and_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let history = MeetingHistory::new(dir.path());
    let pending = history.add(1_000, "Discussed the rollout.").unwrap();
    let generate = |m: &Meeting| history.apply_generated_recap(m, "Summary", Some("Rollout plan"));
    history.edit(&pending.id, "My title", "").unwrap();
    let saved = generate(&pending).unwrap().unwrap();
    assert_eq!(saved.title, "My title");
    assert_eq!(saved.notes, "Summary");
    let imported = history.add_past("Planning transcript", 1, 2, "Hello").unwrap();
    assert_eq!(generate(&imported).unwrap().unwrap().title, imported.title);
    let other = history.add(2_000, "Discussed the launch.").unwrap();
    let edited = history.edit(&other.id, &other.title, "My notes").unwrap();
    assert_eq!(generate(&other).unwrap(), None);
    assert_eq!(history.get(&other.id).unwrap(), edited);
    history.delete(&other.id).unwrap();
    assert!(generate(&other).is_err());
    assert!(history.get(&other.id).is_err());
}

#[test]
fn automatic_notes_preserve_a_rename_and_never_replace_edited_notes() {
    let dir = tempfile::tempdir().unwrap();
    let history = MeetingHistory::new(dir.path());
    let pending = history.add(1_000, "Discussed rollout timing.").unwrap();
    let renamed = history.edit(&pending.id, "Shipping review", "").unwrap();
    let saved = history.apply_generated_notes(&pending, "  Summary  ").unwrap().unwrap();
    assert_eq!(saved, Meeting { notes: "Summary".into(), ..renamed });

    let mine = history.edit(&pending.id, "My review", "Ask Alex first.").unwrap();
    assert_eq!(history.apply_generated_notes(&pending, "Late summary").unwrap(), None);
    assert_eq!(history.apply_generated_notes(&saved, "Late rewrite").unwrap(), None);
    assert_eq!(MeetingHistory::new(dir.path()).get(&pending.id).unwrap(), mine);

    let rewritten = history.apply_generated_notes(&mine, "Requested rewrite").unwrap().unwrap();
    assert_eq!(rewritten, Meeting { notes: "Requested rewrite".into(), ..mine });
}

#[test]
fn invalid_stale_or_deleted_meetings_are_never_written_by_generation() {
    let dir = tempfile::tempdir().unwrap();
    let history = MeetingHistory::new(dir.path());
    let pending = history.add_past("Project sync", 100, 200, "Initial transcript").unwrap();
    assert!(history.apply_generated_notes(&pending, "  ").is_err());
    assert!(history.apply_generated_notes(&pending, &"x".repeat(120_001)).is_err());
    let stale = Meeting { transcript: "Earlier transcript".into(), ..pending.clone() };
    assert_eq!(history.apply_generated_notes(&stale, "Wrong notes").unwrap(), None);
    assert_eq!(history.get(&pending.id).unwrap(), pending);

    history.delete(&pending.id).unwrap();
    assert!(history.apply_generated_notes(&pending, "Too late").is_err());
    assert!(history.list("").unwrap().is_empty());
}

#[test]
fn history_survives_restart_searches_across_editable_notes_and_the_original_transcript_and_exports_markdown()
 {
    let dir = tempfile::tempdir().unwrap();
    let initial = MeetingHistory::new(dir.path());
    let older = initial
        .add(10_000, "Discussed the deployment delay.")
        .unwrap();
    let newest = initial.add(20_000, "Discussed pricing.").unwrap();
    initial
        .edit(&older.id, "System review", "Ana owns the rollback plan.")
        .unwrap();

    let reopened = MeetingHistory::new(dir.path());
    assert_eq!(
        ids(&reopened.list("").unwrap()),
        [newest.id.as_str(), older.id.as_str()]
    );
    assert_eq!(
        ids(&reopened.list("ROLLBACK deployment").unwrap()),
        [older.id.as_str()]
    );
    assert_eq!(
        reopened.get(&older.id).unwrap().transcript,
        older.transcript
    );
    let markdown = reopened.markdown(&older.id).unwrap();
    assert!(
        Regex::new(r"(?s)# System review.*Ana owns.*deployment delay")
            .unwrap()
            .is_match(&markdown),
        "{markdown}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(dir.path().join(format!("{}.json", older.id)))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    fs::write(dir.path().join(format!("{}.json", newest.id)), "malformed").unwrap();
    assert_eq!(ids(&reopened.list("").unwrap()), [older.id.as_str()]);
    assert!(
        reopened
            .edit(&older.id, " ", "")
            .unwrap_err()
            .contains("Title")
    );
    assert!(
        reopened
            .get("../settings")
            .unwrap_err()
            .contains("identifier")
    );
    reopened.delete(&older.id).unwrap();
    assert!(
        reopened
            .get(&older.id)
            .unwrap_err()
            .contains("no longer in history")
    );
}

#[test]
fn history_files_messages_and_markdown_match_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let history = MeetingHistory::new(dir.path().join("history"));
    assert!(history.list("").unwrap().is_empty());
    let meeting = history.add(1_764_331_680_000, "  Hello there.  ").unwrap();
    assert_eq!(meeting.transcript, "Hello there.");
    assert_eq!(meeting.notes, "");
    assert!(
        Regex::new(r"^Meeting · [A-Z][a-z]{2} \d{1,2}, \d{4}, \d{1,2}:\d{2} [AP]M$")
            .unwrap()
            .is_match(&meeting.title),
        "{}",
        meeting.title
    );
    assert!(
        Regex::new(r"^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[0-9a-f]{4}-[0-9a-f]{12}$")
            .unwrap()
            .is_match(&meeting.id)
    );

    let file = history.dir().join(format!("{}.json", meeting.id));
    let raw = fs::read_to_string(&file).unwrap();
    let expected = format!(
        r#"{{"id":"{}","title":{},"startedAt":1764331680000,"endedAt":{},"transcript":"Hello there.","notes":""}}"#,
        meeting.id,
        serde_json::to_string(&meeting.title).unwrap(),
        meeting.ended_at
    );
    assert_eq!(raw, expected);
    let names: Vec<_> = fs::read_dir(history.dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 1, "no temporary files are left behind");

    assert_eq!(
        history.edit(&meeting.id, "", "").unwrap_err(),
        "Title must contain between 1 and 160 characters."
    );
    assert_eq!(
        history.edit(&meeting.id, &"t".repeat(161), "").unwrap_err(),
        "Title must contain between 1 and 160 characters."
    );
    assert_eq!(
        history
            .edit(&meeting.id, "Title", &"n".repeat(120_001))
            .unwrap_err(),
        "Notes must contain at most 120000 characters."
    );
    let edited = history
        .edit(&meeting.id, " Kickoff ", " Decisions ")
        .unwrap();
    assert_eq!(
        (edited.title.as_str(), edited.notes.as_str()),
        ("Kickoff", "Decisions")
    );
    assert!(history.list("").unwrap()[0].has_notes);
    assert_eq!(
        history.markdown(&meeting.id).unwrap(),
        "# Kickoff\n\n2025-11-28T12:08:00.000Z\n\n## Notes\n\nDecisions\n\n## Transcript\n\nHello there.\n\n"
    );
    assert_eq!(
        history.get("not-an-id").unwrap_err(),
        "Invalid meeting identifier."
    );
    assert_eq!(
        history.delete("../settings").unwrap_err(),
        "Invalid meeting identifier."
    );
    history.delete(&meeting.id).unwrap();
    history.delete(&meeting.id).unwrap();
    assert_eq!(
        history.get(&meeting.id).unwrap_err(),
        "Meeting is no longer in history."
    );

    // Files written by the Electron app read back unchanged.
    let id = "123e4567-e89b-42d3-a456-426614174000";
    fs::write(
        history.dir().join(format!("{id}.json")),
        r#"{"id":"123e4567-e89b-42d3-a456-426614174000","title":"Old","startedAt":5,"endedAt":6,"transcript":"t","notes":""}"#,
    )
    .unwrap();
    fs::write(history.dir().join("modes.json"), "{}").unwrap();
    assert_eq!(
        history.get(id).unwrap(),
        Meeting {
            id: id.into(),
            title: "Old".into(),
            started_at: 5,
            ended_at: 6,
            transcript: "t".into(),
            notes: String::new()
        }
    );
    assert_eq!(ids(&history.list("").unwrap()), [id]);
    assert!(!history.list("").unwrap()[0].has_notes);
}

#[test]
fn custom_modes_persist_selection_and_editing_with_a_built_in_fallback_on_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("modes.json");
    let mut modes = MeetingModes::new(&file);
    assert_eq!(modes.active().id, "general");
    assert!(
        modes
            .list()
            .modes
            .iter()
            .find(|mode| mode.mode.id == "general")
            .unwrap()
            .built_in
    );
    modes
        .save(
            None,
            "Project review",
            "Focus on risks.",
            ModeReferences::Set(strings(&["doc1", "doc1", "doc2"])),
        )
        .unwrap();
    let saved = modes.active();
    assert!(
        !modes
            .list()
            .modes
            .iter()
            .find(|mode| mode.mode.id == saved.id)
            .unwrap()
            .built_in
    );
    assert!(
        modes
            .save(Some("general"), "Changed", "Changed", ModeReferences::Keep)
            .unwrap_err()
            .contains("Only custom")
    );
    modes.choose("technical").unwrap();
    assert_eq!(modes.active().id, "technical");

    let mut reopened = MeetingModes::new(&file);
    reopened.load().unwrap();
    assert_eq!(reopened.active().id, "technical");
    reopened
        .save(
            Some(&saved.id),
            "Project review",
            "Focus on risks and decisions.",
            ModeReferences::Keep,
        )
        .unwrap();
    assert_eq!(
        reopened.active().instructions,
        "Focus on risks and decisions."
    );
    assert_eq!(
        reopened.active().reference_ids,
        Some(strings(&["doc1", "doc2"]))
    );
    reopened
        .save(
            Some(&saved.id),
            "Project review",
            "Focus on risk.",
            ModeReferences::Clear,
        )
        .unwrap();
    assert_eq!(reopened.active().reference_ids, None);
    reopened
        .save(
            Some(&saved.id),
            "Project review",
            "Focus on risk.",
            ModeReferences::Set(Vec::new()),
        )
        .unwrap();
    assert_eq!(reopened.active().reference_ids, Some(Vec::new()));
    // `[null]` cannot be expressed with typed references; these are the other invalid lists.
    for invalid in [
        strings(&[""]),
        vec!["r".repeat(101)],
        vec!["id".to_string(); 1_001],
    ] {
        let error = reopened
            .save(
                Some(&saved.id),
                "Project review",
                "Focus on risk.",
                ModeReferences::Set(invalid),
            )
            .unwrap_err();
        assert!(error.contains("Invalid mode reference"), "{error}");
    }
    assert!(reopened.remove("general").unwrap_err().contains("custom"));
    reopened.remove(&saved.id).unwrap();
    assert_eq!(reopened.active().id, "general");
    assert!(reopened.choose(&saved.id).unwrap_err().contains("Unknown"));
}

#[test]
fn the_default_mode_catalogue_matches_all_eleven_cluely_templates_and_each_selection_persists() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("modes.json");
    let mut modes = MeetingModes::new(&file);
    let catalogue = modes.list().modes;
    let titles: Vec<&str> = catalogue
        .iter()
        .map(|mode| mode.mode.title.as_str())
        .collect();
    assert_eq!(
        titles,
        [
            "General",
            "Interview",
            "Behavioral Interview",
            "Coding Interview",
            "System Design",
            "Case Interview",
            "Recruiter Screen",
            "Sales",
            "Recruiting",
            "Team Meet",
            "Lecture"
        ]
    );
    let looking: Vec<&str> = catalogue
        .iter()
        .filter(|mode| mode.mode.group.as_deref() == Some("Looking for work"))
        .map(|mode| mode.mode.id.as_str())
        .collect();
    assert_eq!(
        looking,
        [
            "interview",
            "behavioral-interview",
            "coding-interview",
            "system-design",
            "case-interview",
            "recruiter-screen"
        ]
    );
    let expectations = [
        ("interview", r"resume[\s\S]*personal actions"),
        ("behavioral-interview", r"STAR[\s\S]*Never invent"),
        (
            "coding-interview",
            r"time and space complexity[\s\S]*dry run",
        ),
        (
            "system-design",
            r"latency[\s\S]*backpressure[\s\S]*observability",
        ),
        (
            "case-interview",
            r"MECE[\s\S]*formulas[\s\S]*recommendation",
        ),
        ("recruiter-screen", r"compensation[\s\S]*hiring stages"),
        (
            "sales",
            r"budget[\s\S]*objection[\s\S]*unverified functionality",
        ),
        ("recruiting", r"scorecard[\s\S]*supporting examples"),
        ("team-meet", r"dependencies[\s\S]*owner and deadline"),
        ("lecture", r"formulas[\s\S]*practice questions"),
    ];
    for listed in &catalogue {
        let mode = &listed.mode;
        assert!(
            mode.description
                .as_deref()
                .is_some_and(|text| !text.is_empty())
        );
        assert_eq!(
            mode.reference_ids,
            Some(Vec::new()),
            "templates do not inherit unrelated library files"
        );
        if mode.group.as_deref() == Some("Looking for work") {
            assert!(
                mode.instructions.contains("plausible, coherent example"),
                "{}",
                mode.id
            );
            assert!(
                !mode.instructions.contains("provide explicit placeholders")
                    && !mode.instructions.contains("clearly marked details"),
                "{}",
                mode.id
            );
        }
        if let Some((_, pattern)) = expectations.iter().find(|(id, _)| *id == mode.id) {
            assert!(
                Regex::new(pattern).unwrap().is_match(&mode.instructions),
                "{}",
                mode.id
            );
        }
        modes.choose(&mode.id).unwrap();
        let mut reopened = MeetingModes::new(&file);
        reopened.load().unwrap();
        assert_eq!(reopened.active().id, mode.id);
        assert_eq!(reopened.active().instructions, mode.instructions);
    }
    assert_eq!(BUILT_IN_MODES.len(), 11);
}

#[test]
fn existing_meeting_and_technical_selections_survive_the_mode_catalogue_update() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("modes.json");
    fs::write(&file, r#"{"selected":"meeting","custom":[]}"#).unwrap();
    let mut modes = MeetingModes::new(&file);
    modes.load().unwrap();
    assert_eq!(modes.active().id, "team-meet");
    assert_eq!(modes.active().title, "Team Meet");
    modes.choose("meeting").unwrap();
    assert_eq!(modes.list().selected, "team-meet");
    modes.choose("technical").unwrap();
    let mut reopened = MeetingModes::new(&file);
    reopened.load().unwrap();
    assert_eq!(reopened.active().id, "technical");
    assert!(
        reopened
            .list()
            .modes
            .iter()
            .any(|mode| mode.mode.id == "technical")
    );
    reopened.choose("general").unwrap();
    assert!(
        !reopened
            .list()
            .modes
            .iter()
            .any(|mode| mode.mode.id == "technical")
    );
    reopened
        .save(
            None,
            "Default behavior",
            "",
            ModeReferences::Set(Vec::new()),
        )
        .unwrap();
    assert_eq!(
        reopened.active().instructions,
        "",
        "custom modes may use the default assistant prompt"
    );
}

#[test]
fn modes_file_format_and_messages_match_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("modes.json");
    let mut modes = MeetingModes::new(&file);
    modes.load().unwrap();
    modes
        .save(
            None,
            " Review ",
            " Be brief. ",
            ModeReferences::Set(strings(&["b", "a", "b"])),
        )
        .unwrap();
    let id = modes.active().id;
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        format!(
            r#"{{"selected":"{id}","custom":[{{"id":"{id}","title":"Review","instructions":"Be brief.","referenceIds":["b","a"]}}]}}"#
        )
    );
    modes
        .save(Some(&id), "Review", "", ModeReferences::Clear)
        .unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        format!(
            r#"{{"selected":"{id}","custom":[{{"id":"{id}","title":"Review","instructions":""}}]}}"#
        )
    );
    assert_eq!(
        modes.save(None, " ", "", ModeReferences::Keep).unwrap_err(),
        "Mode name must contain between 1 and 60 characters."
    );
    assert_eq!(
        modes
            .save(None, "Name", &"i".repeat(8_001), ModeReferences::Keep)
            .unwrap_err(),
        "Mode instructions must contain at most 8000 characters."
    );
    assert_eq!(
        modes
            .save(Some("missing"), "Name", "", ModeReferences::Keep)
            .unwrap_err(),
        "Only custom modes can be edited."
    );
    assert_eq!(
        modes.remove("missing").unwrap_err(),
        "Only custom modes can be deleted."
    );
    assert_eq!(
        modes.choose("missing").unwrap_err(),
        "Unknown meeting mode."
    );
    let json = serde_json::to_value(modes.list()).unwrap();
    assert_eq!(json["selected"], id.as_str());
    assert_eq!(json["modes"][0]["builtIn"], true);
    assert_eq!(json["modes"][0]["referenceIds"], serde_json::json!([]));
    assert_eq!(json["modes"][11]["builtIn"], false);

    // Unknown keys survive a selection change; a broken file is reported.
    fs::write(&file, r#"{"selected":"sales","custom":[],"future":1}"#).unwrap();
    let mut extended = MeetingModes::new(&file);
    extended.load().unwrap();
    extended.choose("lecture").unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        r#"{"selected":"lecture","custom":[],"future":1}"#
    );
    fs::write(&file, r#"{"selected":"sales"}"#).unwrap();
    assert_eq!(
        MeetingModes::new(&file).load().unwrap_err(),
        "Cannot read saved meeting modes."
    );
    fs::write(&file, "not json").unwrap();
    assert!(MeetingModes::new(&file).load().is_err());
    let mut missing = MeetingModes::new(dir.path().join("none.json"));
    missing.load().unwrap();
    assert_eq!(missing.active().id, "general");
}
