//! Saved meetings: the list as posts, and one meeting as a page to read and change. A question
//! about them is written at the foot, and its answer stands at the top.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{PageState, act, card, format_date, recap, filters};
use crate::controller::{Action, Store};
use crate::model::{AppState, MeetingItem, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, icons};
use crate::ui::probe::probe;
use crate::ui::shell::{Frame, Header, body_width, page_header};
use crate::ui::workspace::WorkspaceView;
use crate::ui::{fields, markdown};
use crate::workbench::ArchiveSource;
use super::scope;

/// What stands for the answer until it is there.
const THINKING: &str = "Thinking…";

/// `askHistory(id, filter, prompt)`: the prompt defaults to the question, then the search text.
pub fn ask_history(v: &mut WorkspaceView, id: Option<String>, prompt: String, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    if id != v.page_state.selected_meeting || v.page_state.saved_answers_open
        || v.store.read(cx).state.page != Page::History || v.store.read(cx).state.access.locked() { return; }
    let source = match &id {
        Some(meeting) => ArchiveSource::One(meeting.clone()),
        None => {
            if fields::input_value(&v.page_state.history_search, cx) != v.store.read(cx).state.meeting_search {
                v.store.update(cx, |s, cx| s.notify_user("Wait for search results before asking AI.", false, cx));
                return;
            }
            let source = scope::source(v, cx);
            if matches!(source, ArchiveSource::Unselected) {
                v.store.update(cx, |s, cx| s.notify_user("Choose a meeting source or open one meeting.", false, cx));
                return;
            }
            if v.page_state.history_preview.borrow().as_ref() != Some(&source) {
                v.store.update(cx, |s, cx| s.notify_user("The meeting list changed. Review the results and ask again.", false, cx));
                return;
            }
            source
        }
    };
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
    Store::dispatch(&v.store, Action::AskHistory { source, question: prompt }, cx);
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
    let speakers = v.page_state.selected_meeting.as_ref().map(|id| v.store.read(cx).state.workbench.speakers(id).to_vec()).unwrap_or_default();
    let ps = &mut v.page_state;
    ps.source_state=ps.selected_meeting.as_deref().and_then(|id|v.store.read(cx).services.as_ref()?.history.review(id).ok()).as_ref().map(super::review::evidence::Summary::new).unwrap_or_default();
    if let Some(marks) = v
        .store
        .read(cx)
        .services
        .as_ref()
        .and_then(|s|{
            let id=ps.selected_meeting.as_deref()?;
            s.history.recorded_marks(id).ok()?.or_else(||{
                let bytes=std::fs::read(s.history.time_file(id).ok()?).ok()?;
                serde_json::from_slice(&bytes).ok()
            })
        })
    {
        ps.meeting_transcript = crate::model::timed_transcript(&ps.meeting_transcript, marks.0, &marks.1);
    }
    ps.meeting_saved = meeting_words(ps, cx);
    ps.notes_open = false;
    ps.said = super::Said::new(&ps.meeting_transcript, &speakers);
}

/// Saved meetings was pressed, so the list is wanted. A meeting with changes stays open.
pub fn history_opened(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    v.page_state.saved_answers_open = false;
    if !meeting_edited(&v.page_state, cx) {
        v.page_state.selected_meeting = None;
        cx.notify();
    }
}

fn meeting_words(ps: &PageState, cx: &App) -> (String, String) {
    (fields::input_value(&ps.meeting_title, cx), fields::textarea_value(&ps.meeting_notes, cx))
}

pub fn meeting_edited(ps: &PageState, cx: &App) -> bool {
    ps.selected_meeting.is_some() && meeting_words(ps, cx) != ps.meeting_saved
}

fn minutes(start: i64, end: i64) -> i64 {
    ((end.saturating_sub(start) as f64 / 60_000.).round() as i64).max(1)
}

