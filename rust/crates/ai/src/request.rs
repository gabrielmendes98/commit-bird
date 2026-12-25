//! Request builders: `askFromScreenshot`, `askFromFullScreenshot`, `askWithContext`
//! (`src/agent.ts`) and the archive transcript built by `app-history-ask`
//! (`src/main.ts:572`).
//!
//! Each request carries all of its own context; reference context is resolved by the
//! caller (core's `ContextLibrary::agent_context`, the original `getAgentContext`).

use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::js;
use crate::prompts::{
    ARCHIVE_PROMPT, ASK_PROMPT, CODING_RESPONSE_RULES, CONTEXT_RULES, FULL_SCREENSHOT_PROMPT,
    INTERVIEW_PROMPT, NO_QUESTION_PROMPT, SCREENSHOT_PROMPT, SMART_PROMPT, response_language,
};

/// An image attached to a request, base64-encoded.
#[derive(Clone, PartialEq, Eq)]
pub struct ImageInput {
    pub base64: String,
    pub mime: String,
}

impl std::fmt::Debug for ImageInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageInput").finish_non_exhaustive()
    }
}

impl ImageInput {
    /// A PNG image (`png.toString("base64")`, `image/png`).
    pub fn png(bytes: &[u8]) -> Self {
        Self {
            base64: base64::engine::general_purpose::STANDARD.encode(bytes),
            mime: "image/png".into(),
        }
    }

    /// The bytes of the image, `None` when they are not base64.
    pub fn bytes(&self) -> Option<Vec<u8>> {
        base64::engine::general_purpose::STANDARD.decode(&self.base64).ok()
    }
}

/// Provider-independent input (`src/providers/types.ts`). Cancellation is passed to the
/// provider separately.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct AgentRequest {
    pub instructions: String,
    /// User text; `None` or empty sends no text part.
    pub text: Option<String>,
    pub images: Vec<ImageInput>,
}

impl std::fmt::Debug for AgentRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentRequest").field("images", &self.images.len()).field("has_text", &self.text.is_some()).finish_non_exhaustive()
    }
}

/// One earlier question and answer of the chat.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatTurn {
    pub question: String,
    pub answer: String,
}

impl std::fmt::Debug for ChatTurn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatTurn").finish_non_exhaustive()
    }
}

fn image_request(png: &[u8], prompt: &str, reference_context: &str, mode_instructions: Option<&str>) -> AgentRequest {
    // `[modeInstructions, instructions, CODING_RESPONSE_RULES].filter(Boolean).join("\n\n")`
    let mut instructions = [mode_instructions.unwrap_or(""), prompt, CODING_RESPONSE_RULES]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    if !reference_context.is_empty() {
        instructions.push_str(CONTEXT_RULES);
    }
    AgentRequest {
        instructions,
        text: (!reference_context.is_empty()).then(|| reference_context.to_string()),
        images: vec![ImageInput::png(png)],
    }
}

/// `askFromScreenshot`: a region screenshot.
pub fn screenshot_request(png: &[u8], reference_context: &str, mode_instructions: Option<&str>) -> AgentRequest {
    image_request(png, SCREENSHOT_PROMPT, reference_context, mode_instructions)
}

/// `askFromFullScreenshot`: the primary display.
pub fn full_screenshot_request(png: &[u8], reference_context: &str, mode_instructions: Option<&str>) -> AgentRequest {
    image_request(png, FULL_SCREENSHOT_PROMPT, reference_context, mode_instructions)
}

/// Input of `askWithContext`. `None` fields are the original's `undefined`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct AskInput {
    /// The question; empty asks for the latest actionable question.
    pub question: String,
    /// Live or archive transcript. `Some("")` is kept in the payload, `None` is omitted.
    pub transcript: Option<String>,
    /// Earlier turns; the last 8 are sent. `Some(vec![])` sends `"conversation":[]`.
    pub history: Option<Vec<ChatTurn>>,
    /// Active mode instructions.
    pub mode: Option<String>,
    /// Resolved reference context; empty for none. Ignored for archive questions.
    pub reference: String,
    /// PNG of the screen to attach.
    pub screenshot: Option<Vec<u8>>,
    /// A question about saved meetings: whole transcript, no mode, coding rules or references.
    pub archive: bool,
    /// Ask for verified assumptions and edge cases.
    pub smart: bool,
    /// Output language name (`outputLanguage()`), for example `"English"`.
    pub language: String,
}

