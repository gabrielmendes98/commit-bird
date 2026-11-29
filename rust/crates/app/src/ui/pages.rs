//! History, Context library and Modes pages (`src/application/workflows.js`).
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::{AppState, ModeInfo, Page};
use crate::theme as t;
use crate::ui::board;
use crate::ui::fields;
use crate::ui::kit;
use crate::ui::workspace::WorkspaceView;

pub struct PageState {
    pub history_search: Entity<InputState>,
    pub history_question: Entity<InputState>,
    pub meeting_title: Entity<InputState>,
    pub meeting_notes: Entity<TextareaState>,
    pub selected_meeting: Option<String>,
    pub meeting_transcript: String,
    pub history_answer: Option<String>,
    pub context_text: Entity<TextareaState>,
    pub mode_name: Entity<InputState>,
    pub mode_instructions: Entity<TextareaState>,
    pub previewing_mode: Option<String>,
    pub editing_mode: Option<Option<String>>,
    /// "Use all documents in the context library".
    pub mode_all_refs: bool,
    /// `<details id="history-question-panel">`.
    pub question_panel_open: bool,
    pub mode_refs: Vec<String>,
    /// `markModeEdited`: the template was changed, so "Use this mode" is hidden.
    pub mode_edited: bool,
    pub mode_import_status: String,
    /// Library document ids before "Add reference files" in the mode editor.
    pub mode_import_from: Option<Vec<String>>,
    pub search_generation: u64,
    pub transcript_scroll: ScrollHandle,
    pub meeting_transcript_scroll: ScrollHandle,
    pub conversation_scroll: ScrollHandle,
}

impl PageState {
    pub fn new(state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        Self {
            history_search: fields::new_input("", "Ask or search anything", false, window, cx),
            history_question: fields::new_input("", "Which decisions are still open?", false, window, cx),
            meeting_title: fields::new_input("", "", false, window, cx),
            meeting_notes: fields::new_textarea("", "", window, cx),
            selected_meeting: None,
            meeting_transcript: String::new(),
            history_answer: None,
            context_text: fields::new_textarea(&state.context_text, "What should your copilot know?", window, cx),
            mode_name: fields::new_input("", "", false, window, cx),
            mode_instructions: fields::new_textarea("", "", window, cx),
            previewing_mode: None,
            editing_mode: None,
            mode_all_refs: true,
            question_panel_open: false,
            mode_refs: Vec::new(),
            mode_edited: false,
            mode_import_status: String::new(),
            mode_import_from: None,
            search_generation: 0,
            transcript_scroll: ScrollHandle::new(),
            meeting_transcript_scroll: ScrollHandle::new(),
            conversation_scroll: ScrollHandle::new(),
        }
    }
}

fn act(store: &Entity<Store>, action: Action) -> kit::Click {
    let store = store.clone();
    Box::new(move |_, _, cx| Store::dispatch(&store, action.clone(), cx))
}

/// `new Date(ms).toLocaleString()` in en-US, e.g. `11/27/2026, 10:00:00 AM`.
fn format_date(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|d| d.with_timezone(&chrono::Local).format("%-m/%-d/%Y, %-I:%M:%S %p").to_string())
        .unwrap_or_default()
}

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

