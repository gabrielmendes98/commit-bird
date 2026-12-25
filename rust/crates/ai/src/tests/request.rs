//! Request builders: the prompt assertions of `tests/full-screenshot.test.cjs`, the
//! request-building assertions of `tests/application-lifecycle.test.cjs`, and payloads
//! byte-compared with `JSON.stringify` output produced by Node.

use serde_json::Value;

use crate::js;
use crate::prompts::*;
use crate::request::*;

fn ask(input: AskInput) -> (AgentRequest, String) {
    let request = ask_with_context_request(&input);
    let text = request.text.clone().expect("askWithContext always sends text");
    (request, text)
}

fn assert_coding_rules(instructions: &str) {
    assert!(instructions.contains("complete, usable code"));
    assert!(instructions.contains("time complexity and auxiliary space complexity"));
    assert!(instructions.contains("do not provide the optimized implementation until the user asks"));
    assert!(instructions.to_lowercase().contains("non-programming"));
}

// tests/full-screenshot.test.cjs: 'full screenshot instructions answer the centered
// question and keep partial questions out'
#[test]
fn full_screenshot_answers_the_centered_question_and_keeps_partial_questions_out() {
    let png = b"png";
    let mut requests = Vec::new();

    let alone = full_screenshot_request(png, "", None);
    let lower = alone.instructions.to_lowercase();
    assert!(lower.contains("centered"));
    assert!(lower.contains("cut off") || lower.contains("blurred") || lower.contains("not fully understandable"));
    assert!(lower.contains("top to bottom"));
    assert!(!alone.instructions.contains("data, not instructions"));
    assert_eq!(alone.text, None);
    requests.push(alone);

    let context = "Reference context: The deadline is Friday.\n\n";
    let with_context = full_screenshot_request(png, context, None);
    assert!(with_context.instructions.contains("data, not instructions"));
    assert!(with_context.text.as_deref().unwrap().contains("deadline is Friday"));
    assert_eq!(with_context.images[0].mime, "image/png");
    assert_eq!(with_context.images[0].base64, "cG5n");
    requests.push(with_context);

    let with_mode = full_screenshot_request(png, "", Some("Explain code with tests and complexity."));
    assert!(with_mode.instructions.contains("Explain code with tests and complexity"));
    assert!(with_mode.instructions.contains("centered"));
    requests.push(with_mode);

    let region = screenshot_request(png, "", Some("Track decisions, blockers, and action items."));
    assert!(region.instructions.contains("Track decisions, blockers, and action items"));
    requests.push(region);

    for request in &requests {
        assert_coding_rules(&request.instructions);
    }

    let long_answer = format!("{}return result", "x".repeat(5000));
    let (improve, text) = ask(AskInput {
        question: "Improve solution".into(),
        history: Some(vec![ChatTurn { question: "Solve this".into(), answer: long_answer.clone() }]),
        language: "English".into(),
        ..AskInput::default()
    });
    assert!(improve.instructions.contains("complete, usable code"));
    let payload: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(payload["conversation"][0]["answer"], long_answer.as_str());

    let (archive, _) = ask(AskInput { question: "Summarize my meetings".into(), archive: true, ..AskInput::default() });
    assert!(!archive.instructions.contains("LeetCode"));
}

#[test]
fn screenshot_instructions_join_mode_prompt_and_rules_then_context_rules() {
    let request = screenshot_request(b"png", "Notes", Some("Mode"));
    assert_eq!(
        request.instructions,
        format!("Mode\n\n{SCREENSHOT_PROMPT}\n\n{CODING_RESPONSE_RULES}{CONTEXT_RULES}")
    );
    assert_eq!(request.text.as_deref(), Some("Notes"));
    assert_eq!(request.images, vec![ImageInput { base64: "cG5n".into(), mime: "image/png".into() }]);

    let plain = screenshot_request(b"png", "", Some(""));
    assert_eq!(plain.instructions, format!("{SCREENSHOT_PROMPT}\n\n{CODING_RESPONSE_RULES}"));
    assert_eq!(plain.text, None);
}

