use commit_bird_core::{history::MeetingHistory, review::*, workbench::new_id};
use std::fs;

fn spoken(at: u64, who: Source) -> Turn {
    Turn::new(
        new_id(),
        "Same sentence.".into(),
        Some((at, at + 1300)),
        who,
    )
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
    assert_eq!(r.marks(10), vec![(0, 10), (14, 1010), (29, 12010)]);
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
    let a = r
        .person(None, "Robin", Attendance::Confirmed, false)
        .unwrap();
    let b = r.person(None, "Robin", Attendance::Unknown, false).unwrap();
    r.person(None, "Secret listener", Attendance::Confirmed, true)
        .unwrap();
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
    assert!(
        r.turns[1..]
            .iter()
            .all(|t| t.person.is_none() && t.revision == 3)
    );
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
        h.save_reviewed(&id, None, 0, 1, &r.plain(), Some(&r), |_| Err(
            "interrupted".into()
        ))
        .is_err()
    );
    assert!(!h.contains_file(&id));
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    h.save_reviewed(&id, None, 0, 1, &r.plain(), Some(&r), |_| Ok(()))
        .unwrap();
    let mut next = r.clone();
    next.person(None, "NeverExport", Attendance::Confirmed, true)
        .unwrap();
    next.generation += 1;
    h.commit_review(&r, &next).unwrap();
    assert!(h.commit_review(&r, &next).is_err());
    let m = h.edit(&id, "Title", "Public").unwrap();
    h.apply_generated_notes(&m, "Recap").unwrap();
    assert!(!h.markdown(&id).unwrap().contains("NeverExport"));
    assert!(
        !serde_json::to_string(&h.get(&id).unwrap())
            .unwrap()
            .contains("NeverExport")
    );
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
    assert!(
        r.turns
            .iter()
            .all(|t| t.time.is_none() && t.source == Source::Unknown)
    );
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

#[test]
fn correction_survives_a_retry_old_recap_and_new_speech() {
    let dir = tempfile::tempdir().unwrap();
    let h = MeetingHistory::new(dir.path());
    let id = new_id();
    let mut r = Review::empty(&id);
    let t = spoken(1700, Source::Mixed);
    r.confirm(t.clone(), false).unwrap();
    let m = h
        .save_reviewed(&id, None, 0, 10000, &r.plain(), Some(&r), |_| Ok(()))
        .unwrap();
    let mut after = r.clone();
    after.correct(&t.id, 1, "Staging approved.").unwrap();
    assert!(after.correct(&t.id, 1, "stale").is_err());
    assert!(!after.confirm(t.clone(), false).unwrap());
    assert_eq!(after.original(&after.turns[0]), "Same sentence.");
    after.private("never-export share-this-once").unwrap();
    after.generation = 1;
    h.commit_review(&r, &after).unwrap();
    assert!(h.apply_generated_notes(&m, "Race").unwrap().is_none());
    assert_eq!(h.list("Staging approved").unwrap().len(), 1);
    assert!(h.list("Same sentence").unwrap().is_empty());
    assert!(h.list("never-export").unwrap().is_empty());
    let stored = h.review(&id).unwrap();
    let md = h.markdown(&id).unwrap();
    let copy = stored.copy_with_selection(&md, "share-this-once").unwrap();
    assert!(!copy.contains("never-export") && copy.contains("share-this-once"));
    assert!(stored.copy_with_selection(&md, "not in the note").is_err());
    assert!(!h.markdown(&id).unwrap().contains("share-this-once"));
    assert!(
        !serde_json::to_string(&h.get(&id).unwrap())
            .unwrap()
            .contains("never-export")
    );
    after.confirm(spoken(6100, Source::System), false).unwrap();
    after.undo().unwrap();
    assert_eq!(after.turns[0].revision, 3);
    assert_eq!(after.turns[0].time, t.time);
    assert_eq!(after.turns[1].revision, 1);
    assert_eq!(after.plain(), "Same sentence. Same sentence.");
}