pub fn history_page(view: &mut WorkspaceView, state: &AppState, transcript_max: f32, cx: &mut Context<WorkspaceView>) -> Div {
    let store = view.store.clone();
    let entity = cx.entity();
    let ps = &view.page_state;
    let query = fields::input_value(&ps.history_search, cx);
    let new_chat = kit::shortcut_label(&state.setting("CLEAR_CHAT_HOTKEY"));
    let list: Vec<AnyElement> = if state.meetings.is_empty() {
        vec![div()
            .flex()
            .items_center()
            .justify_center()
            .min_h(px(220.))
            .p(px(30.))
            .text_size(px(12.))
            .text_color(rgb(0x8b7b6e))
            .child(if query.trim().is_empty() { "No sessions yet. Completed meetings with speech will appear here." } else { "No sessions match that search." })
            .into_any_element()]
    } else {
        state
            .meetings
            .iter()
            .map(|m| {
                let id = m.id.clone();
                let s = store.clone();
                let minutes = (((m.ended_at - m.started_at) as f64 / 60_000.).round() as i64).max(1);
                div()
                    .id(SharedString::from(format!("meeting-{}", m.id)))
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .pl(px(12.))
                    .pr(px(40.))
                    .py(px(16.))
                    .border_b_1()
                    .border_color(rgb(0x3a332d))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|st| st.bg(rgb(0x302a25)))
                    .on_click(move |_, _, cx| Store::dispatch(&s, Action::OpenMeeting(id.clone()), cx))
                    .child(div().text_size(px(14.)).font_weight(FontWeight(550.)).child(m.title.clone()))
                    .child(div().text_size(px(11.)).text_color(rgb(0x938477)).child(format!("{}{}", format_date(m.started_at), if m.has_notes { " · Notes" } else { " · Transcript" })))
                    .child(div().absolute().right(px(10.)).top(px(20.)).text_size(px(10.)).text_color(rgb(0x9b8d80)).child(format!("{minutes} min")))
                    .into_any_element()
            })
            .collect()
    };
    let browser = div()
        .border_1()
        .border_color(rgb(0x3b3734))
        .rounded(px(15.))
        .overflow_hidden()
        .bg(rgb(0x211f1e))
        .mb(px(20.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .bg(rgb(0x2c2927))
                .border_b_1()
                .border_color(t::line())
                .child(
                    div()
                        .id("history-back")
                        .size(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.))
                        .bg(rgb(0x393431))
                        .text_color(rgb(0xd2c7be))
                        .text_size(px(21.))
                        .cursor_pointer()
                        .on_click({
                            let s = store.clone();
                            move |_, _, cx| Store::dispatch(&s, Action::OpenPage(Page::Meeting), cx)
                        })
                        .child("←"),
                )
                .child(div().flex_1().h(px(48.)).flex().items_center().child(gpui_kit::component::input::Input::new(&ps.history_search).appearance(false).px(px(0.)).py(px(0.)).text_size(px(18.)).line_height(px(28.)).h(px(40.))))
                .child(
                    div()
                        .id("history-search-icon")
                        .size(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(21.))
                        .text_color(rgb(0xd2c7be))
                        .when_some(state.meetings.first().map(|m| m.id.clone()), |d, id| {
                            let s = store.clone();
                            d.cursor_pointer().on_click(move |_, _, cx| Store::dispatch(&s, Action::OpenMeeting(id.clone()), cx))
                        })
                        .when(state.meetings.is_empty(), |d| d.opacity(0.45))
                        .child("⌕"),
                ),
        )
        .when(!query.trim().is_empty(), |d| {
            let e_ask = entity.clone();
            let q = query.clone();
            d.child(
                div()
                    .id("history-ask-query")
                    .m(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .p(px(16.))
                    .border_1()
                    .border_color(rgb(0x49413a))
                    .rounded(px(11.))
                    .bg(rgb(0x36312c))
                    .text_color(rgb(0xeae1d9))
                    .when(state.busy, |d| d.opacity(0.45))
                    .when(!state.busy, |d| {
                        d.cursor_pointer().on_click({
                            let e = e_ask.clone();
                            let q = q.clone();
                            move |_, window, cx| e.update(cx, |v, cx| ask_history(v, None, q.clone(), window, cx))
                        })
                    })
                    .child(div().size(px(38.)).flex().items_center().justify_center().rounded(px(10.)).bg(rgb(0x474037)).text_size(px(22.)).child("✧"))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::MEDIUM).child(format!("Ask “{}”", query.trim())))
                    .child(div().ml_auto().child(kit::kbd("Ask AI", false))),
            )
            .child(div().mx(px(20.)).my(px(10.)).text_size(px(11.)).line_height(relative(1.7)).text_color(rgb(0x9c8e82)).child("Ask AI uses up to eight recent saved meetings. Search below filters titles, notes, and transcripts."))
        })
        .when_some(ps.history_answer.clone(), |d, answer| {
            d.child(div().mx(px(16.)).my(px(12.)).p(px(20.)).border_1().border_color(t::line()).rounded(px(10.)).bg(rgb(0x302a26)).text_size(px(13.)).line_height(relative(1.75)).child(answer))
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(20.))
                .pt(px(22.))
                .pb(px(10.))
                .child(div().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(rgb(0x998e85)).child("SAVED SESSIONS"))
                .child(kit::text_button("history-refresh", "↻", None, false, act(&store, Action::SearchMeetings(query.clone())))),
        )
        .child(div().mx(px(18.)).min_h(px(230.)).flex().flex_col().children(list))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(20.))
                .py(px(12.))
                .border_t_1()
                .border_color(rgb(0x3b332b))
                .bg(rgb(0x29231e))
                .text_size(px(10.))
                .text_color(rgb(0x998676))
                .child("Saved on this PC")
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(kit::text_button("history-new-chat", "New chat", None, state.busy, {
                            let e = entity.clone();
                            Box::new(move |_, window, cx| {
                                e.update(cx, |v, cx| {
                                    Store::dispatch(&v.store, Action::NewChat, cx);
                                    Store::dispatch(&v.store, Action::OpenPage(Page::Meeting), cx);
                                    v.question.update(cx, |q, cx| q.focus(window, cx));
                                })
                            })
                        }))
                        .child(div().ml(px(6.)).px(px(5.)).py(px(3.)).rounded(px(5.)).bg(rgb(0x453a31)).child(kit::kbd(new_chat, false))),
                ),
        );

    let detail = ps.selected_meeting.clone().map(|id| {
        kit::settings_card()
            .child(kit::field("Title", fields::input_el(&ps.meeting_title)).mb(px(17.)))
            .child(kit::field("Notes", fields::textarea_el(&ps.meeting_notes, 200.)))
            .child(
                div()
                    .mt(px(12.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.))
                    .child(kit::primary_button("save-meeting", "Save changes", None, state.busy, {
                        let s = store.clone();
                        let id = id.clone();
                        let title = ps.meeting_title.clone();
                        let notes = ps.meeting_notes.clone();
                        Box::new(move |_, _, cx| {
                            let title = title.read(cx).value().to_string();
                            let notes = notes.read(cx).value().to_string();
                            Store::dispatch(&s, Action::SaveMeeting { id: id.clone(), title, notes }, cx)
                        })
                    }))
                    .child(kit::secondary_button("generate-notes", "Generate notes", None, state.busy, {
                        let s = store.clone();
                        let id = id.clone();
                        if fields::textarea_value(&ps.meeting_notes, cx).is_empty() {
                            act(&store, Action::GenerateNotes(id))
                        } else {
                            kit::confirm("Replace these notes with a new AI summary?", move |cx| Store::dispatch(&s, Action::GenerateNotes(id.clone()), cx))
                        }
                    }))
                    .child(kit::text_button("export-meeting", "Export Markdown", None, false, act(&store, Action::ExportMeeting { id: id.clone(), copy: false })))
                    .child(kit::text_button("copy-meeting", "Copy Markdown", None, false, act(&store, Action::ExportMeeting { id: id.clone(), copy: true })))
                    .child(kit::text_button("copy-meeting-transcript", "Copy transcript", None, false, act(&store, Action::CopyText(ps.meeting_transcript.clone()))))
                    .child(kit::text_button("ask-this-meeting", "Ask about this meeting", None, state.busy, {
                        let e = entity.clone();
                        let id = id.clone();
                        Box::new(move |_, window, cx| e.update(cx, |v, cx| ask_history(v, Some(id.clone()), String::new(), window, cx)))
                    }))
                    .child(kit::text_button("delete-meeting", "Delete", None, state.busy, {
                        let s = store.clone();
                        let id = id.clone();
                        kit::confirm("Delete this transcript and its notes from Meeting Copilot?", move |cx| Store::dispatch(&s, Action::DeleteMeeting(id.clone()), cx))
                    })),
            )
            .child(board::create_tickets_row(view, state, &id))
            .children(board::tickets_line(view, state, &id))
            .child(kit::h2("Transcript").mt(px(18.)))
            .child(
                div()
                    .id("meeting-transcript")
                    .mt(px(10.))
                    .p(px(20.))
                    .min_h(px(108.))
                    .max_h(px(transcript_max))
                    .overflow_y_scroll()
                    .track_scroll(&ps.meeting_transcript_scroll)
                    .text_size(px(14.))
                    .line_height(relative(1.75))
                    .child(ps.meeting_transcript.clone()),
            )
    });

    let ask_scope = crate::github::ask_scope_text(&state.workbench);
    let panel_open = ps.question_panel_open;
    let e_panel = cx.entity();
    div()
        .child(browser)
        .children(ask_scope.map(|text| div().id("ask-scope").mb(px(16.)).text_size(px(11.)).line_height(relative(1.5)).text_color(t::muted()).child(text)))
        .child(
            div()
                .mb(px(22.))
                .child(
                    div()
                        .id("history-question-panel")
                        .my(px(12.))
                        .flex()
                        .gap(px(6.))
                        .text_size(px(11.))
                        .text_color(rgb(0xb3a090))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            e_panel.update(cx, |v, cx| {
                                v.page_state.question_panel_open = !v.page_state.question_panel_open;
                                cx.notify()
                            })
                        })
                        .child(if panel_open { "▾" } else { "▸" })
                        .child("Ask a specific question or ask about a selected meeting"),
                )
                .when(panel_open, |d| d.child(
                    kit::settings_card().mt(px(14.)).child(kit::field(
                        "Your question",
                        div().flex().items_center().gap(px(10.)).child(fields::input_el(&ps.history_question).flex_1()).child(kit::secondary_button("submit-history-question", "Ask matches", None, state.busy, {
                            let e = entity.clone();
                            Box::new(move |_, window, cx| e.update(cx, |v, cx| ask_history(v, None, String::new(), window, cx)))
                        })),
                    )),
                )),
        )
        .children(detail)
}

