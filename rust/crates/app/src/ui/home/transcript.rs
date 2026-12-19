//! The Transcript page: what was heard, as messages of the meeting. Nothing is written here, so the
//! foot says where the listening is started.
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
        let sentence = if state.live {
            "Start listening from Meeting. Recognized speech will appear here and stay until the next meeting starts."
        } else {
            "Cloud transcripts appear when you pause or stop recording."
        };
        super::middle(kit::empty_state(icons::TRANSCRIPT, "Nothing heard yet", sentence)).into_any_element()
    } else {
        chat.clone().into_any_element()
    };
    let copy = kit::icon_button("copy-transcript", icons::COPY, "Copy transcript").disabled(empty).probe("copyTranscript").on_click(view.act(Action::CopyTranscript));
    let line = match (state.listening, state.live) {
        (true, true) => "Listening. New words appear at the end.",
        (true, false) => "Recording. The words appear when you pause or stop.",
        _ => "Listening is started and stopped on the Meeting page.",
    };
    let bar = kit::composer()
        .child(div().flex_1().min_w_0().pl(px(4.)).child(kit::help(line).text_color(t::placeholder())))
        .child(kit::button("open-meeting", "Open Meeting").icon(icons::MEETING).probe("openMeeting").on_click(view.act(Action::OpenPage(Page::Meeting))));
    let body = super::fill(view, state, window).child(div().flex_1().min_h_0().relative().child(words).child(probe("transcript")));
    Frame::new(page_header(Page::Transcript).tool(copy), body).foot(Some(super::foot(view, bar, cx)))
}