#[test]
fn reviewed_actions_pin_revisions_and_destination_across_partial_retry() {
    use commit_bird_core::workbench::{DraftTicket, MeetingRef, TicketStore, Workspace};
    use evidence::{Destination, Kind, Reference};
    let dir = tempfile::tempdir().unwrap();
    let h = MeetingHistory::new(dir.path());
    let m = MeetingRef {
        id: new_id(),
        title: "Release".into(),
    };
    let mut before = Review::empty(&m.id);
    for at in [1000, 4300, 7600] {
        before.confirm(spoken(at, Source::Mixed), false).unwrap();
    }
    before.private("private canary").unwrap();
    h.save_reviewed(
        &m.id,
        None,
        0,
        10000,
        &before.plain(),
        Some(&before),
        |_| Ok(()),
    )
    .unwrap();
    let mut r = before.clone();
    let refs = r.turns[1..]
        .iter()
        .map(|t| Reference {
            turn: t.id.clone(),
            revision: t.revision,
        })
        .collect::<Vec<_>>();
    let label = "Run checks if Legal approves";
    let destination = Destination::new(&Workspace::personal(), None);
    r.link(Kind::Decision, "Conditional", None, &refs, None)
        .unwrap();
    r.link(Kind::Action, label, None, &refs, None).unwrap();
    let a = r
        .person(None, "Someone", Attendance::Confirmed, false)
        .unwrap();
    r.assign(&refs[1].turn, 1, Some(&a), false).unwrap();
    assert!(r.accept(label, &destination).is_err());
    r.undo().unwrap();
    assert!(r.accept(label, &destination).is_err());
    assert!(r.link(Kind::Action, label, None, &refs, None).is_err());
    let mut latest = refs.clone();
    latest[1].revision = 3;
    r.link(Kind::Action, label, None, &latest, None).unwrap();
    let first = r.accept(label, &destination).unwrap();
    let second = r.accept("Another", &destination).unwrap();
    let ids = [first.clone(), second.clone()];
    r.generation += 1;
    h.commit_review(&before, &r).unwrap();
    let mut retry = h.review(&m.id).unwrap();
    assert_eq!(retry.accept(label, &destination).unwrap(), first);
    let mut other = destination.clone();
    other.account = Some("unrelated".into());
    assert!(retry.accept(label, &other).is_err());
    assert!(
        !retry
            .proposal(Kind::Decision, "Conditional", None)
            .unwrap()
            .current(&retry)
    );
    let drafts = [label, "Another"].map(|name| DraftTicket {
        title: name.into(),
        description: name.into(),
        ..Default::default()
    });
    let mut store = TicketStore::new(dir.path());
    store
        .add_proposals(&m, None, &destination.owner, &drafts[..1], &ids[..1])
        .unwrap();
    let mut store = TicketStore::new(dir.path());
    store.load().unwrap();
    for _ in 0..2 {
        let tickets = store
            .add_proposals(&m, None, &destination.owner, &drafts, &ids)
            .unwrap();
        assert_eq!(tickets.len(), 2);
        assert_eq!(store.list().len(), 2);
        let text = serde_json::to_string(&tickets).unwrap();
        for secret in ["private canary", "Someone", &refs[0].turn] {
            assert!(!text.contains(secret))
        }
    }
    assert!(
        store
            .add_proposals(&m, None, &new_id(), &drafts, &ids)
            .is_err()
    );
    retry.correct(&refs[0].turn, 1, "Different.").unwrap();
    assert!(
        !retry
            .proposal(Kind::Draft, "Renamed", Some(&first))
            .unwrap()
            .current(&retry)
    );
    assert_eq!(
        retry
            .proposal(Kind::Action, label, None)
            .unwrap()
            .ticket
            .as_ref(),
        Some(&first)
    );
    assert_eq!(store.list().len(), 2);
}
