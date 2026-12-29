//! `generateMeetingNotes`: bounded sections, then a combining request.

use std::sync::Mutex;

use futures_util::future::BoxFuture;
use tokio_util::sync::CancellationToken;

use commit_bird_core::history::{Meeting, meeting_title};
use crate::notes::{meeting_notes, meeting_recap, sections, NOTES_SECTION_UNITS, OVERLAP_UNITS};
use crate::prompts::{COMBINE_NOTES_PROMPT, NOTES_PROMPT, OVERLAP_PROMPT, SECTION_PROMPT, response_language};
use crate::request::AgentRequest;
use crate::service::{AgentProvider, CUT_NOTE};

#[derive(Default)]
struct Recorder {
    requests: Mutex<Vec<AgentRequest>>,
    fail: bool,
    final_reply: Option<String>,
    cancel_on: Option<usize>,
    cut_on: Option<usize>,
    limit: Option<usize>,
}

impl AgentProvider for Recorder {
    fn answer<'a>(
        &'a self,
        request: &'a AgentRequest,
        _on_text: &'a mut (dyn FnMut(&str) + Send),
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let mut requests = self.requests.lock().unwrap();
            requests.push(request.clone());
            if self.cancel_on == Some(requests.len()) {
                cancel.cancel();
            }
            if self.fail {
                return Err("offline".into());
            }
            if request.instructions.contains("MEETING_TITLE:")
                && let Some(reply) = &self.final_reply
            {
                return Ok(reply.clone());
            }
            let end = if self.cut_on == Some(requests.len()) { CUT_NOTE } else { "" };
            Ok(format!("## Notes {}\n- \"A\"{end}", requests.len()))
        })
    }

    fn enough_for(&self, requests: usize, _cancel: CancellationToken) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move { if self.limit.is_some_and(|limit| requests > limit) { Err(format!("needs {requests}")) } else { Ok(()) } })
    }
}

#[tokio::test]
async fn revoked_access_stops_later_sections_and_discards_late_recap_results() {
    let meeting = recorded(&"a".repeat(NOTES_SECTION_UNITS + 1));
    // Before dispatch, first section, second section, then final combination.
    for count in 0..=3 {
        let provider = Recorder { cancel_on: Some(count), ..Recorder::default() };
        let cancel = CancellationToken::new();
        if count == 0 { cancel.cancel(); }
        let result = crate::notes::meeting_recap_with_cancel(&provider, &meeting, "English", cancel.clone()).await;
        assert!(cancel.is_cancelled());
        assert_eq!(result.err().as_deref(), Some(crate::openai::ABORTED_MESSAGE));
        assert_eq!(provider.requests.lock().unwrap().len(), count);
    }
}

#[tokio::test]
async fn short_meetings_need_one_request() {
    let provider = Recorder::default();
    let notes = meeting_notes(&provider, "Kept after stop", "English").await.unwrap();
    assert_eq!(notes, "## Notes 1\n- \"A\"");
    let requests = provider.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].instructions, format!("{NOTES_PROMPT}{}", response_language("English")));
    assert_eq!(requests[0].text.as_deref(), Some("{\"transcript\":\"Kept after stop\"}"));
    assert!(requests[0].images.is_empty());
}

#[tokio::test]
async fn empty_transcripts_make_no_request() {
    let provider = Recorder::default();
    assert_eq!(meeting_notes(&provider, "", "English").await.unwrap(), "");
    assert!(provider.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn long_meetings_are_summarized_in_60000_unit_sections_then_combined() {
    let provider = Recorder::default();
    // The cut goes through the emoji, and the second section has it whole.
    let transcript = format!("{}\u{1f600}d", "c".repeat(59_999));
    let notes = meeting_notes(&provider, &transcript, "German").await.unwrap();
    assert_eq!(notes, "## Notes 3\n- \"A\"");
    let requests = provider.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].text.as_deref().unwrap(), format!("{{\"transcript\":\"{}\\ud83d\"}}", "c".repeat(59_999)));
    assert_eq!(requests[1].text.as_deref().unwrap(), format!("{{\"transcript\":\"{}\u{1f600}d\"}}", "c".repeat(OVERLAP_UNITS - 1)));
    for request in &requests[..2] {
        assert_eq!(request.instructions, format!("{NOTES_PROMPT}{SECTION_PROMPT}{}", response_language("German")));
    }
    assert_eq!(requests[2].instructions, format!("{COMBINE_NOTES_PROMPT}{OVERLAP_PROMPT}{}", response_language("German")));
    // Node: JSON.stringify({ notes }) for the two section answers.
    assert_eq!(
        requests[2].text.as_deref().unwrap(),
        "{\"notes\":[\"## Notes 1\\n- \\\"A\\\"\",\"## Notes 2\\n- \\\"A\\\"\"]}"
    );
}

