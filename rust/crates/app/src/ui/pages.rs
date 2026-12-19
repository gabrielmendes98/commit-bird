//! Saved meetings, Context library and Modes pages (`src/application/workflows.js`).
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::{AppState, ModeInfo, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::shell::{Frame, page_header};
use crate::ui::workspace::WorkspaceView;
use crate::ui::{board, fields};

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

/// `new Date(ms).toLocaleString()` in en-US, shorter: `Nov 27, 2026, 10:00 AM`.
fn format_date(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map(|d| d.with_timezone(&chrono::Local).format("%b %-d, %Y, %-I:%M %p").to_string()).unwrap_or_default()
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
    let header = page_header(Page::History).tool(refresh).tool(view.new_chat_button(state, cx));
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

/// Context library: the notes that are always sent, and the files.
pub fn context(view: &mut WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Frame {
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
    let files = state.context_files.iter().map(|f| {
        let ext = f.name.rsplit('.').next().unwrap_or("").to_uppercase();
        let meta = f.error.clone().unwrap_or_else(|| {
            let size = if f.size < 1024 { format!("{} B", f.size) } else { format!("{} KB", f.size.div_ceil(1024)) };
            let date = chrono::DateTime::parse_from_rfc3339(&f.added_at).map(|d| d.with_timezone(&chrono::Local).format("%b %-d, %Y").to_string()).unwrap_or_default();
            format!("{ext}, {size}, added {date}")
        });
        let color = if f.error.is_some() { t::red_text() } else { t::muted() };
        kit::card()
            .mb(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(kit::icon(icons::FILE, 24.).flex_none().text_color(t::help()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(t::text()).child(f.name.clone()))
                    .child(div().type_small().text_color(color).child(meta)),
            )
            .child(if f.available { kit::tag("Ready", Tone::Good) } else { kit::tag("Not included", Tone::Bad) })
            .child(kit::icon_button(SharedString::from(format!("remove-{}", f.id)), icons::DELETE, "Remove").line("The original file stays.").danger().on_click(act(&store, Action::RemoveContext(f.id.clone()))))
    });
    let add = kit::button("add-context", "Add files").primary().icon(icons::ADD).disabled(state.busy).on_click(act(&store, Action::AddContext));
    let body = div()
        .child(div().mb(px(16.)).child(
            kit::banner(Tone::Info, "Ready documents and saved text provide background for live AI requests. Edit a custom mode to select which documents it uses.").title("Your references, working together"),
        ))
        .child(
            kit::settings_card()
                .child(kit::settings_heading("Direct context", Some("Paste background information, project details, or meeting preparation notes.")))
                .child(kit::text_area(&ps.context_text, 170.).label("Your notes"))
                .child(
                    div()
                        .mt(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(16.))
                        .child(kit::help(hint).flex_1().min_w_0())
                        .child(kit::button("save-context-text", "Save text").save().disabled(!dirty).on_click(act(&store, Action::SaveContextText(text.clone())))),
                ),
        )
        .child(kit::settings_heading(
            "Documents",
            Some("PDF, DOCX, PowerPoint (.pptx), text, Markdown, CSV, JSON, and source code, up to 20 MB per file and 120,000 characters across all context. Readable text is saved locally at import. Remove and re-add a document to update it. PowerPoint imports slide text in presentation order; images and speaker notes are excluded. Scanned PDFs require OCR."),
        ))
        .when(state.context_files.is_empty(), |d| {
            d.child(
                kit::empty_state(icons::FILE, "Add your reference documents", "Choose multiple files, including different formats, to use together. Removing a document leaves the original file intact.")
                    .border_1()
                    .border_dashed()
                    .border_color(t::border())
                    .rounded(t::RADIUS_8)
                    .child(kit::button("add-context-empty", "Choose files").disabled(state.busy).on_click(act(&store, Action::AddContext))),
            )
        })
        .children(files);
    Frame::new(page_header(Page::Context).tool(add), body)
}

/// Modes: the list at the left, the editor at the right, its actions at the foot.
pub fn modes(view: &mut WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Frame {
    let entity = cx.entity();
    let ps = &view.page_state;
    let open_id = ps.previewing_mode.clone();
    let editing = ps.editing_mode.is_some();

    // `renderModes`: an optional name of the group, then its modes.
    let mut nav: Vec<AnyElement> = Vec::new();
    let mut group: Option<String> = None;
    for mode in &state.modes {
        if mode.group.is_some() && mode.group != group {
            nav.push(div().px(px(8.)).pt(px(16.)).pb(px(4.)).child(kit::small(mode.group.clone().unwrap_or_default())).into_any_element());
        } else if group.is_some() && mode.group.is_none() {
            nav.push(div().h(px(12.)).into_any_element());
        }
        group = mode.group.clone();
        let previewing = editing && open_id.as_deref() == Some(mode.id.as_str());
        let (e, m) = (entity.clone(), mode.clone());
        nav.push(
            kit::row(SharedString::from(format!("mode-{}", mode.id)), mode.title.clone())
                .icon(if mode.built_in { icons::MODES } else { icons::EDIT })
                .selected(previewing)
                .when(mode.id == state.selected_mode, |row| row.trailing(kit::icon(icons::CHECK, 16.).flex_none().text_color(t::green_text())).tip("Active"))
                .on_click(move |_, window, cx| e.update(cx, |v, cx| open_mode_editor(v, Some(&m), window, cx)))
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
            .gap(px(16.))
            .child(div().flex().flex_col().gap(px(8.)).child(kit::title(title)).child(kit::help(description)).child(kit::help(hint)))
            .child(kit::text_field(&ps.mode_name).label("Mode name"))
            .child(kit::text_area(&ps.mode_instructions, 190.).label("Meeting context"))
            .child(references_fieldset(state, ps, &entity))
    });
    let create = {
        let e = entity.clone();
        kit::button("create-mode", "New mode").primary().icon(icons::ADD).on_click(move |_, window, cx| e.update(cx, |v, cx| open_mode_editor(v, None, window, cx)))
    };
    let body = div()
        .flex()
        .gap(px(24.))
        .child(div().w(px(216.)).flex_none().flex().flex_col().gap(t::ROW_GAP).children(nav))
        .child(
            div().flex_1().min_w_0().children(editor).child(
                div()
                    .mt(px(24.))
                    .pt(px(16.))
                    .border_t_1()
                    .border_color(t::divider())
                    .child(div().type_label().font_weight(t::WEIGHT_NAME).text_color(t::text()).child(format!("Using {active_title}")))
                    .child(kit::help("Active modes guide your conversations.")),
            ),
        );
    Frame::new(page_header(Page::Modes).tool(create), body).foot(mode_actions(view, state, cx))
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
            let (id, e) = (f.id.clone(), entity.clone());
            kit::checkbox(SharedString::from(format!("mode-ref-{}", f.id)), ps.mode_refs.contains(&f.id), f.name.clone())
                .on_change(move |_, _, cx| {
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
                .into_any_element()
        })
        .collect();
    let (e_all, e_add) = (entity.clone(), entity.clone());
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(div().child(kit::section_title("Files")).child(kit::help("PDF, Word, PowerPoint, text, Markdown, and code, up to 20 MB each.")))
        .child(
            div().flex().child(kit::button("mode-add-files", "Add reference files").icon(icons::ATTACH).on_click(move |_, _, cx| {
                e_add.update(cx, |v, cx| {
                    v.page_state.mode_edited = true;
                    v.page_state.mode_import_from = Some(v.store.read(cx).state.context_files.iter().map(|f| f.id.clone()).collect());
                    Store::dispatch(&v.store, Action::AddContext, cx);
                })
            })),
        )
        .when(!ps.mode_import_status.is_empty(), |d| d.child(kit::help(ps.mode_import_status.clone())))
        .child(kit::checkbox("mode-all-references", all, "Use all documents in the context library").on_change(move |_, _, cx| {
            e_all.update(cx, |v, cx| {
                v.page_state.mode_edited = true;
                v.page_state.mode_all_refs = !v.page_state.mode_all_refs;
                cx.notify();
            })
        }))
        .when(!all, |d| {
            d.child(if files.is_empty() {
                kit::help("No ready documents yet. Add reference files above.").into_any_element()
            } else {
                div().flex().flex_col().gap(px(8.)).children(files).into_any_element()
            })
        })
}

/// The mode editor's actions, in the bar at the foot of the page.
fn mode_actions(view: &WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Option<Div> {
    let (store, entity, ps) = (&view.store, cx.entity(), &view.page_state);
    let custom_id = ps.editing_mode.clone()?;
    let mode = ps.previewing_mode.as_ref().and_then(|id| state.modes.iter().find(|m| &m.id == id));
    let is_active = mode.is_some_and(|m| m.id == state.selected_mode);
    let (e_save, e_cancel, e_delete) = (entity.clone(), entity.clone(), entity);
    Some(
        kit::composer()
            .when_some(custom_id, |d, id| {
                d.child(kit::icon_button("mode-delete", icons::DELETE, "Delete mode").danger().on_click(kit::confirm("Delete this custom mode?", move |cx| {
                    e_delete.update(cx, |v, cx| {
                        Store::dispatch(&v.store, Action::DeleteMode(id.clone()), cx);
                        v.page_state.editing_mode = None;
                        cx.notify();
                    })
                })))
            })
            .child(div().flex_1().min_w_0().child(kit::help(if ps.mode_edited { "You have unsaved changes." } else { "" })))
            .child(kit::button("mode-cancel", "Cancel").link().on_click(move |_, _, cx| {
                e_cancel.update(cx, |v, cx| {
                    v.page_state.editing_mode = None;
                    cx.notify()
                })
            }))
            .when_some(mode.filter(|m| m.built_in && !ps.mode_edited).map(|m| m.id.clone()), |d, id| {
                d.child(kit::button("mode-use-template", if is_active { "Active" } else { "Use this mode" }).raised().disabled(is_active).on_click(act(store, Action::ChooseMode(id))))
            })
            .child(kit::button("mode-save", "Save and activate").save().disabled(state.busy).on_click(move |_, _, cx| e_save.update(cx, save_mode))),
    )
}
