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

/// Whose words are coming, when this PC does not listen itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Elsewhere {
    Room,
    Agent,
}

/// A room with notes, or an agent in a meeting. What can be read already goes first.
fn elsewhere(state: &AppState) -> Option<Elsewhere> {
    if state.session_open() {
        return None;
    }
    if let Some(heard) = state.heard_elsewhere().filter(|heard| !heard.over) {
        return Some(if heard.room { Elsewhere::Room } else { Elsewhere::Agent });
    }
    let room = state.workbench.room.call.as_ref().is_some_and(|call| call.notes.is_some());
    if room { Some(Elsewhere::Room) } else { state.workbench.agent.active().map(|_| Elsewhere::Agent) }
}

fn empty_message(state: &AppState) -> (&'static str, &str) {
    match elsewhere(state) {
        Some(Elsewhere::Room) => return ("Notes of the room", "What the people in the room say appears here, with their names."),
        Some(Elsewhere::Agent) => return ("The agent is listening", "What it hears appears here. With most speech models that is when the meeting is over."),
        None => {}
    }
    if !state.listening && let Some(reason) = state.listening_status.transcription_issue() {
        return ("Transcription stopped", reason);
    }
    if state.session_open() && state.capture_health() != crate::listening::Health::Paused
        && let Some(notice) = state.capture_health().notice() {
        return (state.capture_label(), notice);
    }
    match (state.listening, state.live) {
        (true, true) => ("Listening for speech", "Words will appear here as you speak."),
        (true, false) => ("Recording audio", "Pause or end the meeting to transcribe this clip."),
        _ if !state.listen_problem.is_empty() => ("Check your audio", "Open Meeting to review the audio source and try again."),
        _ if state.session_open() => ("Listening paused", "Resume from the sidebar to capture more audio."),
        _ if !state.transcription_ready() => ("Set up transcription", "Add a transcription key in Settings to start listening."),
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
                .child(div().mt(px(10.)).max_w(px(400.)).type_body().text_color(t::help()).child(detail.to_owned())),
        ).into_any_element()
    } else {
        chat.clone().into_any_element()
    };
    let what = state.heard_elsewhere().map_or(Action::CopyTranscript, |heard| Action::CopyText(heard.transcript.clone()));
    let copy = kit::icon_button("copy-transcript", icons::COPY, "Copy transcript").disabled(empty).probe("copyTranscript").on_click(view.act(what));
    // The audio of this PC and its key do not matter to words that come from somewhere else.
    let other = elsewhere(state);
    let needs_setup = other.is_none() && empty && !state.session_open() && !state.transcription_ready() && state.listen_problem.is_empty();
    let audio_error = other.is_none() && !state.listening && !state.listen_problem.is_empty();
    let (sign, ink, line) = match (state.listening, state.live) {
        (true, true) => (icons::AUDIO, t::green_text(), "Listening"),
        (true, false) => (icons::RECORD, t::green_text(), "Recording"),
        _ if other == Some(Elsewhere::Room) => (icons::ROOM, t::green_text(), "Notes of the room"),
        _ if other == Some(Elsewhere::Agent) => (icons::AGENT, t::green_text(), "Words of the agent"),
        _ if audio_error => (icons::WARNING, t::yellow_text(), "Audio stopped"),
        _ if needs_setup => (icons::SETTINGS, t::muted(), "Setup required"),
        _ if state.session_open() => (icons::PAUSE, t::yellow_text(), "Paused"),
        _ if empty => (icons::LISTEN, t::muted(), "Ready to listen"),
        _ => (icons::TRANSCRIPT, t::muted(), "Meeting ended"),
    };
    let ink = if state.session_open() { state.capture_health().color() } else { ink };
    let line = if state.session_open() { state.capture_label() } else { line };
    let bar = kit::composer()
        .child(kit::icon(sign, 16.).flex_none().text_color(ink))
        .child(div().type_label().text_color(ink).child(line))
        .when(state.session_open(), |d| d.child(kit::help(super::meeting::audio_label(state.audio_source())).cut()))
        .when(other == Some(Elsewhere::Room), |d| d.child(kit::help("Everybody in the room sees them.").cut()))
        .child(div().flex_1())
        .when(state.listening && !empty, |d| d.child(div().w(px(48.)).h(px(24.)).child(view.page_state.waveform.clone())))
        .when(needs_setup, |d| d.child(super::meeting::open_settings(view, true)))
        .when(audio_error || (!state.session_open() && !needs_setup), |d| {
            let open = kit::button("open-meeting", "Open Meeting").icon(icons::MEETING).probe("openMeeting").on_click(view.act(Action::OpenPage(Page::Meeting)));
            d.child(if other.is_some() { open } else { open.primary() })
        });
    let body = super::fill(view, state, window).children(status(view, state, cx)).children(super::agent::line(view, state)).when(empty, |d| d.child(chat.clone())).child(div().flex_1().min_h_0().relative().child(words).child(probe("transcript")));
    let mut header=page_header(Page::Transcript);
    if state.session_open(){header=header.tool(crate::ui::recorder::button()).tool(super::review::button(cx.entity(),None));}
    Frame::new(header.tool(super::chat::reader::find_button(chat)).tool(copy), body).foot(Some(super::foot(view, bar, cx)))
}