pub fn context_page(view: &mut WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Div {
    let store = view.store.clone();
    let ps = &view.page_state;
    let text = fields::textarea_value(&ps.context_text, cx);
    let dirty = text != state.context_text;
    let hint = if dirty {
        "Unsaved changes. Save to use this text with your documents."
    } else if !state.context_text.trim().is_empty() {
        "Saved text is included with your documents."
    } else {
        "Save text to include it with your documents."
    };
    let files: Vec<AnyElement> = state
        .context_files
        .iter()
        .map(|f| {
            let ext = f.name.rsplit('.').next().unwrap_or("").to_uppercase();
            let meta = f.error.clone().unwrap_or_else(|| {
                let size = if f.size < 1024 { format!("{} B", f.size) } else { format!("{} KB", f.size.div_ceil(1024)) };
                let date = chrono::DateTime::parse_from_rfc3339(&f.added_at).map(|d| d.with_timezone(&chrono::Local).format("%-m/%-d/%Y").to_string()).unwrap_or_default();
                format!("{size} · Added {date}")
            });
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .bg(t::file_row())
                .border_1()
                .border_color(t::line())
                .rounded(px(10.))
                .p(px(15.))
                .mb(px(9.))
                .child(div().bg(t::file_icon_bg()).text_color(t::file_icon_text()).rounded(px(7.)).p(px(10.)).text_size(px(10.)).child(ext))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(12.)).font_weight(FontWeight(550.)).child(f.name.clone()))
                        .child(div().mt(px(5.)).text_size(px(11.)).text_color(if f.error.is_some() { t::file_error() } else { t::muted() }).child(meta)),
                )
                .child(div().text_size(px(10.)).border_1().border_color(t::badge_border()).bg(t::badge_bg()).text_color(t::badge_text()).rounded(px(6.)).px(px(8.)).py(px(5.)).child(if f.available { "Ready" } else { "Not included" }))
                .child(kit::text_button(SharedString::from(format!("remove-{}", f.id)), "Remove", None, false, act(&store, Action::RemoveContext(f.id.clone()))).text_size(px(11.)))
                .into_any_element()
        })
        .collect();
    div()
        .child(
            div()
                .mb(px(30.))
                .flex()
                .items_center()
                .justify_between()
                .child(div().child(kit::h1("Context library")).child(kit::subtitle("Give your copilot the bigger picture.")))
                .child(kit::primary_button("add-context", "＋ Add files", None, state.busy, act(&store, Action::AddContext))),
        )
        .child(
            div()
                .border_1()
                .border_color(t::line())
                .bg(rgb(0x2f2d2b))
                .rounded(px(9.))
                .px(px(15.))
                .py(px(12.))
                .mb(px(20.))
                .text_size(px(12.))
                .line_height(relative(1.65))
                .text_color(t::muted())
                .child(div().font_weight(FontWeight::BOLD).child("Your references, working together"))
                .child("Ready documents and saved text provide background for live AI requests. Edit a custom mode to select which documents it uses."),
        )
        .child(
            kit::settings_card()
                .child(kit::settings_heading("Direct context", Some("Paste background information, project details, or meeting preparation notes.")))
                .child(kit::field("Your notes", fields::textarea_el(&ps.context_text, 170.)))
                .child(
                    div()
                        .mt(px(12.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(16.))
                        .child(div().text_size(px(11.)).text_color(t::muted()).child(hint))
                        .child(kit::primary_button("save-context-text", "Save text", None, !dirty, act(&store, Action::SaveContextText(text.clone())))),
                ),
        )
        .child(kit::settings_heading(
            "Documents",
            Some("PDF, DOCX, PowerPoint (.pptx), text, Markdown, CSV, JSON, and source code · 20 MB per file · 120,000 characters across all context. Readable text is saved locally at import. Remove and re-add a document to update it. PowerPoint imports slide text in presentation order; images and speaker notes are excluded. Scanned PDFs require OCR."),
        ))
        .when(state.context_files.is_empty(), |d| {
            d.child(
                div()
                    .border_1()
                    .border_dashed()
                    .border_color(rgb(0x5b534d))
                    .rounded(px(12.))
                    .px(px(20.))
                    .py(px(32.))
                    .bg(rgb(0x2d2a28))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(div().mb(px(14.)).text_size(px(30.)).text_color(rgb(0xa79c93)).child("▤"))
                    .child(kit::h2("Add your reference documents"))
                    .child(div().my(px(12.)).text_size(px(12.)).line_height(relative(1.7)).text_color(t::muted()).child("Choose multiple files, including different formats, to use together."))
                    .child(kit::secondary_button("add-context-empty", "Choose files", None, state.busy, act(&store, Action::AddContext)))
                    .child(div().mt(px(16.)).text_size(px(11.)).text_color(rgb(0x8d837b)).child("Removing a document leaves the original file intact.")),
            )
        })
        .children(files)
}

