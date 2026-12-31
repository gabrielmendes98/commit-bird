//! Meeting presentation only. Capture, transcript and the question field belong to the window.
use commit_bird_core::workbench::settings::MeetingLayout;
use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder as _;

use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;

const VIEWS: [(MeetingLayout, &str, &str); 3] = [
    (MeetingLayout::Conversation, "Conversation", "layoutConversation"),
    (MeetingLayout::LiveSplit, "Live split", "layoutSplit"),
    (MeetingLayout::SpeakerFocus, "Speaker focus", "layoutSpeaker"),
];

pub(super) fn picker(view: &WorkspaceView, state: &AppState) -> kit::Button {
    let store = view.store.clone();
    let current = state.workbench.settings.meeting_layout;
    let label = VIEWS.iter().find(|v| v.0 == current).unwrap().1;
    kit::button("meeting-layout", label).quiet().tip(kit::Tip::new("Meeting layout"))
        .probe("meetingLayout").menu(move |_, _| {
            VIEWS.into_iter().map(|(layout, label, id)| {
                let store = store.clone();
                kit::menu_row(label).checked(layout == current).probe(id)
                    .on_pick(move |_, cx| Store::dispatch(&store, Action::SetMeetingLayout(layout), cx)).into()
            }).collect()
        })
}

pub(super) fn split(state: &AppState) -> bool {
    state.page == Page::Meeting && state.workbench.settings.meeting_layout == MeetingLayout::LiveSplit
}

// Allow at least 340 px for the transcript and 510 px for questions, code and answer actions.
pub(super) fn widths(viewport: Pixels) -> (Pixels, Option<Pixels>) {
    let available = viewport - crate::ui::desktop::nav() - px(1.);
    let transcript = (available >= px(850.)).then(|| (available * crate::ui::desktop::transcript()).max(px(340.)).min(available - px(510.)));
    (available - transcript.unwrap_or(px(0.)), transcript)
}

fn transcript(view: &WorkspaceView, state: &AppState, cx: &App) -> AnyElement {
    let heard = &view.page_state.heard;
    let text = if !state.session_open() {
        "Start listening to see the transcript."
    } else if let Some(notice) = state.capture_health().notice() {
        notice
    } else if !state.live && state.listening {
        "Pause or end recording to transcribe this clip."
    } else {
        "Waiting for speech…"
    };
    let body = if heard.read(cx).is_empty() {
        super::middle(kit::help(text).px(px(20.)).text_center()).into_any_element()
    } else {
        heard.clone().into_any_element()
    };
    let live = state.listening && state.live;
    div().size_full().flex().flex_col().bg(t::chrome())
        .child(div().flex().gap(px(8.)).items_center().px(t::PAGE_PAD).py(px(14.)).type_label()
            .text_color(if live { t::green_text() } else { t::muted() })
            .child(kit::icon(icons::AUDIO, 16.)).child(if state.session_open() && state.capture_label() != "Listening" { state.capture_label() } else if live { "Live transcript" } else { "Transcript" }).child(div().flex_1())
            .child(super::chat::reader::find_button(heard)))
        .when(heard.read(cx).is_empty(), |d| d.child(heard.clone()))
        .child(div().flex_1().min_h_0().child(body)).into_any_element()
}

pub(super) fn panes(view: &WorkspaceView, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> AnyElement {
    let chat = &view.page_state.conversation;
    let conversation = if chat.read(cx).is_empty() {
        let prompt = if state.listening { "Ask about the meeting below." } else { "Ask a question or resume listening." };
        super::middle(div().flex().flex_col().items_center().gap(px(14.))
            .child(img(crate::assets::brand_bird()).size(px(52.))).child(kit::help(prompt))).into_any_element()
    } else {
        chat.clone().into_any_element()
    };
    if let (_, Some(width)) = widths(window.viewport_size().width) {
        return div().size_full().flex()
            .child(
                div()
                    .relative()
                    .child(probe("wideSplit"))
                    .flex_none()
                    .w(width)
                    .h_full()
                    .border_r_1()
                    .border_color(t::divider())
                    .child(transcript(view, state, cx))
                .child(div().absolute().right_0().top_0().h_full().w(px(6.)).child(crate::ui::desktop::handle(crate::ui::desktop::Panel::Transcript,cx))))
            .child(div().flex_1().min_w_0().h_full().child(conversation)).into_any_element();
    }
    let showing = view.page_state.split_transcript;
    let mut tabs = div().flex().gap(px(6.)).px(t::PAGE_PAD).py(px(6.)).border_b_1().border_color(t::divider());
    for (show, label, id) in [(false, "Conversation", "splitChat"), (true, "Transcript", "splitTranscript")] {
        let entity = cx.entity();
        let button = kit::button(id, label).probe(id).on_click(move |_, _, cx| {
            entity.update(cx, |v, cx| {
                v.page_state.split_transcript = show;
                cx.notify();
            });
        });
        tabs = tabs.child(if show == showing { button.raised() } else { button.quiet() });
    }
    let content = if showing { transcript(view, state, cx) } else { conversation };
    div().size_full().flex().flex_col().child(tabs).child(div().flex_1().min_h_0().relative()
        .child(content).child(probe("compactSplit"))).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::widths;
    use gpui_kit::px;

    #[test]
    fn split_fits_the_actual_meeting_pane() {
        assert_eq!(widths(px(940.)).1, None);
        let (chat, transcript) = widths(px(1280.));
        assert!(chat >= px(510.) && transcript.unwrap() >= px(340.));
    }
}
