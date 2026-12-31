//! Only paginate plain prose. Tables, fenced code, and lists keep the existing
//! Markdown renderer and scroll intact, including while an answer streams.
use super::*;
use crate::theme::TypeStyles as _;
use crate::ui::overlay_markdown;
use commit_bird_core::workbench::meetings::speaker_of;

pub(super) fn current(state: &AppState) -> bool {
    state.overlay.status == Status::Answer && state.completed_reply() && state.overlay.text == state.latest_reply
}

pub(super) fn reply(state: &AppState) -> &str {
    if current(state) { state.displayed_reply() } else { &state.overlay.text }
}

fn plain(text: &str) -> bool {
    !text.contains(['*', '_', '`', '#', '|', '[', '>', '~'])
        && !text.lines().any(|l| {
            let l = l.trim_start();
            l.starts_with("- ") || l.starts_with("+ ") || l.trim_start_matches(|c: char| c.is_ascii_digit()).starts_with(". ")
        })
}

/// The slices include their separators so even a long, unbroken word is
/// recoverable exactly. Prefer the last complete sentence within the cue.
pub(super) fn cues(mut text: &str) -> Vec<&str> {
    if !plain(text) { return vec![text]; }
    let mut parts = Vec::new();
    while let Some((limit, _)) = text.char_indices().nth(104) {
        let head = &text[..limit];
        let mut end = 0;
        let mut space = 0;
        for (i, c) in head.char_indices().filter(|(_, c)| c.is_whitespace()) {
            space = i + c.len_utf8();
            if head[..i].ends_with(['.', '?', '!']) { end = space; }
        }
        if end == 0 { end = if space > 0 { space } else { limit }; }
        parts.push(&text[..end]);
        text = &text[end..];
    }
    parts.push(text);
    parts
}

fn lead(text: &str) -> Option<(&str, &str)> {
    let end = text.split_inclusive(char::is_whitespace)
        .scan(0, |n, word| { *n += word.len(); Some((*n, word)) })
        .find(|(_, word)| word.trim_end().ends_with(['.', '?', '!']) || word.ends_with('\n'))
        .map_or(text.len(), |(n, _)| n);
    let title = text[..end].trim();
    (!title.is_empty() && title.chars().count() <= 78).then(|| (title, text[end..].trim()))
}

pub(super) fn answer(state: &AppState, layout: OverlayLayout, text: &str, opacity: f32, previous: bool) -> Div {
    let side = layout == OverlayLayout::Sidecar;
    let cue = layout == OverlayLayout::CueStrip;
    let mut body = div().flex().flex_col().gap(px(7.)).px(px(if side { 18. } else { 22. })).py(px(14.));
    if state.overlay.status != Status::Answer {
        let health = state.capture_health();
        let capture_error = state.overlay.status == Status::Error
            && matches!(health, crate::listening::Health::Stopped | crate::listening::Health::SaveFailed);
        let text = if state.session_open() && (state.overlay.status == Status::Recording || capture_error) {
            health.notice().unwrap_or(text)
        } else { text };
        return body.text_size(px(15.)).line_height(relative(1.45))
            .when(state.overlay.status == Status::Error, |d| d.text_color(t::yellow_text()))
            .child(text.to_owned());
    }
    if cue && plain(text) {
        return body.text_center().text_size(px(25.)).line_height(relative(1.33)).font_weight(t::WEIGHT_NAME)
            .text_color(t::strong()).child(text.trim().to_owned());
    }
    if !cue && !state.stealth {
        if previous {
            body = body.child(kit::help("Previous reply").text_color(t::brand()));
        } else if side {
            body = body.child(kit::help("Suggested reply").font_weight(t::WEIGHT_NAME).text_color(t::brand()));
        } else if current(state) {
            let question = state.conversation.last().unwrap().question.trim();
            if !question.is_empty() {
                body = body.child(div().flex().items_center().gap(px(8.)).mb(px(4.))
                    .child(kit::icon(icons::MEETING, 16.).flex_none().text_color(t::muted()))
                    .child(kit::help(question.to_owned()).cut()));
            }
        }
    }
    let size = if side { 15. } else { 16. };
    if plain(text) && !state.chat_active {
        let mut detail = text.trim();
        if let Some((title, rest)) = lead(detail) {
            body = body.child(div().text_size(px(if side { 18. } else { 21. })).line_height(relative(1.3))
                .font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(title.to_owned()));
            detail = rest;
        }
        return body.when(!detail.is_empty(), |d| d.child(div().text_size(px(size)).line_height(relative(1.48)).child(detail.to_owned())));
    }
    body.child(overlay_markdown::render(text, opacity, if text.contains("```") { 14. } else { size }))
}