pub fn modes_page(view: &mut WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Div {
    let entity = cx.entity();
    let ps = &view.page_state;
    let open_id = ps.previewing_mode.clone();
    let editing = ps.editing_mode.is_some();

    // `renderModes`: optional group label, then "<icon>  <title>  ✓".
    let mut nav: Vec<AnyElement> = Vec::new();
    let mut group: Option<String> = None;
    for mode in &state.modes {
        if mode.group.is_some() && mode.group != group {
            nav.push(div().text_size(px(10.)).text_color(rgb(0x96897e)).px(px(10.)).pt(px(19.)).pb(px(7.)).child(mode.group.clone().unwrap_or_default()).into_any_element());
        }
        let group_end = group.is_some() && mode.group.is_none();
        group = mode.group.clone();
        let icon = mode.icon.clone().unwrap_or_else(|| if mode.built_in { "▤".into() } else { "◈".into() });
        let check = if mode.id == state.selected_mode { "  ✓" } else { "" };
        let previewing = editing && open_id.as_deref() == Some(mode.id.as_str());
        let e = entity.clone();
        let m = mode.clone();
        nav.push(
            div()
                .id(SharedString::from(format!("mode-{}", mode.id)))
                .when(group_end, |d| d.mt(px(12.)))
                .rounded(px(9.))
                .px(px(10.))
                .py(px(12.))
                .text_size(px(12.))
                .line_height(relative(1.5))
                .text_color(if previewing { white().into() } else { rgb(0xbcb1a8) })
                .when(previewing, |d| d.bg(rgb(0x3b3530)))
                .hover(|s| s.bg(rgb(0x3b3530)).text_color(white()))
                .cursor_pointer()
                .on_click(move |_, window, cx| e.update(cx, |v, cx| open_mode_editor(v, Some(&m), window, cx)))
                .child(format!("{icon}  {}{check}", mode.title))
                .into_any_element(),
        );
    }

    let active_title = state.active_mode().map(|m| m.title.clone()).unwrap_or_else(|| "General".into());
    let editor = editing.then(|| {
        let mode = open_id.as_ref().and_then(|id| state.modes.iter().find(|m| &m.id == id)).cloned();
        let custom_id = ps.editing_mode.clone().flatten();
        let title = mode.as_ref().map(|m| m.title.clone()).unwrap_or_else(|| "New mode".into());
        let description = mode.as_ref().and_then(|m| m.description.clone()).unwrap_or_else(|| "Your instructions and reference files, tailored to the conversation.".into());
        let hint = if mode.is_some() && custom_id.is_none() {
            "Use this mode as-is, or save your edited instructions and files as a custom mode."
        } else {
            "Instructions and selected documents guide AI responses while this mode is active."
        };
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .mb(px(18.))
                    .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_size(px(8.)).text_color(rgb(0x948578)).child("CUSTOM INSTRUCTIONS")),
            )
            .child(div().mb(px(13.)).text_size(px(12.)).line_height(relative(1.8)).text_color(rgb(0xb9a99c)).child(description))
            .child(div().mb(px(25.)).text_size(px(12.)).line_height(relative(1.8)).text_color(t::muted()).child(hint))
            .child(kit::field("Mode name", fields::input_el(&ps.mode_name)).mb(px(17.)))
            .child(kit::field("Meeting context", fields::textarea_el(&ps.mode_instructions, 190.)).mb(px(17.)))
            .child(references_fieldset(state, ps, &entity))
    });

    div()
        .child(
            div()
                .mb(px(30.))
                .child(kit::h1("Modes"))
                .child(kit::subtitle("Tailor your copilot with instructions and reference files. Preview a mode, then activate it when you’re ready.")),
        )
        .child(
            div()
                .flex()
                .gap(px(28.))
                .min_h(px(480.))
                .child(
                    div()
                        .w(px(205.))
                        .flex_none()
                        .border_r_1()
                        .border_color(t::line())
                        .pr(px(16.))
                        .child(kit::text_button("create-mode", "＋ New mode", None, false, {
                            let e = entity.clone();
                            Box::new(move |_, window, cx| e.update(cx, |v, cx| open_mode_editor(v, None, window, cx)))
                        }))
                        .child(div().mt(px(18.)).flex().flex_col().gap(px(4.)).children(nav)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .children(editor)
                        .child(
                            div()
                                .border_t_1()
                                .border_color(t::line())
                                .mt(px(26.))
                                .py(px(18.))
                                .text_size(px(12.))
                                .text_color(rgb(0xd1c1b4))
                                .child(format!("Using {active_title}"))
                                .child(div().mt(px(7.)).text_size(px(11.)).text_color(rgb(0x978778)).child("Active modes guide your conversations.")),
                        ),
                ),
        )
}