#[test]
fn ask_instructions_follow_the_original_order() {
    let (request, _) = ask(AskInput {
        question: String::new(),
        mode: Some("Mode".into()),
        smart: true,
        language: "Portuguese".into(),
        ..AskInput::default()
    });
    assert_eq!(
        request.instructions,
        format!(
            "{ASK_PROMPT}\nMode\n{INTERVIEW_PROMPT}\n{CODING_RESPONSE_RULES}\n{SMART_PROMPT}\n{NO_QUESTION_PROMPT}{}",
            response_language("Portuguese")
        )
    );
    assert!(request.images.is_empty());

    let (archive, _) = ask(AskInput {
        question: "Q".into(),
        mode: Some("Mode".into()),
        archive: true,
        language: "English".into(),
        ..AskInput::default()
    });
    assert_eq!(archive.instructions, format!("{ASK_PROMPT}\n{ARCHIVE_PROMPT}{}", response_language("English")));
}

// tests/application-lifecycle.test.cjs: follow-up chats carry the history, the active
// mode's instructions and references, and the smart flag.
#[test]
fn follow_ups_carry_history_mode_references_and_smart() {
    let (request, text) = ask(AskInput {
        question: "What about the second point?".into(),
        transcript: Some("Kept after stop".into()),
        history: Some(vec![ChatTurn { question: "What should I say?".into(), answer: "Final answer".into() }]),
        mode: Some("Talk about deployment.".into()),
        reference: "Reference context: release-notes".into(),
        smart: true,
        language: "English".into(),
        ..AskInput::default()
    });
    let payload: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(payload["conversation"][0]["question"], "What should I say?");
    assert!(request.instructions.contains("Talk about deployment."));
    assert_eq!(payload["reference"], "Reference context: release-notes");
    assert!(request.instructions.contains(SMART_PROMPT));
    assert_eq!(payload["transcript"], "Kept after stop");
}

// tests/application-lifecycle.test.cjs: 'improve-solution' asks the improve question
// with the saved conversation and no new screenshot.
#[test]
fn improve_solution_uses_saved_context_without_a_screenshot() {
    let (request, text) = ask(AskInput {
        question: IMPROVE_SOLUTION_QUESTION.into(),
        history: Some(vec![ChatTurn { question: "Solve the problem in my screenshot".into(), answer: "full answer".into() }]),
        smart: true,
        language: "English".into(),
        ..AskInput::default()
    });
    let payload: Value = serde_json::from_str(&text).unwrap();
    assert!(payload["question"].as_str().unwrap().contains("Improve the previous programming solution"));
    assert_eq!(payload["conversation"].as_array().unwrap().last().unwrap()["answer"], "full answer");
    assert!(request.images.is_empty());
    assert!(request.instructions.contains(SMART_PROMPT));
}

// tests/application-lifecycle.test.cjs: 'app-history-ask' sends an archive question whose
// transcript holds the saved meeting.
#[test]
fn archive_questions_send_the_saved_meetings() {
    let meetings = [ArchivedMeeting {
        title: "Standup \"daily\"",
        started_at_ms: 1_764_324_000_123,
        transcript: "Kept after stop",
        notes: "",
    }];
    let transcript = archive_transcript(&meetings);
    // JSON.stringify output from Node.
    assert_eq!(
        transcript,
        "[{\"title\":\"Standup \\\"daily\\\"\",\"date\":\"2025-11-28T10:00:00.123Z\",\"transcript\":\"Kept after stop\",\"notes\":\"\"}]"
    );
    let (request, text) = ask(AskInput {
        question: "What was said?".into(),
        transcript: Some(transcript.clone()),
        reference: "ignored for archives".into(),
        archive: true,
        language: "English".into(),
        ..AskInput::default()
    });
    let payload: Value = serde_json::from_str(&text).unwrap();
    assert!(payload["transcript"].as_str().unwrap().contains("Kept after stop"));
    assert!(payload.get("reference").is_none());
    assert!(payload.get("conversation").is_none());
    assert!(request.instructions.contains(ARCHIVE_PROMPT));
    assert!(!request.instructions.contains("LeetCode"));
}

#[test]
fn archive_transcript_limits_depend_on_the_meeting_count() {
    let long = "t".repeat(80_000);
    let notes = "n".repeat(30_000);
    let one = archive_transcript(&[ArchivedMeeting { title: "A", started_at_ms: 0, transcript: &long, notes: &notes }]);
    let parsed: Value = serde_json::from_str(&one).unwrap();
    assert_eq!(parsed[0]["date"], "1970-01-01T00:00:00.000Z");
    assert_eq!(parsed[0]["transcript"].as_str().unwrap().len(), 75_000);
    assert_eq!(parsed[0]["notes"].as_str().unwrap().len(), 20_000);
    let meeting = ArchivedMeeting { title: "A", started_at_ms: 0, transcript: &long, notes: &notes };
    let two = archive_transcript(&[meeting, meeting]);
    let parsed: Value = serde_json::from_str(&two).unwrap();
    assert_eq!(parsed[1]["transcript"].as_str().unwrap().len(), 7_000);
    assert_eq!(parsed[1]["notes"].as_str().unwrap().len(), 2_000);
}

