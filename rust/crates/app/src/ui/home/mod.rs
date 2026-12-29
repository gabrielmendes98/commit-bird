//! The Home pages: Meeting, Transcript, Saved meetings, Context library and Modes
//! (`src/application/workflows.js`), and what they keep between two frames.
use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::AppState;
use crate::theme as t;
use crate::ui::workspace::WorkspaceView;
use crate::ui::{fields, kit};

mod after;
mod agent;
mod card;
mod chat;
pub(super) use chat::reader::shortcut as transcript_shortcut;
mod context;
mod layout;
mod meeting;
mod meetings;
mod meeting_menu;
mod groups;
mod filters;
mod scope;
pub(crate) use filters::Filters;
pub(crate) fn outstanding(notes: &str) -> Vec<String> {
    recap::outstanding(notes)
}
mod modes;
mod recap;
pub(crate) mod review;
pub use recap::{recap_still, updated as notes_updated};
pub mod room;
mod said;
mod tickets;
mod transcript;

use chat::{Chat, Of};
pub use context::{context, takes_files};
pub(super) use meeting::{Waveform, audio_label, commit_bird_wave};
pub(super) use agent::open as open_agent;
pub use meeting::{answered, ask, meeting, new_question, question_changed};
pub use meetings::{ask_history, history, history_failed, history_opened, meeting_edited, meeting_shown};
pub use modes::{apply_mode_import, modes, open_mode_editor, open_selected_mode, save_mode};
use said::Said;
pub use tickets::follow_projects;
pub use agent::dialog as agent_dialog;
pub use transcript::transcript;

pub struct PageState {
    pub(crate) filters: filters::Filters,
    pub history_search: Entity<InputState>,
    pub(in crate::ui) saved_answers_open: bool,
    expanded_answer: Option<String>,
    pub history_question: Entity<InputState>,
    /// An explicit source for saved-meeting questions, only for this window.
    pub(crate) history_owner: Option<commit_bird_core::workbench::Workspace>,
    /// Exact IDs shown by the last rendered list, including its filters.
    history_preview: std::cell::RefCell<Option<crate::workbench::ArchiveSource>>,
    pub meeting_title: Entity<InputState>,
    pub meeting_notes: Entity<TextareaState>,
    pub selected_meeting: Option<String>,
    pub meeting_times: Option<(i64, i64)>,
    source_state: review::evidence::Summary,
    pub meeting_transcript: String,
    /// The same in paragraphs.
    pub said: Said,
    /// Where new tickets of the open meeting go.
    pub tickets_project: fields::SelectBox,
    /// The dialog that sends an agent to a meeting.
    pub agent: agent::AgentFields,
    /// The dialogs of the voice rooms.
    pub room: room::RoomFields,
    /// Title and notes as they are saved.
    pub meeting_saved: (String, String),
    /// The notes are in their field, not shown as text.
    pub notes_open: bool,
    pub recap: recap::Recap,
    pub history_answer: Option<String>,
    /// The question of that answer, and the one meeting it was about.
    pub history_asked: Option<(Option<String>, String)>,
    pub context_text: Entity<TextareaState>,
    pub mode_name: Entity<InputState>,
    pub mode_instructions: Entity<TextareaState>,
    pub previewing_mode: Option<String>,
    pub editing_mode: Option<Option<String>>,
    /// "Use all documents in the context library".
    pub mode_all_refs: bool,
    pub mode_refs: Vec<String>,
    /// `markModeEdited`: the template was changed, so "Use this mode" is hidden.
    pub mode_edited: bool,
    pub mode_import_status: String,
    /// Library document ids before "Add reference files" in the mode editor.
    pub mode_import_from: Option<Vec<String>>,
    pub search_generation: u64,
    /// The messages of the Meeting page.
    pub conversation: Entity<Chat>,
    waveform: Entity<meeting::Waveform>,
    split_transcript: bool,
    /// What was heard, for the Transcript page.
    pub heard: Entity<Chat>,
    /// The field of the Meeting page has words in it.
    pub written: bool,
    /// How high the foot of the page was when it was last drawn.
    foot: Rc<Cell<Pixels>>,
}

impl PageState {
    pub fn new(store: &Entity<Store>, state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        let conversation = cx.new(|_| Chat::new(Of::Conversation, store));
        let heard = cx.new(|_| Chat::new(Of::Transcript, store));
        for chat in [&conversation, &heard] {
            chat::follow(chat, crate::shots::active(), cx);
        }
        Self {
            filters: Default::default(),
            saved_answers_open: false,
            expanded_answer: None,
            history_search: fields::new_input(&state.meeting_search, "Search titles, notes and transcripts", false, window, cx),
            history_question: fields::new_input("", "", false, window, cx),
            meeting_title: fields::new_input("", "", false, window, cx),
            meeting_notes: growing("", "", 8, window, cx),
            selected_meeting: None,
            meeting_times: None,
            source_state: Default::default(),
            meeting_transcript: String::new(),
            said: Said::default(),
            tickets_project: fields::new_select(vec![], "", window, cx),
            agent: agent::AgentFields::new(window, cx),
            room: room::RoomFields::new(window, cx),
            meeting_saved: Default::default(),
            notes_open: false,
            recap: recap::Recap::new(store.read(cx).services.as_ref().map(|s| s.history.dir().to_owned()), window, cx),
            history_owner: None,
            history_preview: Default::default(),
            history_answer: None,
            history_asked: None,
            context_text: growing(&state.context_text, "Background, project details, or what to prepare for", 4, window, cx),
            mode_name: fields::new_input("", "", false, window, cx),
            mode_instructions: growing("", "", 4, window, cx),
            previewing_mode: None,
            editing_mode: None,
            mode_all_refs: true,
            mode_refs: Vec::new(),
            mode_edited: false,
            mode_import_status: String::new(),
            mode_import_from: None,
            search_generation: 0,
            conversation,
            split_transcript: false,
            waveform: cx.new(|_| meeting::Waveform::new(store.clone())),
            heard,
            written: false,
            foot: Rc::new(Cell::new(t::COMPOSER + t::FLOAT)),
        }
    }
}

