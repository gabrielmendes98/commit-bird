//! Saved meetings: the list, and one meeting as a post.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{act, format_date};
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::shell::{Frame, page_header};
use crate::ui::workspace::WorkspaceView;
use crate::ui::{board, fields};

/// `askHistory(id, filter, prompt)`: the prompt defaults to the question, then the search text.
pub fn ask_history(v: &mut WorkspaceView, id: Option<String>, prompt: String, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let ps = &mut v.page_state;
    let search = fields::input_value(&ps.history_search, cx);
    let prompt = [prompt, fields::input_value(&ps.history_question, cx), search.clone()].into_iter().find(|p| !p.is_empty()).unwrap_or_default();
    if prompt.trim().is_empty() {
        ps.question_panel_open = true;
        ps.history_question.update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
        return;
    }
    if v.store.read(cx).state.busy {
        return;
    }
    ps.history_answer = Some("Thinking…".into());
    cx.notify();
    Store::dispatch(&v.store, Action::AskHistory { id, question: prompt, query: search }, cx);
}

/// Saved meetings: the search, the list, and the meeting that is open below it.
pub fn history(view: &mut WorkspaceView, state: &AppState, transcript_max: f32, cx: &mut Context<WorkspaceView>) -> Frame {
    let store = view.store.clone();
    let entity = cx.entity();
    let ps = &view.page_state;
    let query = fields::input_value(&ps.history_search, cx);
    let searching = !query.trim().is_empty();
    let open_id = ps.selected_meeting.clone();
    let rows = state.meetings.iter().map(|m| {
        let (id, s) = (m.id.clone(), store.clone());
        let minutes = (((m.ended_at - m.started_at) as f64 / 60_000.).round() as i64).max(1);
        kit::row(SharedString::from(format!("meeting-{}", m.id)), m.title.clone())
            .icon(icons::MEETING)
            .line(format!("{}, {}", format_date(m.started_at), if m.has_notes { "notes" } else { "transcript" }))
            .trailing(kit::small(format!("{minutes} min")).flex_none())
            .selected(open_id.as_deref() == Some(m.id.as_str()))
            .on_click(move |_, _, cx| Store::dispatch(&s, Action::OpenMeeting(id.clone()), cx))
    });
    let list = if state.meetings.is_empty() {
        let (title, sentence) = if searching { ("No sessions match that search", "The search reads titles, notes and transcripts.") } else { ("No sessions yet", "Completed meetings with speech will appear here.") };
        kit::empty_state(icons::SAVED, title, sentence)
    } else {
        div().flex().flex_col().gap(t::ROW_GAP).children(rows)
    };
    let ask = searching.then(|| {
        let (e, q) = (entity.clone(), query.clone());
        div()
            .mt(px(12.))
            .child(
                kit::banner(Tone::Info, "Ask AI uses up to eight recent saved meetings. The list below filters titles, notes and transcripts.").title(format!("Ask “{}”", query.trim())).action(
                    kit::button("history-ask-query", "Ask AI").primary().disabled(state.busy).on_click(move |_, window, cx| e.update(cx, |v, cx| ask_history(v, None, q.clone(), window, cx))),
                ),
            )
    });
    let panel_open = ps.question_panel_open;
    let question = {
        let (e_panel, e_ask) = (entity.clone(), entity.clone());
        div()
            .mt(px(16.))
            .child(
                kit::row("history-question-panel", "Ask a specific question or ask about a selected meeting").icon(if panel_open { icons::DOWN } else { icons::RIGHT }).on_click(move |_, _, cx| {
                    e_panel.update(cx, |v, cx| {
                        v.page_state.question_panel_open = !v.page_state.question_panel_open;
                        cx.notify()
                    })
                }),
            )
            .when(panel_open, |d| {
                d.child(
                    div()
                        .mt(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().flex_1().min_w_0().child(kit::text_field(&ps.history_question)))
                        .child(kit::button("submit-history-question", "Ask matches").large().disabled(state.busy).on_click(move |_, window, cx| e_ask.update(cx, |v, cx| ask_history(v, None, String::new(), window, cx)))),
                )
            })
    };
    let detail = ps.selected_meeting.clone().map(|id| div().relative().mt(px(24.)).child(probe("meetingDetail")).child(meeting_detail(view, state, &id, transcript_max, cx)));
    let refresh = kit::icon_button("history-refresh", icons::REFRESH, "Refresh").on_click(act(&store, Action::SearchMeetings(query)));
    let header = page_header(Page::History).tool(refresh).tool(super::meeting::new_chat_button(view, state, cx));
    let body = div()
        .child(kit::search_field(&view.page_state.history_search).probe("historySearch"))
        .children(ask)
        .when_some(view.page_state.history_answer.clone(), |d, answer| d.child(kit::card().mt(px(12.)).type_body().child(answer)))
        .child(
            div()
                .mt(px(20.))
                .mb(px(8.))
                .px(px(8.))
                .flex()
                .items_center()
                .justify_between()
                .child(kit::small("Saved sessions"))
                .child(div().flex().items_center().gap(px(6.)).text_color(t::muted()).child(kit::icon(icons::LOCK, 12.)).child(kit::small("Saved on this PC"))),
        )
        .child(list)
        .children(crate::github::ask_scope_text(&state.workbench).map(|text| div().id("ask-scope").mt(px(16.)).px(px(8.)).child(kit::help(text))))
        .child(question)
        .children(detail);
    Frame::new(header, body)
}