/// `openModeEditor`: a built-in opens as an editable copy, a custom mode opens for editing,
/// `None` starts a new mode.
pub fn open_mode_editor(v: &mut WorkspaceView, mode: Option<&ModeInfo>, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let custom = mode.filter(|m| !m.built_in);
    let name = match mode {
        Some(m) if custom.is_some() => m.title.clone(),
        Some(m) => format!("{} copy", m.title.chars().take(55).collect::<String>()),
        None => String::new(),
    };
    let instructions = mode.map(|m| m.instructions.clone()).unwrap_or_default();
    let ps = &mut v.page_state;
    ps.mode_edited = false;
    ps.mode_import_status.clear();
    ps.mode_import_from = None;
    ps.previewing_mode = mode.map(|m| m.id.clone());
    ps.editing_mode = Some(custom.map(|m| m.id.clone()));
    ps.mode_all_refs = custom.is_some_and(|m| m.reference_ids.is_none());
    ps.mode_refs = custom.and_then(|m| m.reference_ids.clone()).unwrap_or_default();
    ps.mode_name.update(cx, |i, cx| i.set_value(name, window, cx));
    ps.mode_instructions.update(cx, |i, cx| i.set_value(instructions, window, cx));
    // Filling the form is not an edit; the change events arrive after this.
    ps.mode_name.update(cx, |i, cx| i.focus(window, cx));
    cx.defer_in(window, |v, _, cx| {
        v.page_state.mode_edited = false;
        cx.notify();
    });
    cx.notify();
}

