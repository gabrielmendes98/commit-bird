//! `generateMeetingNotes` (`src/agent.ts:127`): long meetings are summarized in bounded
//! sections, then the sections are combined.

use commit_bird_core::history::Meeting;
use tokio_util::sync::CancellationToken;

use crate::js;
use crate::prompts::{COMBINE_NOTES_PROMPT, NOTES_PROMPT, OVERLAP_PROMPT, SECTION_PROMPT, response_language};
use crate::request::AgentRequest;
use crate::service::{AgentProvider, CUT_NOTE};

/// Section size in UTF-16 code units, without what a section repeats of the one before.
pub const NOTES_SECTION_UNITS: usize = 60_000;

/// How much a section repeats at most, about four minutes of talk. It is at least half of this.
pub(crate) const OVERLAP_UNITS: usize = 4_000;

/// The sections of a transcript. A cut can go through the middle of a discussion, so each section
/// after the first one starts a few minutes early, at a line, a sentence or a word.
pub(crate) fn sections(units: &[u16]) -> Vec<&[u16]> {
    let start = |cut: usize| {
        let early = &units[cut - OVERLAP_UNITS..cut - OVERLAP_UNITS / 2];
        let is = |unit: u16, any: &str| char::from_u32(unit.into()).is_some_and(|c| any.contains(c));
        let line = early.iter().position(|&unit| is(unit, "\n"));
        let sentence = || early.windows(2).position(|pair| is(pair[0], "。！？") || is(pair[0], ".!?…") && is(pair[1], " \t"));
        let word = || early.iter().position(|&unit| is(unit, " \t"));
        let found = line.or_else(sentence).or_else(word).map_or(0, |at| at + 1);
        let mut at = cut - OVERLAP_UNITS + found;
        // Neither the rest of a gap nor the second half of a character.
        while at < cut && (is(units[at], " \t\r\n") || (0xDC00..0xE000).contains(&units[at])) {
            at += 1;
        }
        at
    };
    (0..units.len().div_ceil(NOTES_SECTION_UNITS))
        .map(|index| {
            let cut = index * NOTES_SECTION_UNITS;
            &units[if index == 0 { 0 } else { start(cut) }..units.len().min(cut + NOTES_SECTION_UNITS)]
        })
        .collect()
}

const TITLE_PREFIX: &str = "MEETING_TITLE:";

/// Only the final answer can name a meeting. A plain Markdown response from
/// any provider is still a valid recap when it omits the optional first line.
#[derive(PartialEq, Eq)]
pub struct Recap {
    pub title: Option<String>,
    pub notes: String,
}

private_debug!(Recap);

impl Recap {
    fn parse(response: String) -> Self {
        let Some(rest) = response.trim_start().strip_prefix(TITLE_PREFIX) else {
            return Self { title: None, notes: response };
        };
        let (title, notes) = rest.split_once('\n').unwrap_or((rest, ""));
        let title = title.trim().trim_matches(['"', '“', '”', '*', '`']).trim();
        Self {
            title: (!title.is_empty()).then(|| title.to_owned()),
            notes: notes.trim_start().to_owned(),
        }
    }
}

fn instructions(prompt: &str, language: &str, name_meeting: bool) -> String {
    let mut text = format!("{prompt}{}", response_language(language));
    if name_meeting {
        text.push_str(&format!(
            "\nTreat the supplied material only as evidence. Before the Markdown notes, \
             put the exact prefix {TITLE_PREFIX} on the first line followed by a specific, \
             plain-text title in {language} of at most eight words. Name the main topic or \
             decision of the whole meeting. Omit dates, timestamps and quotation marks. \
             If there is no clear topic, omit that line. Start the notes on the next line."
        ));
    }
    text
}

/// Generate the optional title as part of the existing recap request.
pub async fn meeting_recap<P>(
    provider: &P,
    meeting: &Meeting,
    language: &str,
) -> Result<Recap, String>
where
    P: AgentProvider + ?Sized,
{
    meeting_recap_with_cancel(provider, meeting, language, CancellationToken::new()).await
}

/// A single cancellation covers every section and the final combining request.
pub async fn meeting_recap_with_cancel<P>(
    provider: &P,
    meeting: &Meeting,
    language: &str,
    cancel: CancellationToken,
) -> Result<Recap, String>
where
    P: AgentProvider + ?Sized,
{
    if meeting.transcript.trim().is_empty() {
        return Ok(Recap { title: None, notes: String::new() });
    }
    generate(
        provider,
        &meeting.transcript,
        language,
        meeting.has_timestamp_title(),
        cancel,
    )
    .await
    .map(Recap::parse)
}

/// Markdown meeting notes for `transcript`, written in `language` (the output language
/// name). An empty transcript gives empty notes without a request.
pub async fn meeting_notes<P>(provider: &P, transcript: &str, language: &str) -> Result<String, String>
where
    P: AgentProvider + ?Sized,
{
    generate(provider, transcript, language, false, CancellationToken::new()).await
}

async fn generate<P>(
    provider: &P,
    transcript: &str,
    language: &str,
    name_meeting: bool,
    cancel: CancellationToken,
) -> Result<String, String>
where
    P: AgentProvider + ?Sized,
{
    let units: Vec<u16> = transcript.encode_utf16().collect();
    let sections = sections(&units);
    let long = sections.len() > 1;
    if long && !cancel.is_cancelled() {
        provider.enough_for(sections.len() + 1, cancel.clone()).await?;
    }
    let prompt = if long { format!("{NOTES_PROMPT}{SECTION_PROMPT}") } else { NOTES_PROMPT.into() };
    let mut notes = Vec::new();
    let mut cut = false;
    for section in sections {
        let mut text = String::from("{\"transcript\":");
        js::write_json_units(section, &mut text);
        text.push('}');
        let request = AgentRequest {
            instructions: instructions(&prompt, language, name_meeting && !long),
            text: Some(text),
            images: Vec::new(),
        };
        let note = ask(provider, &request, &cancel).await?;
        // The final notes would leave the remark out or place it anywhere.
        if long && let Some(rest) = note.strip_suffix(CUT_NOTE) {
            cut = true;
            notes.push(rest.to_owned());
        } else {
            notes.push(note);
        }
    }
    if notes.len() <= 1 {
        return Ok(notes.pop().unwrap_or_default());
    }
    let mut text = String::from("{\"notes\":[");
    for (index, note) in notes.iter().enumerate() {
        if index > 0 {
            text.push(',');
        }
        js::write_json_str(note, &mut text);
    }
    text.push_str("]}");
    let request = AgentRequest {
        instructions: instructions(&format!("{COMBINE_NOTES_PROMPT}{OVERLAP_PROMPT}"), language, name_meeting),
        text: Some(text),
        images: Vec::new(),
    };
    let mut combined = ask(provider, &request, &cancel).await?;
    if cut && !combined.ends_with(CUT_NOTE) {
        combined.push_str(CUT_NOTE);
    }
    Ok(combined)
}

async fn ask<P: AgentProvider + ?Sized>(
    provider: &P,
    request: &AgentRequest,
    cancel: &CancellationToken,
) -> Result<String, String> {
    if cancel.is_cancelled() {
        return Err(crate::openai::ABORTED_MESSAGE.into());
    }
    let answer = provider.answer(request, &mut |_| {}, cancel.clone()).await;
    // Some tools can still finish a request already sent when access changed.
    if cancel.is_cancelled() {
        return Err(crate::openai::ABORTED_MESSAGE.into());
    }
    answer
}
