//! The Transcript page: what was heard, as messages of the meeting. Nothing is written here, so the
//! bar at the foot only says what happens.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::Action;
use crate::model::{AppState, Page};
use crate::theme as t;
use crate::ui::kit::{self, icons};
use crate::ui::probe::probe;
use crate::ui::shell::{Frame, page_header};
use crate::ui::workspace::WorkspaceView;

pub fn transcript(view: &WorkspaceView, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let chat = &view.page_state.heard;
    let empty = chat.read(cx).is_empty();
    let words = if empty {
        let sentence = if state.workbench.room.call.as_ref().is_some_and(|call| call.notes.is_some()) {
            "What the people in the room say appears here, with their names."
        } else if state.workbench.agent.active().is_some() {
            "What the agent hears appears here. With most speech models that is when the meeting is over."
        } else if state.live {
            "Start listening from Meeting. Recognized speech will appear here and stay until the next meeting starts."
        } else {
            "Cloud transcripts appear when you pause or stop recording."
        };
        super::middle(kit::empty_state(icons::TRANSCRIPT, "Nothing heard yet", sentence)).into_any_element()
    } else {
        chat.clone().into_any_element()
    };
    let other = state.heard_elsewhere();
    let what = other.as_ref().map_or(Action::CopyTranscript, |heard| Action::CopyText(heard.transcript.clone()));
    let copy = kit::icon_button("copy-transcript", icons::COPY, "Copy transcript").disabled(empty).probe("copyTranscript").on_click(view.act(what));
    let (sign, ink, line) = match (state.listening, state.live) {
        (true, true) => (icons::AUDIO, t::green_text(), "Listening. New words appear here."),
        (true, false) => (icons::RECORD, t::green_text(), "Recording. The words appear when you pause or stop."),
        _ if state.session_open() => (icons::PAUSE, t::yellow(), "Listening is paused."),
        _ if other.as_ref().is_some_and(|heard| heard.room && !heard.over) => (icons::AUDIO, t::green_text(), "These are the words said in the room. Everybody in it sees them."),
        _ if other.as_ref().is_some_and(|heard| !heard.over) => (icons::AGENT, t::help(), "These are the words the agent hears."),
        _ => (icons::LISTEN, t::muted(), "Listening starts on the Meeting page."),
    };
    let bar = kit::composer()
        .child(kit::icon(sign, 16.).flex_none().text_color(ink))
        .child(div().flex_1().min_w_0().child(kit::help(line)))
        .when(!state.session_open(), |d| d.child(kit::button("open-meeting", "Open Meeting").icon(icons::MEETING).probe("openMeeting").on_click(view.act(Action::OpenPage(Page::Meeting)))));
    let body = super::fill(view, state, window).children(super::agent::line(view, state)).child(div().flex_1().min_h_0().relative().child(words).child(probe("transcript")));
    Frame::new(page_header(Page::Transcript).tool(copy), body).foot(Some(super::foot(view, bar, cx)))
}