/// Clicking Modes opens the active mode when no editor is open.
pub fn open_selected_mode(v: &mut WorkspaceView, only_if_closed: bool, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    if only_if_closed && v.page_state.editing_mode.is_some() {
        return;
    }
    let mode = v.store.read(cx).state.active_mode().cloned();
    open_mode_editor(v, mode.as_ref(), window, cx);
}

/// The mode editor's form submit.
pub fn save_mode(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let ps = &v.page_state;
    let Some(custom_id) = ps.editing_mode.clone() else { return };
    if v.store.read(cx).state.busy {
        return;
    }
    let title = fields::input_value(&ps.mode_name, cx);
    let instructions = fields::textarea_value(&ps.mode_instructions, cx);
    let references = Some(if ps.mode_all_refs { None } else { Some(ps.mode_refs.clone()) });
    Store::dispatch(&v.store, Action::SaveMode { id: custom_id, title, instructions, references }, cx);
}

/// Reference files imported from the mode editor are selected for that mode.
pub fn apply_mode_import(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let Some(previous) = v.page_state.mode_import_from.take() else { return };
    let files = v.store.read(cx).state.context_files.clone();
    let imported: Vec<_> = files.iter().filter(|f| !previous.contains(&f.id)).collect();
    let failures: Vec<_> = imported.iter().filter(|f| !f.available).collect();
    v.page_state.mode_import_status = if !failures.is_empty() {
        failures.iter().map(|f| format!("{}: {}", f.name, f.error.clone().unwrap_or_else(|| "Could not read this file.".into()))).collect::<Vec<_>>().join(" ")
    } else if !imported.is_empty() {
        format!("{} reference file{} added. Save and activate to apply your selection.", imported.len(), if imported.len() == 1 { "" } else { "s" })
    } else {
        "No new files added.".into()
    };
    for file in imported.iter().filter(|f| f.available) {
        if !v.page_state.mode_refs.contains(&file.id) {
            v.page_state.mode_refs.push(file.id.clone());
        }
    }
    v.page_state.mode_edited = true;
    cx.notify();
}