/// Keep the interruption log outside the virtualized speech rows. Its button
/// has a stable height even while an interruption opens or recovers.
pub(super) fn status(view: &WorkspaceView, state: &AppState, cx: &Context<WorkspaceView>) -> Option<Div> {
    use crate::listening::Save;
    let health = &state.listening_status;
    if state.heard_elsewhere().is_some() { return None }
    // Conversation already has transport, source and status in its header and
    // sidebar. Reserve the steady strip for reader panes and actionable events.
    if state.page == Page::Meeting && !super::layout::split(state) && health.events.is_empty()
        && matches!(health.save, Save::None) { return None }
    let issue = health.transcription_issue();
    let mut action = None;
    let mut message = health.detail();
    let store = view.store.read(cx);
    match &health.save {
        Save::Saved(id) => {
            let failed = store.failed_notes.contains(id);
            let preparing = store.pending_auto_notes.contains(id) || store.rewriting_notes.as_ref() == Some(id);
            let ready = state.meetings.iter().any(|m| &m.id == id && m.has_notes);
            message = if failed {
                action = Some(("Retry recap", Action::GenerateNotes(id.clone())));
                "Transcript saved · Recap failed"
            } else if preparing {
                "Transcript saved · Preparing recap"
            } else if ready {
                "Recap ready"
            } else {
                "Transcript saved"
            }.into();
            if action.is_none() { action = Some(("Open", Action::OpenMeeting(id.clone()))); }
            if health.incomplete { message.push_str(" · Some speech may be missing"); }
        }
        Save::Failed => {
            message = "Transcript not saved · Keep this meeting open".into();
            action = Some(("Retry save", Action::EndSession));
        }
        Save::Saving => message = "Capture stopped · Saving transcript…".into(),
        Save::Pausing => message = "Capture stopped · Finishing last words…".into(),
        Save::None if !state.session_open() && health.events.is_empty() => return None,
        Save::None if !state.session_open() => message = issue.unwrap_or("Meeting ended").into(),
        Save::None if !state.listening && health.warning() => action = state.session_started_at.map(|at| ("Retry", Action::RetryListening(at))),
        Save::None if !state.listening => message = state.capture_health().notice().unwrap_or(state.capture_label()).into(),
        Save::None if message.is_empty() => {
            message = if !state.live { "Recording a clip" } else if state.transcript.is_empty() { "Listening for speech" } else { "Listening" }.into();
            message.push_str(" · ");
            message.push_str(super::meeting::audio_label(state.audio_source()));
        }
        _ => {}
    }
    let mut strip = div().flex_none().flex().items_center().gap(px(8.)).px(px(16.)).h(px(40.))
        .border_b_1().border_color(t::divider()).child(probe("listeningStatus"))
        .child(kit::icon(if health.warning() { icons::WARNING } else { icons::AUDIO }, 15.)
            .text_color(state.capture_health().color()))
        .child(kit::help(message).flex_1().min_w_0().cut());
    if issue.is_some() && !state.listening {
        if health.openai_quota(state) {
            strip = strip.child(crate::listening::billing_button());
        }
        let weak = view.view.clone();
        strip = strip.child(kit::button("speech-settings", "Transcription settings").quiet().probe("speechErrorSettings")
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |v, cx| v.open_settings_at(crate::ui::settings::Section::Transcription, cx));
            }));
    }
    if let Some((label, what)) = action {
        strip = strip.child(kit::button("listening-action", label).quiet().disabled(state.busy)
            .probe("listeningAction").on_click(view.act(what)));
    }
    if !health.events.is_empty() {
        let store = view.store.clone();
        strip = strip.child(kit::button("interruptions", format!("Events · {}", health.events.len())).quiet()
            .icon(icons::DOWN).probe("listeningEvents").menu(move |_, cx| {
                store.read(cx).state.listening_status.events.iter().rev().map(|event| {
                    let row = kit::menu_row(event.label()).hint(event.detail());
                    if let Some(text) = event.diagnostic.clone() {
                        let store = store.clone();
                        row.on_pick(move |_, cx| store.update(cx, |s, cx| s.notify_user(text.clone(), true, cx))).into()
                    } else { row.into() }
                }).collect()
            }));
    }
    Some(strip.relative())
}