/// Bound the number of elements rebuilt on a live update, retaining the byte
/// offsets used for local timestamps. Older speech stays on the Transcript page.
fn recent_start(text: &str) -> usize {
    text.rmatch_indices("\n\n").nth(23).map_or(0, |(at, _)| at + 2)
}

/// Speaker names are available for rooms and meeting agents. A local input
/// without attribution remains “Meeting audio” even if someone says a name.
pub(super) fn transcript(state: &AppState, text: &str, height: f32, scroll: &ScrollHandle, open_full: Stateful<Div>) -> Stateful<Div> {
    let other = state.heard_elsewhere();
    let speakers = other.as_ref().map_or(&[][..], |o| o.speakers);
    let mut words = div().flex().flex_col().gap(px(11.)).px(px(18.)).py(px(12.))
        .child(div().flex().items_center().gap(px(6.)).text_color(t::muted())
            .child(kit::icon(icons::TRANSCRIPT, 15.)).child(kit::small("Transcript").font_weight(t::WEIGHT_NAME)));
    if text.is_empty() {
        let line = match (state.listening, state.live) {
            (true, true) => "Listening for speech…",
            (true, false) => "Pause or stop to transcribe this clip.",
            _ if state.session_open() => state.capture_label(),
            _ => "Start listening to follow the conversation.",
        };
        let line = if state.session_open() { state.capture_health().notice().unwrap_or(line) } else { line };
        words = words.child(kit::help(line));
    } else {
        let mut from = recent_start(text);
        if from > 0 { words = words.child(open_full); }
        for part in text[from..].split("\n\n") {
            let offset = from;
            from += part.len() + 2;
            if part.trim().is_empty() { continue; }
            let (name, said) = speaker_of(part, speakers).unwrap_or(("Meeting audio", part));
            let time = other.is_none().then(|| crate::model::heard_time(&state.heard_at, offset)).flatten()
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map(|time| time.with_timezone(&chrono::Local).format("%H:%M").to_string());
            let avatar = if name == "Meeting audio" {
                div().size(px(24.)).rounded_full().bg(t::hover()).flex().items_center().justify_center()
                    .child(kit::icon(icons::AUDIO, 14.).text_color(t::help()))
            } else {
                div().child(kit::avatar(name.to_owned(), 24.))
            };
            words = words.child(div().flex().gap(px(9.)).child(avatar.flex_none())
                .child(div().flex_1().min_w_0()
                    .child(div().flex().items_center().gap(px(7.))
                        .child(kit::help(name.to_owned()).cut().font_weight(t::WEIGHT_NAME).text_color(t::strong()))
                        .children(time.map(kit::small)))
                    .child(div().mt(px(2.)).text_size(px(14.)).line_height(relative(1.4)).child(said.to_owned()))));
        }
    }
    div().id("overlay-transcript").relative().flex_none().max_h(px(height)).overflow_y_scroll()
        .track_scroll(scroll).border_b_1().border_color(t::divider()).child(words).child(overlay_probe("overlayTranscript"))
}

#[cfg(test)]
mod tests {
    use super::{cues, lead, recent_start, reply};
    use crate::{model::ReplyEdit, shots::shot};

    #[test]
    fn a_long_transcript_keeps_recent_speech_at_its_original_offset() {
        let last = (1..=24).map(|i| format!("行 {i}")).collect::<Vec<_>>().join("\n\n");
        assert_eq!(recent_start(&last), 0);
        let transcript = format!("🪁\n\n{last}");
        assert_eq!(&transcript[recent_start(&transcript)..], last);
    }

    #[test]
    fn cues_keep_words_and_markdown_intact() {
        for text in ["Hello! ".repeat(80), "ありがとう".repeat(120), "abc\u{2003}xyz 🪁 ".repeat(50)] {
            let parts = cues(&text);
            assert!(parts.len() > 1);
            assert!(parts.iter().all(|p| !p.is_empty() && p.chars().count() <= 104));
            assert_eq!(parts.concat(), text);
        }
        let code = format!("\n```rust\n{}\n```", "let x = 3; ".repeat(80));
        assert_eq!(cues(&code), vec![code.as_str()]);
        assert_eq!(lead("Version 2.4 works. Try it."), Some(("Version 2.4 works.", "Try it.")));
    }

    #[test]
    fn a_shortened_reply_never_masks_a_new_answer_or_an_error() {
        let mut state = shot("GLANCE").0;
        state.reply_edit = ReplyEdit::Short { text: "short".into(), visible: true };
        assert_eq!(reply(&state), "short");
        state.overlay.text = "next".into();
        assert_eq!(reply(&state), "next");
        state.overlay.status = crate::model::Status::Error;
        assert_eq!(reply(&state), "next");
    }
}