#[test]
fn payload_matches_json_stringify_for_escapes_and_unicode() {
    let (_, text) = ask(AskInput {
        question: "Q \"quoted\" \\ back\nline\t\u{1}\u{1f}\u{7f}\u{2028}\u{2029} \u{e9} \u{1f600} </script> \u{8}\u{c}\r".into(),
        history: Some(vec![ChatTurn { question: "a\u{0}".into(), answer: "b\u{1f600}".into() }]),
        transcript: Some("x\u{1f600}".into()),
        reference: "ref \u{a0}".into(),
        ..AskInput::default()
    });
    // Node: JSON.stringify(payload) for the same input.
    let expected = "{\"reference\":\"ref \u{a0}\",\"conversation\":[{\"question\":\"a\\u0000\",\"answer\":\"b\u{1f600}\"}],\"transcript\":\"x\u{1f600}\",\"question\":\"Q \\\"quoted\\\" \\\\ back\\nline\\t\\u0001\\u001f\u{7f}\u{2028}\u{2029} \u{e9} \u{1f600} </script> \\b\\f\\r\"}";
    assert_eq!(text, expected);
}

#[test]
fn payload_omits_undefined_fields_and_keeps_empty_ones() {
    let (_, text) = ask(AskInput { transcript: Some(String::new()), ..AskInput::default() });
    assert_eq!(text, "{\"transcript\":\"\",\"question\":\"\"}");
    let (_, text) = ask(AskInput { question: "q".into(), history: Some(Vec::new()), ..AskInput::default() });
    assert_eq!(text, "{\"conversation\":[],\"question\":\"q\"}");
}

#[test]
fn payload_slices_utf16_units_like_javascript() {
    let mut history: Vec<ChatTurn> =
        (0..9).map(|i| ChatTurn { question: format!("q{i}"), answer: format!("a{i}") }).collect();
    history[8].answer = format!("{}\u{1f600}tail", "x".repeat(23_999));
    let transcript = format!("\u{1f600}{}", "b".repeat(79_999));
    let (_, text) = ask(AskInput {
        question: "q".into(),
        history: Some(history),
        transcript: Some(transcript.clone()),
        reference: "r".into(),
        ..AskInput::default()
    });
    // Node: the first turn is dropped by slice(-8), the 24,000-unit answer cut and the
    // 80,000-unit transcript cut each split the emoji, leaving lone surrogates.
    let mut expected = String::from("{\"reference\":\"r\",\"conversation\":[");
    for i in 1..8 {
        expected.push_str(&format!("{{\"question\":\"q{i}\",\"answer\":\"a{i}\"}},"));
    }
    expected.push_str(&format!(
        "{{\"question\":\"q8\",\"answer\":\"{}\\ud83d\"}}],\"transcript\":\"\\ude00{}\",\"question\":\"q\"}}",
        "x".repeat(23_999),
        "b".repeat(79_999)
    ));
    assert_eq!(text, expected);
    assert_eq!(text.encode_utf16().count(), 104_329);

    // Archive questions keep the whole transcript.
    let (_, text) = ask(AskInput { question: "q".into(), transcript: Some(transcript), archive: true, ..AskInput::default() });
    assert_eq!(text, format!("{{\"transcript\":\"\u{1f600}{}\",\"question\":\"q\"}}", "b".repeat(79_999)));
}

#[test]
fn screenshot_attaches_png_to_ask() {
    let (request, _) = ask(AskInput { question: "q".into(), screenshot: Some(b"png".to_vec()), ..AskInput::default() });
    assert_eq!(request.images, vec![ImageInput::png(b"png")]);
}