/// The mode editor's "Files" fieldset (`#mode-references`).
fn references_fieldset(state: &AppState, ps: &PageState, entity: &Entity<WorkspaceView>) -> Div {
    let all = ps.mode_all_refs;
    let files: Vec<AnyElement> = state
        .context_files
        .iter()
        .filter(|f| f.available)
        .map(|f| {
            let id = f.id.clone();
            let selected = ps.mode_refs.contains(&f.id);
            let e = entity.clone();
            div()
                .id(SharedString::from(format!("mode-ref-{}", f.id)))
                .flex()
                .items_center()
                .gap(px(8.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(t::inline_check())
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    e.update(cx, |v, cx| {
                        v.page_state.mode_edited = true;
                        let refs = &mut v.page_state.mode_refs;
                        if let Some(i) = refs.iter().position(|r| r == &id) {
                            refs.remove(i);
                        } else {
                            refs.push(id.clone());
                        }
                        cx.notify();
                    })
                })
                .child(kit::checkbox_square(selected, 13.))
                .child(f.name.clone())
                .into_any_element()
        })
        .collect();
    let e_all = entity.clone();
    div()
        .pt(px(12.))
        .child(div().text_size(px(14.)).font_weight(FontWeight(550.)).child("Files"))
        .child(div().mt(px(6.)).mb(px(14.)).text_size(px(11.)).line_height(relative(1.7)).text_color(t::muted()).child("PDF, Word, PowerPoint, text, Markdown, and code · Up to 20 MB each."))
        .child(
            div()
                .id("mode-add-files")
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(7.))
                .border_1()
                .border_dashed()
                .border_color(rgb(0x615347))
                .rounded(px(10.))
                .bg(rgb(0x302b27))
                .text_color(rgb(0xd7c9bd))
                .p(px(22.))
                .mb(px(18.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0x3b322b)))
                .on_click({
                    let e = entity.clone();
                    move |_, _, cx| {
                        e.update(cx, |v, cx| {
                            v.page_state.mode_edited = true;
                            v.page_state.mode_import_from = Some(v.store.read(cx).state.context_files.iter().map(|f| f.id.clone()).collect());
                            Store::dispatch(&v.store, Action::AddContext, cx);
                        })
                    }
                })
                .child(div().text_size(px(25.)).text_color(rgb(0xa28f7e)).child("＋"))
                .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).child("Add reference files"))
                .child(div().text_size(px(11.)).text_color(rgb(0x9e8f83)).child("Click to browse files for this mode.")),
        )
        .when(!ps.mode_import_status.is_empty(), |d| {
            d.child(div().mb(px(14.)).text_size(px(11.)).line_height(relative(1.7)).text_color(t::muted()).child(ps.mode_import_status.clone()))
        })
        .child(
            div()
                .id("mode-all-references")
                .flex()
                .items_center()
                .gap(px(8.))
                .mb(px(13.))
                .text_size(px(12.))
                .text_color(t::inline_check())
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    e_all.update(cx, |v, cx| {
                        v.page_state.mode_edited = true;
                        v.page_state.mode_all_refs = !v.page_state.mode_all_refs;
                        cx.notify();
                    })
                })
                .child(kit::checkbox_square(all, 13.))
                .child("Use all documents in the context library"),
        )
        .when(!all, |d| {
            d.child(if files.is_empty() {
                div().text_size(px(11.)).text_color(t::muted()).child("No ready documents yet. Add reference files above.").into_any_element()
            } else {
                div().flex().flex_col().children(files).into_any_element()
            })
        })
}

