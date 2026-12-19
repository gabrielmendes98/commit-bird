//! The Transcript page: what was heard, as messages of the meeting. Nothing is written here, so the
//! bar at the foot only says what happens.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::Action;
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, icons};
use crate::ui::probe::probe;
use crate::ui::shell::{Frame, page_header};
use crate::ui::workspace::WorkspaceView;

fn empty_message(state: &AppState) -> (&'static str, &'static str) {
    match (state.listening, state.live) {
        (true, true) => ("Listening for speech", "Words will appear here as you speak."),
        (true, false) => ("Recording audio", "Pause or end the meeting to transcribe this clip."),
        _ if !state.listen_problem.is_empty() => ("Check your audio", "Open Meeting to review the audio source and try again."),
        _ if state.session_open() => ("Listening paused", "Resume from the sidebar to capture more audio."),
        _ if !state.has_stt_key => ("Set up transcription", "Add a transcription key in Settings to start listening."),
        (_, true) => ("Your live transcript", "Start listening in Meeting to follow along here."),
        _ => ("Your transcript", "Record a clip in Meeting, then pause or stop to transcribe it."),
    }
}

pub fn transcript(view: &WorkspaceView, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let chat = &view.page_state.heard;
    let empty = chat.read(cx).is_empty();
    let words = if empty {
        let (title, detail) = empty_message(state);
        super::middle(
            div().flex().flex_col().items_center().text_center().px(px(16.))
                .child(super::meeting::listening_art(view, state.listening))
                .child(div().mt(px(20.)).type_welcome().text_color(t::strong()).child(title))
                .child(div().mt(px(10.)).max_w(px(400.)).type_body().text_color(t::help()).child(detail)),
        ).into_any_element()
    } else {
        chat.clone().into_any_element()
    };
    let copy = kit::icon_button("copy-transcript", icons::COPY, "Copy transcript").disabled(empty).probe("copyTranscript").on_click(view.act(Action::CopyTranscript));
    let needs_setup = empty && !state.session_open() && !state.has_stt_key && state.listen_problem.is_empty();
    let audio_error = !state.listening && !state.listen_problem.is_empty();
    let (sign, ink, line) = match (state.listening, state.live) {
        (true, true) => (icons::AUDIO, t::green_text(), "Listening"),
        (true, false) => (icons::RECORD, t::green_text(), "Recording"),
        _ if audio_error => (icons::WARNING, t::yellow_text(), "Audio stopped"),
        _ if needs_setup => (icons::SETTINGS, t::muted(), "Setup required"),
        _ if state.session_open() => (icons::PAUSE, t::yellow_text(), "Paused"),
        _ if empty => (icons::LISTEN, t::muted(), "Ready to listen"),
        _ => (icons::TRANSCRIPT, t::muted(), "Meeting ended"),
    };
    let bar = kit::composer()
        .child(kit::icon(sign, 16.).flex_none().text_color(ink))
        .child(div().type_label().text_color(ink).child(line))
        .when(state.session_open(), |d| d.child(kit::help(super::meeting::audio_label(state.audio_source())).cut()))
        .child(div().flex_1())
        .when(state.listening && !empty, |d| d.child(div().w(px(48.)).h(px(24.)).child(view.page_state.waveform.clone())))
        .when(needs_setup, |d| d.child(super::meeting::open_settings(view, true)))
        .when(audio_error || (!state.session_open() && !needs_setup), |d| {
            d.child(kit::button("open-meeting", "Open Meeting").icon(icons::MEETING).primary()
                .probe("openMeeting").on_click(view.act(Action::OpenPage(Page::Meeting))))
        });
    let body = super::fill(view, state, window).child(div().flex_1().min_h_0().relative().child(words).child(probe("transcript")));
    Frame::new(page_header(Page::Transcript).tool(copy), body).foot(Some(super::foot(view, bar, cx)))
}

#[cfg(test)]
mod tests {
    use super::empty_message;
    use crate::shots::shot;

    #[test]
    fn empty_transcript_instructions_follow_the_session() {
        for (id, title) in [
            ("TRANSCRIPT-IDLE", "Your live transcript"),
            ("TRANSCRIPT-LIVE", "Listening for speech"),
            ("TRANSCRIPT-CLIP", "Recording audio"),
            ("TRANSCRIPT-PAUSED", "Listening paused"),
            ("TRANSCRIPT-SETUP", "Set up transcription"),
        ] {
            let (state, _) = shot(id);
            assert!(state.transcript.is_empty());
            assert_eq!(empty_message(&state).0, title);
        }
        let (mut state, _) = shot("TRANSCRIPT-IDLE");
        state.live = false;
        assert!(empty_message(&state).1.contains("pause or stop"));
        state.listen_problem = "Device disconnected".into();
        assert_eq!(empty_message(&state).0, "Check your audio");
    }
}