/// A field of this many lines that gets higher with its words, see [`kit::grow_area`].
fn growing(value: &str, placeholder: &'static str, lines: usize, window: &mut Window, cx: &mut App) -> Entity<TextareaState> {
    let value = value.to_string();
    cx.new(|cx| {
        let mut field = TextareaState::new(window, cx).auto_grow(lines, 24).placeholder(placeholder);
        field.set_value(value, window, cx);
        field
    })
}

fn act(store: &Entity<Store>, action: Action) -> kit::Click {
    let store = store.clone();
    Box::new(move |_, _, cx| Store::dispatch(&store, action.clone(), cx))
}

/// `new Date(ms).toLocaleString()` in en-US, shorter: `Nov 27, 2026, 10:00 AM`.
fn format_date(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map(|d| d.with_timezone(&chrono::Local).format("%b %-d, %Y, %-I:%M %p").to_string()).unwrap_or_default()
}

/// The store changed: the messages that differ are built again, and no other.
pub fn follow(v: &WorkspaceView, cx: &mut App) {
    chat::follow(&v.page_state.conversation, true, cx);
    chat::follow(&v.page_state.heard, true, cx);
}

/// The whole room between the header and the foot, from edge to edge, for a page with a list that
/// scrolls itself. The frame of the shell scrolls every page as one and pads it; this takes the
/// padding back and is exactly as high as what is seen, so that the page itself never scrolls.
fn fill(view: &WorkspaceView, state: &AppState, window: &Window) -> Div {
    let (size, height) = (window.viewport_size(), room(view, state, window));
    let width = size.width - crate::ui::desktop::nav() - px(1.);
    let side = (width - crate::ui::shell::body_width(window)) / 2.;
    div().mt(px(-16.)).mb(px(-24.)).ml(-side).w(width).h(height).flex().flex_col()
}

/// What these pages show, for the off-screen checks.
pub fn json(view: &WorkspaceView, state: &AppState, cx: &App) -> serde_json::Value {
    let ps = &view.page_state;
    serde_json::json!({
        "chat": ps.conversation.read(cx).json(),
        "askFirst": meeting::ask_first(view, state, cx),
        "shortening": matches!(state.reply_edit, crate::model::ReplyEdit::Shortening),
        "displayedReply": state.displayed_reply(),
        "savedAnswerCount": state.saved_answers.as_ref().ok().map(|answers| answers.items().len()),
        "meetingLayout": state.workbench.settings.meeting_layout,
        "meetingAudio": state.audio_source().as_str(),
        "composerMode": fields::select_value(&view.mode_select, cx),
        "askName": meetings::ask_name(view, state, cx),
        "askScope": ps.history_owner.as_ref().map(|owner| &owner.id),
        "archiveView": {
            "detail": ps.selected_meeting.is_some(),
            "answers": ps.saved_answers_open,
            "edited": meeting_edited(ps, cx),
        },
        "heardAt": state.heard_at.as_slice(),
        "transcriptView": ps.heard.read(cx).json(),
        "transcriptMatchVisible": ps.heard.read(cx).match_visible(cx),
        "captureLabel": state.session_open().then(|| state.capture_label()),
        "captureDetail": state.listening_status.detail(),
        "interruptions": state.listening_status.events.iter().map(|marker| (marker.label(), marker.detail())).collect::<Vec<_>>(),
        "said": ps.said.json(),
        "recap": ps.recap.json(ps, cx),
        "historyAnswer": ps.history_answer,
        "ticketsProject": fields::select_value(&ps.tickets_project, cx),
    })
}

/// How high [`fill`] is.
fn room(view: &WorkspaceView, state: &AppState, window: &Window) -> Pixels {
    // The line of Meeting focus, which is under the header while it is on by hand.
    let focus = if state.focus_active() && !state.session_open() { px(48.) } else { px(0.) };
    (window.viewport_size().height
        - crate::ui::desktop::title()
        - px(1.)
        - t::HEADER
        - focus
        - crate::ui::shell::session_height(state)
        - view.page_state.foot.get())
    .max(px(0.))
}

/// Puts something at the foot of a page that uses [`fill`], and notes how high it is.
fn foot(view: &WorkspaceView, content: impl IntoElement, cx: &mut Context<WorkspaceView>) -> Div {
    let (known, entity) = (view.page_state.foot.clone(), cx.entity().downgrade());
    let measure = canvas(
        move |bounds, window, _| {
            let height = bounds.size.height + t::FLOAT;
            if known.replace(height) != height {
                window.on_next_frame(move |_, cx| drop(entity.update(cx, |_, cx| cx.notify())));
            }
        },
        |_, _, _, _| {},
    );
    over(content).child(measure.absolute().top_0().left_0().size_full())
}

/// What stays at the foot of a page: the page ends softly above it.
fn over(content: impl IntoElement) -> Div {
    // As high as the room that is left under the last line of a page.
    div().relative().child(kit::fade_of(px(24.))).child(content)
}

/// Something small in the middle of the room that is left: the page of an empty list.
fn middle(content: impl IntoElement) -> Div {
    div().size_full().flex().items_center().justify_center().child(content)
}