/// The mode editor's action row, pinned to the bottom of the page like the original's
/// `position: sticky` bar.
pub fn mode_actions(view: &WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Option<Div> {
    let store = view.store.clone();
    let entity = cx.entity();
    let ps = &view.page_state;
    let _ = ps.editing_mode.as_ref()?;
    let open_id = ps.previewing_mode.clone();
    let mode = open_id.as_ref().and_then(|id| state.modes.iter().find(|m| &m.id == id)).cloned();
    let custom_id = ps.editing_mode.clone().flatten();
    let built_in = mode.as_ref().is_some_and(|m| m.built_in);
    let is_active = mode.as_ref().is_some_and(|m| m.id == state.selected_mode);
    let e_save = entity.clone();
    let e_cancel = entity.clone();
    Some(div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(t::line())
                    .when_some(mode.as_ref().filter(|_| built_in && !ps.mode_edited).map(|m| m.id.clone()), |d, id| {
                        d.child(kit::primary_button("mode-use-template", if is_active { "Active" } else { "Use this mode" }, None, is_active, act(&store, Action::ChooseMode(id))))
                    })
                    .child(kit::secondary_button("mode-save", "Save and activate", None, state.busy, Box::new(move |_, _, cx| e_save.update(cx, save_mode))))
                    .child(kit::text_button("mode-cancel", "Cancel", None, false, Box::new(move |_, _, cx| {
                        e_cancel.update(cx, |v, cx| {
                            v.page_state.editing_mode = None;
                            cx.notify()
                        })
                    })))
                    .when_some(custom_id.clone(), |d, id| {
                        let e = entity.clone();
                        d.child(kit::text_button("mode-delete", "Delete mode", None, false, kit::confirm("Delete this custom mode?", move |cx| {
                            e.update(cx, |v, cx| {
                                Store::dispatch(&v.store, Action::DeleteMode(id.clone()), cx);
                                v.page_state.editing_mode = None;
                                cx.notify();
                            })
                        })))
                    }),
            
    )
}
