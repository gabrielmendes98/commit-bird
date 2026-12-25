//! Assemble a saved-meeting question from the exact reviewed source.
//! Search is never repeated between confirming a group and preparing a request.
use commit_bird_ai::request::{self, AgentRequest, AskInput};
use commit_bird_core::{history::MeetingHistory, workbench::Workspace};

/// Frozen at submission, with no implicit "all meetings" variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ArchiveSource {
    One(String),
    Group { owner: Workspace, ids: Vec<String> },
    Unselected,
}

/// The most meetings "Ask AI" reads when none was chosen.
pub const ASK_MEETINGS_MAX: usize = 8;

impl ArchiveSource {
    pub(crate) fn request(
        self,
        history: &MeetingHistory,
        verify: impl FnOnce(&Workspace, &[String]) -> bool,
        question: String,
        language: String,
    ) -> Result<AgentRequest, String> {
        let ids = match self {
            Self::One(id) => vec![id],
            Self::Unselected => return Err("Choose a meeting source before asking AI.".into()),
            Self::Group { owner, ids } => {
                if ids.is_empty() {
                    return Err("No matching meetings.".into());
                }
                if ids.len() > ASK_MEETINGS_MAX || !verify(&owner, &ids) {
                    return Err("Meeting links changed or could not be checked. Reopen the app or ask about one meeting.".into());
                }
                ids
            }
        };
        let selected = ids
            .iter()
            .map(|id| history.get(id).ok().filter(|m| &m.id == id))
            .collect::<Option<Vec<_>>>()
            .ok_or("A selected meeting is unavailable. Check your results and try again.")?;
        let single = selected.len() == 1;
        let archived: Vec<request::ArchivedMeeting> = selected
            .iter()
            .map(|m| request::ArchivedMeeting {
                title: &m.title,
                started_at_ms: m.started_at,
                transcript: utf16_prefix(&m.transcript, if single { 75_000 } else { 7_000 }),
                notes: utf16_prefix(&m.notes, if single { 20_000 } else { 2_000 }),
            })
            .collect();
        let transcript = request::archive_transcript(&archived);
        Ok(request::ask_with_context_request(&AskInput {
            question,
            transcript: Some(transcript),
            history: None,
            mode: None,
            reference: String::new(),
            screenshot: None,
            archive: true,
            smart: false,
            language,
        }))
    }
}

/// `.slice(0, n)` in UTF-16 code units.
fn utf16_prefix(text: &str, units: usize) -> &str {
    let mut count = 0;
    for (i, c) in text.char_indices() {
        count += c.len_utf16();
        if count > units {
            return &text[..i];
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use commit_bird_core::workbench::{MeetingWorkspaces, WorkspaceKind, WorkspaceStore};

    #[test]
    fn only_the_reviewed_records_reach_the_provider_request() {
        let root = tempfile::tempdir().unwrap();
        let history = MeetingHistory::new(root.path().join("meetings"));
        let mut owners = WorkspaceStore::new(root.path());
        owners.load().unwrap();
        let acme = owners
            .add(Workspace::new(
                WorkspaceKind::Organization,
                "Acme",
                "alice",
                "acme",
            ))
            .unwrap();
        let mut links = MeetingWorkspaces::new(root.path());
        links.load().unwrap();
        let team = history
            .add_past("Acme", 11, 12, "team-only-phrase")
            .unwrap();
        let home = history
            .add_past("Personal", 13, 14, "private-only-phrase")
            .unwrap();
        links.set(&team.id, &acme.id, &owners).unwrap();
        let question = |source: ArchiveSource| {
            source.request(
                &history,
                |owner, ids| links.verify_group(&owners, owner, ids),
                "Decisions?".into(),
                "English".into(),
            )
        };
        let group = |owner: &Workspace, ids: &[&str]| ArchiveSource::Group {
            owner: owner.clone(),
            ids: ids.iter().map(|s| s.to_string()).collect(),
        };
        let reviewed = group(&Workspace::personal(), &[&home.id]);
        // A newer matching record must not be added after review.
        history
            .add_past("Arrival", 15, 16, "unreviewed-phrase")
            .unwrap();
        let local = question(reviewed.clone()).unwrap();
        let body = local.text.as_ref().unwrap();
        assert!(body.contains("private-only-phrase"));
        assert!(!body.contains("team-only-phrase") && !body.contains("unreviewed-phrase"));
        let team_body = question(group(&acme, &[&team.id])).unwrap();
        assert_eq!(
            question(ArchiveSource::One(team.id.clone())).unwrap(),
            team_body
        );
        let body = team_body.text.unwrap();
        assert!(body.contains("team-only-phrase") && !body.contains("private-only-phrase"));
        assert!(question(ArchiveSource::Unselected).is_err());
        assert!(question(group(&acme, &[&home.id, &team.id])).is_err());
        assert!(question(group(&acme, &[])).is_err());
        history.delete(&home.id).unwrap();
        assert!(question(reviewed).is_err());
    }

    #[test]
    fn never_truncate_inside_a_character() {
        assert_eq!(utf16_prefix("a\u{1f600}b", 2), "a");
    }
}
