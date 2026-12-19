//! Saved meetings: the list as posts, and one meeting as a page to read and change. A question
//! about them is written at the foot, and its answer stands at the top.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{PageState, act, chat, format_date};
use crate::controller::{Action, Store};
use crate::model::{AppState, MeetingItem, Page};
use crate::theme as t;
use crate::ui::kit::{self, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::shell::{Frame, Header, body_width, page_header};
use crate::ui::workspace::WorkspaceView;
use crate::ui::{board, fields, markdown};

/// What stands for the answer until it is there.
const THINKING: &str = "Thinking…";

/// `askHistory(id, filter, prompt)`: the prompt defaults to the question, then the search text.
pub fn ask_history(v: &mut WorkspaceView, id: Option<String>, prompt: String, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let ps = &mut v.page_state;
    let search = fields::input_value(&ps.history_search, cx);
    let prompt = [prompt, fields::input_value(&ps.history_question, cx), search.clone()].into_iter().find(|p| !p.is_empty()).unwrap_or_default();
    if prompt.trim().is_empty() {
        ps.history_question.update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
        return;
    }
    if v.store.read(cx).state.busy {
        return;
    }
    ps.history_answer = Some(THINKING.into());
    ps.history_asked = Some((id.clone(), prompt.clone()));
    ps.history_question.update(cx, |i, cx| i.set_value("", window, cx));
    // The answer comes at the top of the page.
    v.main_scroll.set_offset(point(px(0.), px(0.)));
    cx.notify();
    Store::dispatch(&v.store, Action::AskHistory { id, question: prompt, query: search }, cx);
}

/// There is no answer: the question is in the field again, unless another one is written there.
pub fn history_failed(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let ps = &mut v.page_state;
    ps.history_answer = None;
    if let Some((_, question)) = ps.history_asked.take() {
        let free = fields::input_value(&ps.history_question, cx).is_empty() && fields::input_value(&ps.history_search, cx) != question;
        if free {
            ps.history_question.update(cx, |i, cx| i.set_value(question, window, cx));
        }
    }
    cx.notify();
}

/// A meeting was opened or saved and its words are in the fields.
pub fn meeting_shown(v: &mut WorkspaceView, cx: &mut App) {
    let ps = &mut v.page_state;
    ps.meeting_saved = meeting_words(ps, cx);
    ps.notes_open = ps.meeting_saved.1.is_empty();
}

/// Saved meetings was pressed, so the list is wanted. A meeting with changes stays open.
pub fn history_opened(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    if !meeting_edited(&v.page_state, cx) {
        v.page_state.selected_meeting = None;
        cx.notify();
    }
}

fn meeting_words(ps: &PageState, cx: &App) -> (String, String) {
    (fields::input_value(&ps.meeting_title, cx), fields::textarea_value(&ps.meeting_notes, cx))
}

fn meeting_edited(ps: &PageState, cx: &App) -> bool {
    ps.selected_meeting.is_some() && meeting_words(ps, cx) != ps.meeting_saved
}

fn minutes(meeting: &MeetingItem) -> i64 {
    (((meeting.ended_at - meeting.started_at) as f64 / 60_000.).round() as i64).max(1)
}

/// What a meeting has, in chips: its words, how long it was, its tickets.
fn chips(state: &AppState, meeting: &MeetingItem) -> Vec<Div> {
    let tickets = state.workbench.meeting_count(&meeting.id);
    let mut chips = vec![kit::chip(if meeting.has_notes { "Notes" } else { "Transcript" }), kit::chip(format!("{} min", minutes(meeting)))];
    if tickets > 0 {
        chips.push(kit::chip(if tickets == 1 { "1 ticket".to_string() } else { format!("{tickets} tickets") }));
    }
    chips
}

/// Saved meetings, or the one that is open.
pub fn history(view: &WorkspaceView, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let open = view.page_state.selected_meeting.clone();
    let frame = match &open {
        Some(id) => post(view, state, id, cx),
        None => list(view, state, window, cx),
    };
    frame.foot(Some(foot(view, state, open, cx)))
}

/// The question, and above it what is not saved.
fn foot(view: &WorkspaceView, state: &AppState, open: Option<String>, cx: &mut Context<WorkspaceView>) -> Div {
    let (entity, ps) = (cx.entity(), &view.page_state);
    let unsaved = open.clone().filter(|_| meeting_edited(ps, cx)).map(|id| {
        let (e, s) = (entity.clone(), view.store.clone());
        let (title, notes) = meeting_words(ps, cx);
        kit::unsaved_bar("This meeting has unsaved changes.")
            .child(kit::button("reset-meeting", "Reset").link().probe("resetMeeting").on_click(move |_, window, cx| {
                e.update(cx, |v, cx| {
                    let ps = &mut v.page_state;
                    let (title, notes) = ps.meeting_saved.clone();
                    ps.notes_open = notes.is_empty();
                    ps.meeting_title.update(cx, |i, cx| i.set_value(title, window, cx));
                    ps.meeting_notes.update(cx, |i, cx| i.set_value(notes, window, cx));
                    cx.notify();
                })
            }))
            .child(
                kit::button("save-meeting", "Save changes")
                    .save()
                    .disabled(state.busy)
                    .probe("saveMeeting")
                    .on_click(move |_, _, cx| Store::dispatch(&s, Action::SaveMeeting { id: id.clone(), title: title.clone(), notes: notes.clone() }, cx)),
            )
    });
    let (name, label) = if open.is_some() { ("ask-this-meeting", "Ask about this meeting") } else { ("submit-history-question", "Ask matches") };
    let ask = kit::button(name, label)
        .primary()
        .disabled(state.busy)
        .probe("askHistory")
        .on_click(move |_, window, cx| entity.update(cx, |v, cx| ask_history(v, open.clone(), String::new(), window, cx)));
    let field = div().flex_1().min_w_0().pl(px(4.)).relative().child(kit::bare_field(&ps.history_question)).child(probe("historyQuestion"));
    div().flex().flex_col().gap(t::FLOAT).children(unsaved).child(kit::composer().child(field).child(ask))
}

/// The question that was asked here and its answer, as messages.
fn answer(ps: &PageState, store: &Entity<Store>, open: Option<&str>) -> Option<Div> {
    let text = ps.history_answer.clone()?;
    let asked = ps.history_asked.as_ref();
    if asked.is_some_and(|(id, _)| id.as_deref() != open) {
        return None;
    }
    let reply = kit::message("history-answer", "Copilot").picture(kit::picture_of(img(crate::assets::app_icon()).size(px(30.))));
    let reply = if text == THINKING {
        reply.body(div().flex().items_center().gap(px(8.)).text_color(t::help()).child(kit::spinner(16.)).child(THINKING))
    } else {
        let copy = kit::button("copy-history-answer", "Copy response").icon(icons::COPY).on_click(act(store, Action::CopyText(text.clone())));
        reply.body(markdown::render_at(&text, 16., t::text().into())).body(div().pb(px(4.)).flex().child(copy))
    };
    let question = asked.map(|(_, question)| kit::message("history-asked", "You").picture(kit::avatar("You", 40.).icon(icons::PERSON)).body(question.clone()));
    Some(div().relative().mt(px(16.)).mx(-t::PAGE_PAD).flex().flex_col().gap(px(8.)).children(question).child(reply).child(probe("historyAnswer")))
}

fn list(view: &WorkspaceView, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let (store, entity, ps) = (&view.store, cx.entity(), &view.page_state);
    let query = fields::input_value(&ps.history_search, cx);
    let searching = !query.trim().is_empty();
    let posts = state.meetings.iter().enumerate().map(|(n, meeting)| {
        kit::post_card(SharedString::from(format!("meeting-{}", meeting.id)), meeting.title.clone())
            .line(format_date(meeting.started_at))
            .chips(chips(state, meeting))
            .probe(format!("meeting{n}"))
            .on_click(act(store, Action::OpenMeeting(meeting.id.clone())))
    });
    let posts = if state.meetings.is_empty() {
        let (title, sentence) = if searching { ("No sessions match that search", "The search reads titles, notes and transcripts.") } else { ("No sessions yet", "Completed meetings with speech will appear here.") };
        kit::empty_state(icons::SAVED, title, sentence)
    } else {
        let columns = (f32::from(body_width(window)) / 300.).floor().clamp(1., 3.) as u16;
        div().grid().grid_cols(columns).gap(px(12.)).children(posts)
    };
    let ask = searching.then(|| {
        let q = query.clone();
        div().mt(px(12.)).child(
            kit::banner(Tone::Info, "Ask AI uses up to eight recent saved meetings. The list below filters titles, notes and transcripts.").title(format!("Ask “{}”", query.trim())).action(
                kit::button("history-ask-query", "Ask AI").primary().disabled(state.busy).on_click(move |_, window, cx| entity.update(cx, |v, cx| ask_history(v, None, q.clone(), window, cx))),
            ),
        )
    });
    let body = div()
        .child(kit::search_field(&ps.history_search).probe("historySearch"))
        .children(ask)
        .children(crate::github::ask_scope_text(&state.workbench).map(|text| div().id("ask-scope").mt(px(12.)).child(kit::help(text))))
        .children(answer(ps, store, None))
        .child(
            div()
                .mt(px(20.))
                .mb(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(kit::section_title(if searching { "Matches" } else { "Saved sessions" }))
                .child(kit::count(state.meetings.len()))
                .child(div().flex_1())
                .child(div().flex().items_center().gap(px(6.)).text_color(t::muted()).child(kit::icon(icons::LOCK, 12.)).child(kit::small("Saved on this PC"))),
        )
        .child(posts);
    let refresh = kit::icon_button("history-refresh", icons::REFRESH, "Refresh").on_click(act(store, Action::SearchMeetings(query)));
    Frame::new(page_header(Page::History).tool(refresh).tool(super::meeting::new_chat_button(view, state, cx)), body)
}

/// The open meeting: title, notes, what can be done with them, its tickets and what was said.
fn post(view: &WorkspaceView, state: &AppState, id: &str, cx: &mut Context<WorkspaceView>) -> Frame {
    let (store, entity, ps) = (&view.store, cx.entity(), &view.page_state);
    let item = state.meetings.iter().chain(&state.recent_meetings).find(|m| m.id == id);
    let export = |copy: bool| act(store, Action::ExportMeeting { id: id.to_string(), copy });
    let notes = fields::textarea_value(&ps.meeting_notes, cx);
    let writing = ps.notes_open || notes.is_empty();

    let leave = move |cx: &mut App| {
        entity.update(cx, |v, cx| {
            v.page_state.selected_meeting = None;
            v.main_scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        })
    };
    let back: kit::Click = if meeting_edited(ps, cx) { kit::confirm("Leave this meeting without saving your changes?", leave) } else { Box::new(move |_, _, cx| leave(cx)) };
    let delete = {
        let (s, id) = (store.clone(), id.to_string());
        kit::confirm("Delete this transcript and its notes from Meeting Copilot?", move |cx| Store::dispatch(&s, Action::DeleteMeeting(id.clone()), cx))
    };
    let header = Header::new(icons::SAVED, ps.meeting_saved.0.clone(), item.map(|m| format_date(m.started_at)).unwrap_or_default())
        .back(kit::icon_button("meeting-back", icons::BACK, "Back to Saved meetings").probe("meetingBack").on_click(back))
        .tool(kit::icon_button("export-meeting", icons::EXPORT, "Export Markdown").on_click(export(false)))
        .tool(kit::icon_button("copy-meeting", icons::COPY, "Copy Markdown").on_click(export(true)))
        .tool(kit::icon_button("copy-meeting-transcript", icons::TRANSCRIPT, "Copy transcript").on_click(act(store, Action::CopyText(ps.meeting_transcript.clone()))))
        .tool(kit::icon_button("delete-meeting", icons::DELETE, "Delete").danger().disabled(state.busy).on_click(delete))
        .tool(super::meeting::new_chat_button(view, state, cx));

    let write = || {
        let e = cx.entity();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            e.update(cx, |v, cx| {
                v.page_state.notes_open = true;
                v.page_state.meeting_notes.update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
            })
        }
    };
    let words = if writing {
        kit::text_area(&ps.meeting_notes, 240.).probe("meetingNotes").into_any_element()
    } else {
        // A press on the words is a press into the field, as it was when they always lay in one.
        div().id("meeting-notes").relative().cursor_text().child(markdown::render_at(&notes, 16., t::text().into())).child(probe("meetingNotes")).on_click(write()).into_any_element()
    };
    let generate: kit::Click = if notes.is_empty() {
        act(store, Action::GenerateNotes(id.to_string()))
    } else {
        let (s, id) = (store.clone(), id.to_string());
        kit::confirm("Replace these notes with a new AI summary?", move |cx| Store::dispatch(&s, Action::GenerateNotes(id.clone()), cx))
    };
    let mut said = chat::paragraphs(&ps.meeting_transcript).into_iter().map(|text| text.to_string());
    let speech = kit::message("meeting-speech", "Meeting audio").picture(kit::avatar("Meeting audio", 40.).icon(icons::AUDIO)).body(said.next().unwrap_or_default());

    let body = div()
        .relative()
        .child(probe("meetingDetail"))
        .child(kit::bare_title(&ps.meeting_title))
        .children(item.map(|meeting| div().mt(px(8.)).flex().gap(px(8.)).children(chips(state, meeting))))
        .children(answer(ps, store, Some(id)))
        .child(kit::divider_with("Notes").mt(px(20.)).mb(px(12.)))
        .child(words)
        .child(
            div()
                .mt(px(16.))
                .flex()
                .gap(px(8.))
                .child(kit::button("generate-notes", "Generate notes").raised().icon(icons::IMPROVE).disabled(state.busy).on_click(generate))
                .when(!writing, |d| d.child(kit::button("edit-notes", "Edit notes").raised().icon(icons::EDIT).on_click(write()))),
        )
        .child(board::create_tickets_row(view, state, id))
        .children(board::tickets_line(view, state, id))
        .child(kit::divider_with("Transcript").mt(px(28.)).mb(px(12.)))
        .child(div().mx(-t::PAGE_PAD).flex().flex_col().gap(px(8.)).child(speech).children(said.enumerate().map(|(n, text)| kit::message_more(("meeting-speech", n), None).child(text))));
    Frame::new(header, body)
}
