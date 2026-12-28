use commit_bird_core::{history::MeetingHistory, review::*, workbench::new_id};
use std::fs;

fn spoken(at: u64, who: Source) -> Turn {
    Turn::new(new_id(), "Same sentence.".into(), Some((at, at + 1300)), who)
}
#[test]
fn out_of_order_retries_and_overlapping_sources_keep_capture_identity() {
    let mut r = Review::empty(&new_id());
    let second = spoken(1000, Source::Microphone);
    let third = spoken(12000, Source::Mixed);
    let first = spoken(0, Source::System);
    for t in [third.clone(), second.clone(), first.clone()] {
        assert!(r.confirm(t, false).unwrap());
    }
    assert!(!r.confirm(second.clone(), false).unwrap());
    assert_eq!(
        r.turns.iter().map(|t| &t.id).collect::<Vec<_>>(),
        [&first.id, &second.id, &third.id]
    );
    assert!(r.turns.iter().all(|t| r.speaker(t) == "Unknown speaker"));
    assert_eq!(r.plain(), "Same sentence. Same sentence. Same sentence.");
    let mut bad = spoken(2, Source::Mixed);
    bad.time = Some((90, 10));
    assert!(r.confirm(bad, false).is_err());
    let a = spoken(1000, Source::Microphone);
    let mut s = r.clone();
    r.confirm(a.clone(), false).unwrap();
    s.turns.retain(|t| t.id != second.id);
    s.confirm(a, false).unwrap();
    s.confirm(second, false).unwrap();
    assert!(s == r);
}
#[test]
fn local_roster_preserves_overrides_and_group_undo() {
    let mut r = Review::legacy(&new_id(), "One.\n\nTwo.\n\nThree.\n\nFour.");
    let a = r.person(None, "Robin", Attendance::Confirmed, false).unwrap();
    let b = r.person(None, "Robin", Attendance::Unknown, false).unwrap();
    r.person(None, "Secret listener", Attendance::Confirmed, true).unwrap();
    r.person(None, "Guest", Attendance::Invited, false).unwrap();
    assert_ne!(r.person_label(&a), r.person_label(&b));
    assert_eq!(r.turns.len(), 4);
    for t in &mut r.turns {
        t.voice = Some(1);
    }
    let one = r.turns[0].id.clone();
    let two = r.turns[1].id.clone();
    r.assign(&one, 1, Some(&a), false).unwrap();
    assert_eq!(r.affected(&r.turns[1]), 3);
    assert_eq!(r.assign(&two, 1, Some(&b), true).unwrap(), 3);
    assert!(r.turns[0].person.as_ref() == Some(&a));
    assert!(r.turns[1..].iter().all(|t| t.person.as_ref() == Some(&b)));
    r.undo().unwrap();
    assert!(r.turns[1..].iter().all(|t| t.person.is_none() && t.revision == 3));
    assert!(r.remove(&a, 0).is_err());
    r.remove(&a, 1).unwrap();
    assert_eq!(r.speaker(&r.turns[0]), "Speaker 1");
    assert_eq!(r.plain(), "One.\n\nTwo.\n\nThree.\n\nFour.");
}
#[test]
fn history_saves_one_local_revision_and_rejects_late_writes() {
    let root = tempfile::tempdir().unwrap();
    let h = MeetingHistory::new(root.path());
    let id = new_id();
    let mut r = Review::empty(&id);
    r.confirm(spoken(10, Source::Microphone), false).unwrap();
    r.events.push(Interruption {
        start: 4,
        end: Some(12),
        label: "Mic lost".into(),
        outcome: "Recovered".into(),
    });
    assert!(
        h.save_reviewed(&id, None, 0, 1, &r.plain(), Some(&r), |_| Err("interrupted".into()))
            .is_err()
    );
    assert!(!h.contains_file(&id));
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    h.save_reviewed(&id, None, 0, 1, &r.plain(), Some(&r), |_| Ok(())).unwrap();
    let mut next = r.clone();
    next.person(None, "NeverExport", Attendance::Confirmed, true).unwrap();
    next.generation += 1;
    h.commit_review(&r, &next).unwrap();
    assert!(h.commit_review(&r, &next).is_err());
    let m = h.edit(&id, "Title", "Public").unwrap();
    h.apply_generated_notes(&m, "Recap").unwrap();
    assert!(!h.markdown(&id).unwrap().contains("NeverExport"));
    assert!(!serde_json::to_string(&h.get(&id).unwrap()).unwrap().contains("NeverExport"));
    assert!(MeetingHistory::new(root.path()).review(&id).unwrap() == next);
    h.delete(&id).unwrap();
    assert!(h.commit_review(&r, &next).is_err());
    assert!(!h.contains_file(&id));
}
#[test]
fn optional_record_failures_leave_plain_text_and_unknown_data_untouched() {
    let root = tempfile::tempdir().unwrap();
    let h = MeetingHistory::new(root.path());
    let m = h.add(1, "Hello.\r\n\nLater.").unwrap();
    let file = root.path().join(format!("{}.json", m.id));
    let before = fs::read(&file).unwrap();
    let r = h.review(&m.id).unwrap();
    assert_eq!(r.plain(), m.transcript);
    assert!(r.turns.iter().all(|t| t.time.is_none() && t.source == Source::Unknown));
    assert_eq!(before, fs::read(&file).unwrap());
    for bad in [
        serde_json::json!({"version":73,"unknown":"restore"}),
        serde_json::json!("damaged"),
        serde_json::to_value(Review::legacy(&m.id, "stale")).unwrap(),
    ] {
        let mut v = serde_json::to_value(&m).unwrap();
        v["review"] = bad.clone();
        fs::write(&file, serde_json::to_vec(&v).unwrap()).unwrap();
        assert!(h.review(&m.id).is_err());
        assert_eq!(h.get(&m.id).unwrap().transcript, m.transcript);
        h.edit(&m.id, "Changed", "").unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(&file).unwrap()).unwrap()["review"],
            bad
        );
    }
}