/// The open meeting: title, notes, what can be done with it, its tickets and its transcript.
fn meeting_detail(view: &WorkspaceView, state: &AppState, id: &str, transcript_max: f32, cx: &mut Context<WorkspaceView>) -> Div {
    let (store, entity, ps) = (&view.store, cx.entity(), &view.page_state);
    let id = id.to_string();
    let save = {
        let (s, id, title, notes) = (store.clone(), id.clone(), ps.meeting_title.clone(), ps.meeting_notes.clone());
        kit::button("save-meeting", "Save changes").save().disabled(state.busy).on_click(move |_, _, cx| {
            let title = title.read(cx).value().to_string();
            let notes = notes.read(cx).value().to_string();
            Store::dispatch(&s, Action::SaveMeeting { id: id.clone(), title, notes }, cx)
        })
    };
    let generate = if fields::textarea_value(&ps.meeting_notes, cx).is_empty() {
        act(store, Action::GenerateNotes(id.clone()))
    } else {
        let (s, id) = (store.clone(), id.clone());
        kit::confirm("Replace these notes with a new AI summary?", move |cx| Store::dispatch(&s, Action::GenerateNotes(id.clone()), cx))
    };
    let delete = {
        let (s, id) = (store.clone(), id.clone());
        kit::confirm("Delete this transcript and its notes from Meeting Copilot?", move |cx| Store::dispatch(&s, Action::DeleteMeeting(id.clone()), cx))
    };
    let ask = {
        let id = id.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| entity.update(cx, |v, cx| ask_history(v, Some(id.clone()), String::new(), window, cx))
    };
    kit::settings_card()
        .child(div().mb(px(16.)).child(kit::text_field(&ps.meeting_title).label("Title")))
        .child(kit::text_area(&ps.meeting_notes, 200.).label("Notes"))
        .child(
            div()
                .mt(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(save)
                .child(kit::button("generate-notes", "Generate notes").raised().icon(icons::IMPROVE).disabled(state.busy).on_click(generate))
                .child(kit::button("ask-this-meeting", "Ask about this meeting").raised().disabled(state.busy).on_click(ask))
                .child(div().flex_1())
                .child(kit::icon_button("export-meeting", icons::EXPORT, "Export Markdown").on_click(act(store, Action::ExportMeeting { id: id.clone(), copy: false })))
                .child(kit::icon_button("copy-meeting", icons::COPY, "Copy Markdown").on_click(act(store, Action::ExportMeeting { id: id.clone(), copy: true })))
                .child(kit::icon_button("copy-meeting-transcript", icons::TRANSCRIPT, "Copy transcript").on_click(act(store, Action::CopyText(ps.meeting_transcript.clone()))))
                .child(kit::icon_button("delete-meeting", icons::DELETE, "Delete").danger().disabled(state.busy).on_click(delete)),
        )
        .child(board::create_tickets_row(view, state, &id))
        .children(board::tickets_line(view, state, &id))
        .child(kit::section_title("Transcript").mt(px(20.)))
        .child(
            div()
                .id("meeting-transcript")
                .mt(px(8.))
                .max_h(px(transcript_max))
                .overflow_y_scroll()
                .track_scroll(&ps.meeting_transcript_scroll)
                .type_body()
                .text_color(t::text())
                .child(ps.meeting_transcript.clone()),
        )
}