#[cfg(test)]
mod tests {
    use super::{Elsewhere, elsewhere, empty_message};
    use crate::shots::shot;

    #[test]
    fn words_from_a_room_or_an_agent_do_not_ask_for_the_audio_of_this_pc() {
        let (mut state, _) = shot("ROOM-NOTES");
        assert_eq!(elsewhere(&state), Some(Elsewhere::Room));
        // Notes that just began, on a PC without a key and with an old problem of its microphone.
        let call = state.workbench.room.call.as_mut().unwrap();
        call.transcript.clear();
        (state.has_stt_key, state.listen_problem) = (false, "Device disconnected".into());
        assert_eq!((elsewhere(&state), empty_message(&state).0), (Some(Elsewhere::Room), "Notes of the room"));
        // Without notes, and while this PC listens itself, its own state counts again.
        state.workbench.room.call.as_mut().unwrap().notes = None;
        assert_eq!((elsewhere(&state), empty_message(&state).0), (None, "Check your audio"));
        let (mut state, _) = shot("ROOM-NOTES");
        state.listening = true;
        assert_eq!(elsewhere(&state), None);
    }

    #[test]
    fn failed_transcription_keeps_the_reason_after_end_but_clears_on_resume() {
        let (mut state, _) = shot("TRANSCRIPT-PAUSED");
        let reason = "Transcription failed (401). Check your transcription key and provider access in Settings.";
        state.listening_status.transcription_failed(11, reason);
        assert_eq!(empty_message(&state), ("Transcription stopped", reason));
        assert_eq!(state.listening_status.detail(), reason);
        let mut ended = state.listening_status.clone();
        ended.close(12);
        assert_eq!(ended.transcription_issue(), Some(reason));
        assert!(!ended.events[0].record().label.contains("401"));
        state.listening_status.resume(14);
        assert_eq!(state.listening_status.transcription_issue(), None);
        state.listening_status.transcription_failed(15, "private-echo");
        assert_eq!(state.listening_status.transcription_issue(), None);
        assert!(!state.listening_status.detail().contains("private-echo"));
    }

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
        state.session_started_at = Some(std::time::Instant::now());
        assert_eq!(empty_message(&state).0, "Stopped");
        assert!(!empty_message(&state).1.contains("paused"));
        let (lost, _) = shot("AUDIO-REPAIR");
        assert_eq!(lost.capture_label(), "Check audio");
    }
}