/// What a meeting has, in chips: its words, how long it was, its tickets.
fn chips(store: &Store, meeting: &MeetingItem) -> Vec<Div> {
    use crate::meetings::Phase::{Failed, Pending};
    let state = &store.state;
    let tickets = state.workbench.meeting_count(&meeting.id);
    let (source, label) = if meeting.has_notes { (icons::FILE_NOTES, "Notes") } else { (icons::TRANSCRIPT, "Transcript") };
    let work = store.recovery.get(&meeting.id);
    let status = if store.pending_auto_notes.contains(&meeting.id) || store.rewriting_notes.as_deref() == Some(&meeting.id) {
        kit::icon_tag(icons::FILE_NOTES, "Writing recap", kit::Tone::Plain)
    } else if store.failed_notes.contains(&meeting.id) {
        kit::icon_tag(icons::WARNING, "Recap failed", kit::Tone::Warn)
    } else if work.is_some_and(|w| w.tickets == Failed) {
        kit::icon_tag(icons::WARNING, "Drafts failed", kit::Tone::Warn)
    } else if work.is_some_and(|w| w.tickets == Pending) {
        kit::icon_tag(icons::BOARD, "Drafts pending", kit::Tone::Plain)
    } else if meeting.has_notes {
        kit::icon_tag(source, "Recap ready", kit::Tone::Good)
    } else {
        kit::icon_tag(source, label, kit::Tone::Plain)
    };
    let mut chips = vec![
        status,
        kit::icon_tag(icons::CLOCK, format!("{} min", minutes(meeting.started_at, meeting.ended_at)), kit::Tone::Plain),
    ];
    if tickets > 0 {
        chips.push(kit::chip(if tickets == 1 { "1 ticket".to_string() } else { format!("{tickets} tickets") }));
    }
    chips
}

/// Saved meetings, or the one that is open.
pub fn history(view: &WorkspaceView, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let open = view.page_state.selected_meeting.clone();
    if open.is_some() || view.page_state.saved_answers_open { view.page_state.history_preview.take(); }
    if open.is_none() && view.page_state.saved_answers_open {
        return saved_answers(view, state, cx);
    }
    let frame = match &open {
        Some(id) => post(view, state, id, window, cx),
        None => list(view, state, window, cx),
    };
    frame.foot(foot(view, state, open, cx).map(super::over))
}

/// What a question is asked about, in the field it is written in. Nothing when there is nothing
/// to ask: the same meetings are sent as in `Store::ask_history`.
pub(super) fn ask_name(view: &WorkspaceView, _state: &AppState, cx: &App) -> Option<String> {
    if view.page_state.selected_meeting.is_some() {
        return Some("Ask about this meeting".into());
    }
    let ArchiveSource::Group { ids, .. } = scope::source(view, cx) else { return None };
    let count = view.page_state.filters.visible(view.store.read(cx)).count();
    match ids.len() {
        0 => None,
        1 if count == 1 => Some("Ask this meeting".into()),
        n if n == count => Some(format!("Ask these {n} meetings")),
        1 => Some("Ask about the marked meeting".into()),
        n => Some(format!("Ask about the {n} marked meetings")),
    }
}