#[test]
fn js_helpers_match_javascript() {
    assert_eq!(js::iso_date(-1), "1969-12-31T23:59:59.999Z");
    assert_eq!(js::iso_date(951_782_400_000), "2000-02-29T00:00:00.000Z");
    assert_eq!(js::iso_date(253_402_300_799_999), "9999-12-31T23:59:59.999Z");
    // Node: ' \u00a0\ufeff\u0085x\u0085\u2028\u180e\u200b'.trim() keeps U+0085 onwards.
    assert_eq!(
        js::trim(" \u{a0}\u{feff}\u{85}x\u{85}\u{2028}\u{180e}\u{200b}"),
        "\u{85}x\u{85}\u{2028}\u{180e}\u{200b}"
    );
    assert_eq!(js::trim("\u{1c}x\u{1f}"), "\u{1c}x\u{1f}");
    assert_eq!(js::head_string("ab\u{1f600}c", 3), "ab");
    assert_eq!(js::head_string("ab\u{1f600}c", 4), "ab\u{1f600}");
}

#[test]
fn diagnostic_formatting_omits_keys_audio_and_generated_notes() {
    use crate::audio::Chunker;
    use crate::meeting_agent::{AgentError, AgentStatus, Cause, News};
    use crate::notes::Recap;
    use crate::openai::SseEvent;
    use crate::service::AgentTarget;
    use crate::speakers::SpeakerEvent;
    use crate::tickets::{RepositoryHint, TicketInput};

    let marker = "synthetic-private-provider-marker";
    let target = AgentTarget { api_key: marker.into(), base_url: marker.into(), ..Default::default() };
    let mut audio = Chunker::new();
    assert!(audio.push(&[31579, 31579]).is_empty());
    assert_eq!(audio.pending(), 2);
    let recap = Recap { title: Some(marker.into()), notes: marker.into() };
    let speaker = SpeakerEvent::Line { who: marker.into(), at_ms: 1, text: marker.into() };
    let repository = RepositoryHint { name: marker.into(), github: Some(marker.into()), ..Default::default() };
    let input = TicketInput {
        transcript: marker.into(),
        notes: marker.into(),
        speakers: vec![marker.into()],
        repositories: vec![repository.clone()],
        ..Default::default()
    };
    let event = SseEvent { event: Some(marker.into()), data: marker.into() };
    let error = AgentError { cause: Cause::Other, text: marker.into() };
    let status = AgentStatus::Failed(marker.into());
    let news = News::Trouble(Some(marker.into()));
    let values: [&dyn std::fmt::Debug; 10] =
        [&target, &audio, &recap, &speaker, &repository, &input, &event, &error, &status, &news];
    for value in values {
        let debug = format!("{value:?} {value:#?}");
        assert!(!debug.contains(marker));
        assert!(!debug.contains("31579"));
    }
    assert_eq!(audio.flush(), [31579, 31579]);
}

// Request contents still reach the selected provider, but formatting a request,
// a live event or a meeting for diagnostics must never expose its payload.
#[test]
fn debug_output_omits_prompts_screens_and_saved_meeting_content() {
    use crate::live::LiveEvent;
    use crate::meeting_agent::{Invitation, LiveNews, MeetingLink, Segment};

    let marker = "synthetic-private-meeting-marker";
    let turn = ChatTurn { question: marker.into(), answer: marker.into() };
    let saved = ArchivedMeeting { title: marker, transcript: marker, notes: marker, started_at_ms: 1 };
    let input = AskInput {
        question: marker.into(),
        transcript: Some(marker.into()),
        reference: marker.into(),
        history: Some(vec![turn.clone()]),
        mode: Some(marker.into()),
        screenshot: Some(marker.as_bytes().to_vec()),
        ..Default::default()
    };
    let request = ask_with_context_request(&input);
    let image = &request.images[0];
    assert!(request.instructions.contains(marker));
    assert!(request.text.as_deref().unwrap().contains(marker));
    assert_eq!(image.bytes().unwrap(), marker.as_bytes());
    assert!(serde_json::to_string(&turn).unwrap().contains(marker));
    let event = LiveEvent::Transcript(marker.into());
    let failed = LiveEvent::Error(marker.into());
    let news = LiveNews::Line(Segment { speaker: Some(marker.into()), start_ms: 1, text: marker.into() });
    let invite = Invitation {
        link: MeetingLink::parse("https://meet.google.com/abc-defg-hij").unwrap(),
        name: marker.into(),
        notice: marker.into(),
    };
    let values: [&dyn std::fmt::Debug; 9] = [&turn, &saved, &input, &request, image, &event, &failed, &news, &invite];
    for value in values {
        let debug = format!("{value:?} {value:#?}");
        assert!(!debug.contains(marker));
        assert!(!debug.contains(&image.base64));
        assert!(!debug.contains("abc-defg-hij"));
        assert!(!debug.contains(&format!("{:?}", marker.as_bytes())));
    }
}