#[test]
fn sections_share_a_few_minutes_and_start_at_a_line_a_sentence_or_a_word() {
    let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    // What was said, and how a section after the first one has to start.
    for (said, start) in [
        ("Ana: We ship on Friday. Bo owns it.\n\n", "Ana: "),
        ("We ship on Friday. Bo owns it. ", ""),
        ("no full stop here and it goes on ", ""),
        ("金曜日に出荷します。担当はボーです。", ""),
        ("\u{1f600}", "\u{1f600}"),
        // Here the earliest start is the second half of an emoji.
        ("a\u{1f600}", "a"),
        ("a", "a"),
    ] {
        let all = units(&said.repeat(150_000 / units(said).len()));
        let parts = sections(&all);
        assert_eq!(parts.len(), all.len().div_ceil(NOTES_SECTION_UNITS));
        assert_eq!(parts[0].len(), NOTES_SECTION_UNITS);
        for (index, part) in parts.iter().enumerate().skip(1) {
            let cut = index * NOTES_SECTION_UNITS;
            let end = all.len().min(cut + NOTES_SECTION_UNITS);
            let shared = part.len() - (end - cut);
            assert!((OVERLAP_UNITS / 2 - 50..=OVERLAP_UNITS).contains(&shared), "{said:?} shares {shared}");
            assert_eq!(*part, &all[cut - shared..end]);
            let text = String::from_utf16(&part[..100]).unwrap();
            assert!(text.starts_with(start) && !text.starts_with(char::is_whitespace), "{text:?}");
            let before = String::from_utf16_lossy(&all[cut - shared - 1..cut - shared]);
            assert!(said.chars().count() < 5 || before.ends_with([' ', '\n', '。']), "{said:?} starts after {before:?}");
        }
    }
    for short in ["", "a"] {
        assert_eq!(sections(&units(short)).concat(), units(short));
    }
}

#[tokio::test]
async fn long_notes_start_only_when_every_part_can_be_answered() {
    let long = "a".repeat(NOTES_SECTION_UNITS + 1);
    let short_of_one = Recorder { limit: Some(2), ..Recorder::default() };
    assert_eq!(meeting_notes(&short_of_one, &long, "English").await.unwrap_err(), "needs 3");
    assert!(short_of_one.requests.lock().unwrap().is_empty());
    let enough = Recorder { limit: Some(3), ..Recorder::default() };
    assert!(meeting_notes(&enough, &long, "English").await.is_ok());
    // One request says by itself when there is no answer left.
    let one = Recorder { limit: Some(0), ..Recorder::default() };
    assert!(meeting_notes(&one, "text", "English").await.is_ok());
}

#[tokio::test]
async fn notes_say_once_that_a_part_was_cut_off() {
    let long = "a".repeat(NOTES_SECTION_UNITS + 1);
    for cut_on in 1..=3 {
        let provider = Recorder { cut_on: Some(cut_on), ..Recorder::default() };
        let notes = meeting_notes(&provider, &long, "English").await.unwrap();
        assert_eq!(notes, format!("## Notes 3\n- \"A\"{CUT_NOTE}"));
        assert!(!provider.requests.lock().unwrap()[2].text.as_deref().unwrap().contains("cut off"));
    }
    let provider = Recorder { cut_on: Some(1), ..Recorder::default() };
    assert!(meeting_notes(&provider, "text", "English").await.unwrap().ends_with(CUT_NOTE));
}

#[tokio::test]
async fn a_failed_section_fails_the_notes() {
    let provider = Recorder { fail: true, ..Recorder::default() };
    assert_eq!(meeting_notes(&provider, "text", "English").await.unwrap_err(), "offline");
}

fn recorded(text: &str) -> Meeting {
    Meeting {
        id: "local".into(),
        title: meeting_title(1_000),
        started_at: 1_000,
        ended_at: 2_000,
        transcript: text.into(),
        notes: String::new(),
    }
}

#[tokio::test]
async fn only_the_final_request_asks_for_a_localized_title() {
    for (size, count) in [(40, 1), (NOTES_SECTION_UNITS, 1), (NOTES_SECTION_UNITS + 1, 3)] {
        let provider = Recorder {
            final_reply: Some("MEETING_TITLE: Revisão do lançamento\r\n\r\n## Resumo\nEm maio.".into()),
            ..Recorder::default()
        };
        let meeting = recorded(&"a".repeat(size));
        let recap = meeting_recap(&provider, &meeting, "Portuguese").await.unwrap();
        assert_eq!(recap.title.as_deref(), Some("Revisão do lançamento"));
        assert_eq!(recap.notes, "## Resumo\nEm maio.");
        let requests = provider.requests.lock().unwrap();
        assert_eq!(requests.len(), count);
        for (i, request) in requests.iter().enumerate() {
            assert_eq!(request.instructions.contains("MEETING_TITLE:"), i + 1 == count);
            assert!(request.instructions.contains("Portuguese"));
        }
    }
}

#[tokio::test]
async fn named_and_plain_markdown_recaps_keep_the_notes_contract() {
    let provider = Recorder::default();
    let mut meeting = recorded("Discussed mobile checkout.");
    let plain = meeting_recap(&provider, &meeting, "English").await.unwrap();
    assert!(plain.title.is_none());
    assert_eq!(plain.notes, "## Notes 1\n- \"A\"");
    meeting.title = "My own review".into();
    let named = meeting_recap(&provider, &meeting, "English").await.unwrap();
    assert!(named.title.is_none());
    assert_eq!(provider.requests.lock().unwrap()[1].instructions, format!("{NOTES_PROMPT}{}", response_language("English")));
    let empty = meeting_recap(&provider, &recorded("   "), "English").await.unwrap();
    assert!(empty.notes.is_empty() && empty.title.is_none());
    assert_eq!(provider.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn title_metadata_is_recognized_only_on_the_first_line() {
    for (reply, expected) in [
        ("MEETING_TITLE:\n## Summary\nYes", "## Summary\nYes"),
        ("## Summary\nMEETING_TITLE: a quote", "## Summary\nMEETING_TITLE: a quote"),
        ("MEETING_TITLE: No body", ""),
    ] {
        let provider = Recorder { final_reply: Some(reply.into()), ..Recorder::default() };
        let recap = meeting_recap(&provider, &recorded("Discussed checkout"), "English").await.unwrap();
        assert_eq!(recap.notes, expected);
    }
}