/// The question, and above it what is not saved.
fn foot(view: &WorkspaceView, state: &AppState, open: Option<String>, cx: &mut Context<WorkspaceView>) -> Option<Div> {
    let (entity, ps) = (cx.entity(), &view.page_state);
    let search = fields::input_value(&ps.history_search, cx);
    let searching = open.is_none() && !search.trim().is_empty();
    let name = ask_name(view, state, cx)?;
    let unsaved = open.clone().filter(|_| meeting_edited(ps, cx)).map(|id| {
        let (e, s) = (entity.clone(), view.store.clone());
        let (title, notes) = meeting_words(ps, cx);
        kit::unsaved_bar("This meeting has unsaved changes.")
            .h(t::COMPOSER)
            .child(kit::button("reset-meeting", "Reset").link().probe("resetMeeting").on_click(move |_, window, cx| {
                e.update(cx, |v, cx| {
                    let ps = &mut v.page_state;
                    let (title, notes) = ps.meeting_saved.clone();
                    ps.notes_open = false;
                    ps.meeting_title.update(cx, |i, cx| i.set_value(title, window, cx));
                    ps.meeting_notes.update(cx, |i, cx| i.set_value(notes, window, cx));
                    recap::updated(ps, window, cx);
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
    // With a search its words are the question, until another one is written.
    let ready = searching || !fields::input_value(&ps.history_question, cx).trim().is_empty();
    let ask = kit::button("ask-history", "Ask");
    let ask = if ready { ask.primary() } else { ask.raised() };
    let ask = ask
        .disabled(state.busy)
        .probe("askHistory")
        .on_click(move |_, window, cx| entity.update(cx, |v, cx| ask_history(v, open.clone(), String::new(), window, cx)));
    let field = div().flex_1().min_w_0().pl(px(4.)).relative().child(kit::named_field(&ps.history_question, name, cx)).child(probe("historyQuestion"));
    Some(div().flex().flex_col().gap(t::FLOAT).children(unsaved).child(kit::composer().child(field).child(ask)))
}

/// The question that was asked here and its answer, as messages.
fn answer(ps: &PageState, store: &Entity<Store>, open: Option<&str>) -> Option<Div> {
    let text = ps.history_answer.clone()?;
    let asked = ps.history_asked.as_ref();
    if asked.is_some_and(|(id, _)| id.as_deref() != open) {
        return None;
    }
    let reply = kit::message("history-answer", "Commit Bird").picture(kit::AppPicture);
    let reply = if text == THINKING {
        reply.body(div().flex().items_center().gap(px(8.)).text_color(t::help()).child(kit::spinner(16.)).child(THINKING))
    } else {
        let copy = kit::button("copy-history-answer", "Copy response").quiet().icon(icons::COPY).on_click(act(store, Action::CopyText(text.clone())));
        reply.body(markdown::render_at(&text, 16., t::text().into(), "history-answer-", &|code| act(store, Action::CopyText(code)))).body(div().ml(px(-8.)).pb(px(4.)).flex().child(copy))
    };
    let question = asked.map(|(_, question)| kit::message("history-asked", "You").picture(kit::avatar("You", 40.).icon(icons::PERSON)).body(question.clone()));
    Some(div().relative().mt(px(16.)).mx(-t::PAGE_PAD).flex().flex_col().gap(px(8.)).children(question).child(reply).child(probe("historyAnswer")))
}

fn list(view: &WorkspaceView, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let (store, ps) = (&view.store, &view.page_state);
    let query = fields::input_value(&ps.history_search, cx);
    let searching = !query.trim().is_empty();
    const GAP: Pixels = px(12.);
    let columns = (f32::from(body_width(window)) / 300.).floor().clamp(1., 3.);
    let width = (body_width(window) - GAP * (columns - 1.)) / columns;
    let visible = ps.filters.visible(store.read(cx)).collect::<Vec<_>>();
    let source = scope::source(view, cx);
    ps.history_preview.replace(Some(source.clone()));
    let marked: &[String] = match &source {
        ArchiveSource::Group { ids, .. } if state.workbench.needs_archive_choice() || ids.len() < visible.len() => ids,
        _ => &[],
    };
    let posts = visible.iter().copied().enumerate().map(|(n, meeting)| {
        let mut tags = chips(store.read(cx), meeting);
        if marked.contains(&meeting.id) {
            tags.push(kit::chip("Included in Ask AI"));
        }
        card::card(SharedString::from(format!("meeting-{}", meeting.id)), width, meeting.name())
            .about(meeting.line.clone())
            .date(format_date(meeting.started_at))
            .beside(columns > 1.)
            .chips(tags)
            .probe(format!("meeting{n}"))
            .on_click(act(store, Action::OpenMeeting(meeting.id.clone())))
    });
    let posts = if visible.is_empty() {
        if ps.filters.active() {
            kit::empty_state(icons::FILTER, "No matches", "Change your filters or clear them to see all meetings.")
        } else if searching {
            kit::empty_state(icons::SEARCH, "No matching meetings", "Try a different title or a phrase from the notes or transcript.")
        } else {
            let open = kit::button("history-meeting", "Open Meeting").icon(icons::MEETING).primary()
                .probe("historyOpenMeeting").on_click(view.act(Action::OpenPage(Page::Meeting)));
            kit::empty_page(icons::SAVED, "Your meeting history", "Meetings with recorded speech appear here when they end.", vec![open])
        }
    } else if ps.filters.open {
        filters::actions(&visible, marked, store, cx)
    } else {
        div().grid().grid_cols(columns as u16).gap(GAP).children(posts)
    };
    let body = div()
        .when(!searching && state.meetings.is_empty(), |d| d.flex().flex_col().min_h(crate::ui::shell::body_height(window, state)))
        .child(kit::search_field(&ps.history_search).probe("historySearch"))
        .when(ps.history_search.read(cx).focus_handle(cx).is_focused(window), |d| d.child(probe("historySearchFocused")))
        .child(filters::bar(view, cx))
        .children(scope::picker(ps, state, &source, cx))
        .children(answer(ps, store, None))
        .child(
            div()
                .mt(px(20.))
                .mb(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(kit::section_title(if ps.filters.open {
                    "Meetings with open actions"
                } else if searching || ps.filters.active() {
                    "Matches"
                } else {
                    "All meetings"
                }))
                .child(kit::count(visible.len()))
                .child(div().flex_1())
                .child(kit::button("import-transcript", "Import a transcript").quiet().icon(icons::FILE_NOTES).tip(kit::Tip::new("Import a transcript").line("From Teams, Zoom or Google Meet: .vtt, .srt, .txt or .docx")).probe("importTranscript").on_click(act(store, Action::ImportTranscript)))
                .child(div().flex().items_center().gap(px(6.)).text_color(t::muted()).child(kit::icon(icons::LOCK, 12.)).child(kit::small("Saved on this device"))),
        )
        .child(posts);
    let refresh = kit::icon_button("history-refresh", icons::REFRESH, "Refresh").on_click(act(store, Action::SearchMeetings(query)));
    let saved = kit::button("saved-answers", "Saved answers").quiet().icon(icons::SAVED)
        .probe("openSavedAnswers").on_click(toggle_answers(cx));
    Frame::new(page_header(Page::History).tool(saved).tool(refresh).tool(super::meeting::new_chat_button(state, cx)), body)
}

fn toggle_answers(cx: &Context<WorkspaceView>) -> kit::Click {
    let entity = cx.entity();
    Box::new(move |_, _, cx| entity.update(cx, |v, cx| {
        v.page_state.saved_answers_open = !v.page_state.saved_answers_open;
        v.page_state.expanded_answer = None;
        v.main_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }))
}

/// Local bookmarks stay separate from recorded meetings and the archive prompt.
fn saved_answers(view: &WorkspaceView, state: &AppState, cx: &Context<WorkspaceView>) -> Frame {
    let header = Header::new(icons::SAVED, "Saved answers", "Saved on this device")
        .back(kit::icon_button("answers-back", icons::BACK, "Back to Saved meetings")
            .probe("answersBack").on_click(toggle_answers(cx)));
    let answers = match &state.saved_answers {
        Err(error) => return Frame::new(header, kit::empty_state(icons::WARNING, "Could not open saved answers", error.clone())),
        Ok(answers) if answers.items().is_empty() => return Frame::new(header, kit::empty_state(
            icons::SAVED, "No saved answers yet", "Choose Save below a Commit Bird answer in Meeting to keep it here.")),
        Ok(answers) => answers.items(),
    };
    let rows = answers.iter().enumerate().map(|(index, answer)| {
        let expanded = view.page_state.expanded_answer.as_ref() == Some(&answer.id);
        let (id, entity) = (answer.id.clone(), cx.entity());
        let expand = kit::button(("read-answer", index), if expanded { "Collapse" } else { "Read" })
            .quiet().icon(if expanded { icons::UP } else { icons::DOWN }).probe(format!("readAnswer{index}"))
            .on_click(move |_, _, cx| entity.update(cx, |v, cx| {
                v.page_state.expanded_answer = (!expanded).then(|| id.clone());
                cx.notify();
            }));
        let copy = kit::icon_button(("copy-saved", index), icons::COPY, "Copy answer")
            .probe(format!("copySaved{index}")).on_click(view.act(Action::CopyText(answer.text.clone())));
        let (id, store) = (answer.id.clone(), view.store.clone());
        let remove = kit::icon_button(("remove-saved", index), icons::DELETE, "Remove from saved answers")
            .probe(format!("removeSaved{index}")).on_click(kit::confirm("Remove this answer from Saved answers?", move |cx| {
                Store::dispatch(&store, Action::RemoveSavedAnswer(id.clone()), cx)
            }));
        let content = if expanded {
            markdown::render_at(&answer.text, 16., t::text().into(), &format!("saved-{}-", answer.id), &|code| view.act(Action::CopyText(code)))
        } else {
            let mut preview: String = answer.text.chars().take(180).collect();
            if preview.len() < answer.text.len() { preview.push('…'); }
            div().type_body().text_color(t::text()).child(preview.split_whitespace().collect::<Vec<_>>().join(" "))
        };
        div().id(SharedString::from(format!("saved-answer-{}", answer.id))).w_full()
            .border_b_1().border_color(t::divider()).pt(px(12.)).pb(px(20.))
            .child(div().flex().items_center().gap(px(8.)).mb(px(8.))
                .child(img(crate::assets::brand_bird()).size(px(22.)))
                .child(div().type_label().text_color(t::brand()).child("Commit Bird"))
                .child(kit::small(format_date(answer.saved_at))).child(div().flex_1())
                .child(expand).child(copy).child(remove))
            .child(content)
    });
    Frame::new(header, div().children(rows))
}

/// The open meeting: title, notes, what can be done with them, its tickets and what was said.
fn post(view: &WorkspaceView, state: &AppState, id: &str, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let (store, entity, ps) = (&view.store, cx.entity(), &view.page_state);
    // A link may open an older meeting outside the current search results.
    let times = ps.meeting_times.or_else(|| {
        state.meetings.iter().find(|m| m.id == id).map(|m| (m.started_at, m.ended_at))
    });
    let export = |copy: bool| act(store, Action::ExportMeeting { id: id.to_string(), copy });
    let notes = fields::textarea_value(&ps.meeting_notes, cx);
    let writing = ps.notes_open && !ps.recap.transcript;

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
        kit::confirm("Delete this transcript and its notes from Commit Bird?", move |cx| Store::dispatch(&s, Action::DeleteMeeting(id.clone()), cx))
    };
    let transcript = ps.meeting_transcript.clone();
    let (for_copy, for_chat) = (store.clone(), cx.entity());
    let delete = std::rc::Rc::new(delete);
    let busy = state.busy;
    let edit = cx.entity();
    let ai_tickets = std::rc::Rc::new(super::tickets::ask(view, &state.workbench, id, None, cx));
    let blocked = state.focus_active() || state.workbench.working.is_some();
    let header = Header::new(icons::SAVED, Page::History.title(), "Recap")
        .back(kit::icon_button("meeting-back", icons::BACK, "Back to Saved meetings").probe("meetingBack").on_click(back))
        .tool(recap::transcript_button(view, cx))
        .tool(kit::button("edit-notes", if writing { "Preview" } else { "Edit notes" }).quiet().icon(icons::EDIT).probe("editNotes")
            .on_click(move |_, window, cx| edit.update(cx, |v, cx| {
                if writing {
                    v.page_state.notes_open = false;
                    recap::updated(&mut v.page_state, window, cx);
                } else {
                    recap::show_editor(&mut v.page_state);
                    v.page_state.meeting_notes.update(cx, |f, cx| f.focus(window, cx));
                }
                v.main_scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            })))
        .tool(super::review::button(cx.entity(),Some(id.to_string())))
        .tool(kit::icon_button("export-meeting", icons::EXPORT, "Export Markdown").on_click(export(false)))
        .tool(kit::icon_button("copy-meeting", icons::COPY, "Copy Markdown").on_click(export(true)))
        .tool(kit::icon_button("meeting-more", icons::MORE, "More").probe("meetingMore").menu(move |_, _| {
            let (store, transcript, chat, delete) = (for_copy.clone(), transcript.clone(), for_chat.clone(), delete.clone());
            let create = ai_tickets.clone();
            vec![
                kit::menu_row("Create tickets with AI").icon(icons::BOARD).disabled(blocked).probe("aiMeetingTickets")
                    .on_pick(move |window, cx| create(&ClickEvent::default(), window, cx)).into(),
                kit::menu_row("Copy transcript").icon(icons::TRANSCRIPT).probe("copyMeetingTranscript").on_pick(move |_, cx| Store::dispatch(&store, Action::CopyText(transcript.clone()), cx)).into(),
                kit::menu_row("New chat").icon(icons::NEW_CHAT).disabled(busy).on_pick(move |window, cx| super::meeting::new_chat(&chat, window, cx)).into(),
                kit::menu_separator(),
                kit::menu_row("Delete meeting").icon(icons::DELETE).danger().disabled(busy).probe("deleteMeeting").on_pick(move |window, cx| delete(&ClickEvent::default(), window, cx)).into(),
            ]
        }));

    let speakers = state.workbench.speakers(id);
    let saved = if meeting_edited(ps, cx) { kit::small("Unsaved changes") } else {
        div().flex().items_center().gap(px(6.)).type_small().text_color(t::green_text())
            .child(kit::icon(icons::DONE, 15.)).child("Saved on this device")
    };
    let mut body = div().relative().child(probe("meetingDetail"))
            .when(times.is_some(), |d| d.child(probe("meetingTime")))
        .child(div().flex().items_center().gap(px(10.))
            .child(div().flex_1().min_w_0().child(kit::bare_title(&ps.meeting_title))).child(saved))
        .child(div().mt(px(6.)).flex().flex_wrap().items_center().gap(px(10.))
            .children(times.map(|(start, end)| kit::small(format!("{}  ·  {} min", format_date(start), minutes(start, end)))))
            .children(filters::project(store,id,cx))
            .children(speakers.iter().take(3).map(|s| kit::avatar(s.name.clone(), 22.)))
            .when(!speakers.is_empty(), |d| d.child(kit::small(if speakers.len() == 1 { "1 speaker".into() } else { format!("{} speakers", speakers.len()) }))))
        .children(answer(ps, store, Some(id)));
    if !writing {
        body = body.child(recap::body(view, state, id, &notes, window, cx));
        return Frame::new(header, body);
    }
    let generate: kit::Click = if notes.is_empty() {
        act(store, Action::GenerateNotes(id.to_string()))
    } else {
        let (s, id) = (store.clone(), id.to_string());
        kit::confirm("Replace these notes with a new AI summary?", move |cx| Store::dispatch(&s, Action::GenerateNotes(id.clone()), cx))
    };
    // With notes there the first thing to do is to change them. A new summary takes their place.
    let summary = kit::button("generate-notes", if notes.is_empty() { "Generate notes" } else { "Rewrite notes" })
        .icon(icons::IMPROVE).disabled(state.busy)
        .blocked((notes != ps.meeting_saved.1).then_some("Save or reset your notes before generating a summary."))
        .on_click(generate);
    let summary = if notes.is_empty() { summary.raised() } else { summary.quiet() };
    body = body.child(kit::divider_with("Notes").mt(px(20.)).mb(px(12.)))
        .child(kit::grow_area(&ps.meeting_notes, "meetingNotes", window, cx))
        .child(div().mt(px(16.)).flex().gap(px(8.)).child(summary));
    Frame::new(header, body)
}