impl std::fmt::Debug for AskInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AskInput").field("archive", &self.archive).field("has_screen", &self.screenshot.is_some()).finish_non_exhaustive()
    }
}

/// `askWithContext` (`src/agent.ts:101`). `text` is byte-identical to the original
/// `JSON.stringify(payload)`: keys `reference`, `conversation`, `transcript`, `question`
/// in that order (stable material first, for provider prefix caching), absent fields omitted, answers cut to 24,000 and the live transcript to
/// its last 80,000 UTF-16 code units.
pub fn ask_with_context_request(input: &AskInput) -> AgentRequest {
    let archive = input.archive;
    let mode = input.mode.as_deref().unwrap_or("");
    let mut instructions = [
        ASK_PROMPT,
        if archive { ARCHIVE_PROMPT } else { mode },
        if archive { "" } else { INTERVIEW_PROMPT },
        if archive { "" } else { CODING_RESPONSE_RULES },
        if input.smart { SMART_PROMPT } else { "" },
        if input.question.is_empty() { NO_QUESTION_PROMPT } else { "" },
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join("\n");
    instructions.push_str(&response_language(&input.language));

    let mut text = String::from("{");
    if !archive && !input.reference.is_empty() {
        text.push_str("\"reference\":");
        js::write_json_str(&input.reference, &mut text);
        text.push(',');
    }
    if let Some(history) = &input.history {
        text.push_str("\"conversation\":[");
        let recent = &history[history.len().saturating_sub(8)..];
        for (index, turn) in recent.iter().enumerate() {
            if index > 0 {
                text.push(',');
            }
            text.push_str("{\"question\":");
            js::write_json_str(&turn.question, &mut text);
            text.push_str(",\"answer\":");
            js::write_json_units(&js::head_units(&turn.answer, 24_000), &mut text);
            text.push('}');
        }
        text.push_str("],");
    }
    if let Some(transcript) = &input.transcript {
        text.push_str("\"transcript\":");
        if archive {
            js::write_json_str(transcript, &mut text);
        } else {
            js::write_json_units(&js::tail_units(transcript, 80_000), &mut text);
        }
        text.push(',');
    }
    text.push_str("\"question\":");
    js::write_json_str(&input.question, &mut text);
    text.push('}');

    AgentRequest {
        instructions,
        text: Some(text),
        images: input.screenshot.as_deref().map(ImageInput::png).into_iter().collect(),
    }
}

/// A saved meeting selected for an archive question.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ArchivedMeeting<'a> {
    pub title: &'a str,
    pub started_at_ms: i64,
    pub transcript: &'a str,
    pub notes: &'a str,
}

impl std::fmt::Debug for ArchivedMeeting<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArchivedMeeting").finish_non_exhaustive()
    }
}

/// The `transcript` of an archive question (`src/main.ts:577`): a JSON array of
/// `{title, date, transcript, notes}`, with transcripts cut to 75,000 and notes to 20,000
/// UTF-16 code units for one meeting, 7,000 and 2,000 each for several. Pass it as
/// `AskInput { transcript: Some(..), archive: true, .. }`.
pub fn archive_transcript(meetings: &[ArchivedMeeting<'_>]) -> String {
    let single = meetings.len() == 1;
    let (transcript_max, notes_max) = if single { (75_000, 20_000) } else { (7_000, 2_000) };
    let mut out = String::from("[");
    for (index, meeting) in meetings.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str("{\"title\":");
        js::write_json_str(meeting.title, &mut out);
        out.push_str(",\"date\":");
        js::write_json_str(&js::iso_date(meeting.started_at_ms), &mut out);
        out.push_str(",\"transcript\":");
        js::write_json_units(&js::head_units(meeting.transcript, transcript_max), &mut out);
        out.push_str(",\"notes\":");
        js::write_json_units(&js::head_units(meeting.notes, notes_max), &mut out);
        out.push('}');
    }
    out.push(']');
    out
}
