//! Application state shown by both windows: the Rust form of `appState()` and the
//! overlay state in `src/main.ts`.
use std::collections::BTreeMap;
use std::time::Instant;

use crate::workbench::WorkbenchState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Meeting,
    Transcript,
    History,
    Context,
    Board,
    Projects,
    Code,
    Pulls,
    Modes,
    Settings,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::Meeting => "Meeting",
            Page::Transcript => "Transcript",
            Page::History => "Saved meetings",
            Page::Context => "Context library",
            Page::Board => "Board",
            Page::Projects => "Projects",
            Page::Code => "Code",
            Page::Pulls => "Pull requests",
            Page::Modes => "Modes",
            Page::Settings => "Settings",
        }
    }

    /// The WORK pages, which Meeting focus closes.
    pub fn is_work(self) -> bool {
        matches!(self, Page::Board | Page::Projects | Page::Code | Page::Pulls)
    }
}

/// The current activity in the floating window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Hidden,
    Idle,
    Recording,
    Thinking,
    Answer,
    Error,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Hidden | Status::Idle => "Ready",
            Status::Recording => "Recording",
            Status::Thinking => "Thinking",
            Status::Answer => "Reply",
            Status::Error => "Error",
        }
    }
}

#[derive(Clone, Debug)]
pub struct OverlayState {
    pub status: Status,
    pub text: String,
    pub label: Option<String>,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self { status: Status::Hidden, text: String::new(), label: None }
    }
}

#[derive(Clone, Debug)]
pub struct Turn {
    pub question: String,
    pub answer: String,
}

#[derive(Clone, Debug)]
pub struct ModeInfo {
    pub id: String,
    pub title: String,
    pub group: Option<String>,
    pub description: Option<String>,
    pub instructions: String,
    pub built_in: bool,
    pub reference_ids: Option<Vec<String>>,
}

#[derive(Clone, Debug)]
pub struct ContextFile {
    pub id: String,
    pub name: String,
    pub size: u64,
    /// ISO date string, as stored by the original (`addedAt`).
    pub added_at: String,
    pub available: bool,
    pub error: Option<String>,
}

/// A file on its way into the context library.
#[derive(Clone, Debug)]
pub struct ReadingFile {
    pub id: u64,
    pub name: String,
    /// What the library will know it by.
    pub key: String,
}

#[derive(Clone, Debug)]
pub struct MeetingItem {
    pub id: String,
    pub title: String,
    pub started_at: i64,
    pub ended_at: i64,
    pub has_notes: bool,
    /// One line of the notes, or of the transcript when there are none.
    pub line: String,
}

impl MeetingItem {
    /// Nobody gave it a name: its title is only the time it began.
    pub fn unnamed(&self) -> bool {
        self.title == commit_bird_core::history::meeting_title(self.started_at)
    }
    /// The title for a place that shows the date as well.
    pub fn name(&self) -> String {
        if self.unnamed() { "Meeting".into() } else { self.title.clone() }
    }
}

#[derive(Clone, Debug)]
pub struct Notice {
    pub text: String,
    pub error: bool,
    pub at: Instant,
    /// A page the notice offers to open.
    pub link: Option<Page>,
}

/// The times that belong to a transcript after it changed from `before` to `after`.
pub fn heard_marks(mut marks: Vec<(usize, i64)>, before: &str, after: &str, now: i64) -> Vec<(usize, i64)> {
    if after.len() > before.len() && after.starts_with(before) {
        marks.push((before.len(), now));
    } else if after != before {
        // Other words than before: what is the same keeps its time.
        let same = before.bytes().zip(after.bytes()).take_while(|(a, b)| a == b).count();
        marks.retain(|(from, _)| *from < same);
        if same < after.len() {
            marks.push((same, now));
        }
    }
    marks
}

/// When the words at this byte of a transcript were heard.
pub fn heard_time(marks: &[(usize, i64)], at: usize) -> Option<i64> {
    let end = marks.partition_point(|(from, _)| *from <= at);
    end.checked_sub(1).map(|i| marks[i].1)
}

/// Display recorded arrival times without changing the transcript used by export and AI.
/// Coalesce streaming updates within a phrase. A corrected partial word may start inside UTF-8.
pub fn timed_transcript(text: &str, start: i64, marks: &[(usize, i64)]) -> String {
    let mut out = String::new();
    let mut from = 0;
    let mut last = None;
    for &(offset, time) in marks {
        if offset >= text.len() || offset < from {
            continue;
        }
        let seconds = time.saturating_sub(start).max(0) / 1000;
        if last.is_some_and(|t| seconds < t + 10) {
            continue;
        }
        let mut at = offset;
        while !text.is_char_boundary(at) {
            at += 1
        }
        if at > 0 && !text[..at].ends_with(char::is_whitespace) {
            at += text[at..].find(char::is_whitespace).unwrap_or(text.len() - at);
        }
        at += text[at..].len() - text[at..].trim_start().len();
        if at == text.len() {
            continue;
        }
        out.push_str(text[from..at].trim_end());
        if !out.is_empty() {
            out.push_str("\n\n")
        }
        if seconds < 3600 {
            out.push_str(&format!("[{:02}:{:02}] ", seconds / 60, seconds % 60))
        } else {
            out.push_str(&format!("[{:02}:{:02}:{:02}] ", seconds / 3600, seconds / 60 % 60, seconds % 60))
        }
        from = at;
        last = Some(seconds);
    }
    out.push_str(&text[from..]);
    out
}

#[test]
fn local_times_are_measured_and_respect_word_boundaries() {
    assert_eq!(timed_transcript("Plain", 0, &[]), "Plain");
    assert_eq!(
        timed_transcript("Café ordered", 1000, &[(0, 2000), (4, 13000)]),
        "[00:01] Café\n\n[00:12] ordered"
    );
    assert_eq!(
        timed_transcript("A new sentence", 1000, &[(0, 900), (1, 2400), (6, 3662000)]),
        "[00:00] A new\n\n[01:01:01] sentence"
    );
}

/// A presentation choice for the most recent completed turn. The full text
/// remains in the chat history for later questions. Both windows share the edit.
#[derive(Clone, Debug, Default)]
pub enum ReplyEdit {
    #[default]
    Original,
    Shortening,
    Short { text: std::sync::Arc<str>, visible: bool },
}

/// Everything the windows render. The controller is the only writer.
#[derive(Clone, Debug)]
pub struct AppState {
    pub page: Page,
    pub(crate) snoozed_until: Option<std::time::Instant>,
    pub(crate) calls: crate::call_detection::Calls,
    pub overlay: OverlayState,
    pub overlay_visible: bool,
    pub overlay_opacity: f32,
    pub latest_reply: String,
    pub reply_edit: ReplyEdit,
    pub saved_answers: Result<commit_bird_core::saved_answers::SavedAnswers, String>,
    pub transcript: std::sync::Arc<str>,
    /// From which byte of the transcript on words were heard at which time (milliseconds since
    /// 1970). It is kept beside the text: what is saved and what the AI gets has no times.
    pub heard_at: std::sync::Arc<Vec<(usize, i64)>>,
    /// Why listening did not start, or stopped by itself. Empty once it works again.
    pub listen_problem: String,
    pub listening_status: crate::listening::Listening,
    pub busy: bool,
    pub listening: bool,
    /// Chosen on Meeting for the next session, including any resumes.
    pub meeting_audio: Option<commit_bird_core::AudioSource>,
    pub live: bool,
    pub session_started_at: Option<Instant>,
    pub conversation: Vec<Turn>,
    pub use_screen_context: bool,
    pub chat_active: bool,
    pub configuration_error: String,
    pub screen_share_protection: bool,
    pub stealth: bool,
    pub stealth_available: bool,
    pub settings: BTreeMap<String, String>,
    pub shortcut_defaults: BTreeMap<String, String>,
    pub has_agent_key: bool,
    /// The agent can be asked: it has its key, or it is Codex, which uses its own sign-in.
    pub agent_ready: bool,
    pub account: crate::account::Status,
    pub has_stt_key: bool,
    pub speech: crate::readiness::Speech,
    pub updates: crate::updates::Status,
    pub diagnostics: Option<crate::diagnostics::Preview>,
    pub languages: Vec<(String, String)>,
    pub displays: Vec<(String, String)>,
    pub modes: Vec<ModeInfo>,
    pub selected_mode: String,
    pub context_files: Vec<ContextFile>,
    /// The first one is being read, the others wait.
    pub context_reading: Vec<ReadingFile>,
    pub context_text: String,
    /// What the search of Saved meetings found.
    pub meetings: Vec<MeetingItem>,
    /// The archive query for these results. Kept in memory with the profile.
    pub meeting_search: String,
    pub notice: Option<Notice>,
    /// Result of "Check Windows permissions" (`#permission-status`).
    pub permission_status: Option<String>,
    pub access: crate::access::Gate,
    pub microphone_denied: bool,
    /// Fixed clock text for reference stills; `None` in normal use.
    pub clock_override: Option<String>,
    pub workbench: WorkbenchState,
}

/// Words of a meeting that another program or another person writes down.
pub struct Elsewhere<'a> {
    /// Of a room; otherwise of an agent.
    pub room: bool,
    /// No more words come.
    pub over: bool,
    pub transcript: &'a String,
    pub speakers: &'a [commit_bird_core::workbench::meetings::Speaker],
}

impl AppState {
    pub fn displayed_reply(&self) -> &str {
        match &self.reply_edit {
            ReplyEdit::Short { text, visible: true } if self.completed_reply() => text,
            _ => &self.latest_reply,
        }
    }

    pub fn completed_reply(&self) -> bool {
        !self.latest_reply.trim().is_empty() && self.conversation.last().is_some_and(|turn| turn.answer == self.latest_reply)
    }

    pub fn setting(&self, key: &str) -> String {
        self.settings.get(key).cloned().unwrap_or_default()
    }

    /// A saved key can coexist with an explicit on-device selection. Keep
    /// secret presence separate from whether the current provider needs it.
    pub fn local_transcription(&self) -> bool {
        cfg!(target_os = "macos") && match self.settings.get("STT_PROVIDER").map(String::as_str) {
            Some("macos") => true,
            Some("auto") | None => !self.has_stt_key,
            _ => false,
        }
    }

    pub fn transcription_ready(&self) -> bool {
        if self.setting("STT_PROVIDER") == "included" { return self.account.signed_in && self.account.active; }
        (self.local_transcription() && self.speech.can_start())
            || (self.has_stt_key && self.settings.get("STT_PROVIDER").is_none_or(|v| v != "macos"))
    }

    pub fn audio_source(&self) -> commit_bird_core::AudioSource {
        self.meeting_audio
            .or_else(|| self.settings.get("AUDIO_SOURCE").and_then(|s| commit_bird_core::AudioSource::parse(s)))
            .unwrap_or(commit_bird_core::AudioSource::System)
    }

    pub fn clock(&self) -> Option<String> {
        if let Some(text) = &self.clock_override {
            return Some(text.clone());
        }
        let started = self.session_started_at?;
        let elapsed = started.elapsed().as_secs();
        Some(format!("{:02}:{:02}", elapsed / 60, elapsed % 60))
    }

    /// The words on the Transcript page that this PC did not hear itself: those of a room or of an
    /// agent. What this PC hears goes first, and what is still going on before what is over.
    pub fn heard_elsewhere(&self) -> Option<Elsewhere<'_>> {
        if self.session_open() {
            return None;
        }
        let agent = self.workbench.agent.run.as_ref().map(|run| Elsewhere { room: false, over: run.over, transcript: &run.transcript, speakers: &run.speakers });
        let room = self.workbench.room.call.as_ref().map(|call| Elsewhere { room: true, over: call.notes.is_none(), transcript: &call.transcript, speakers: &call.speakers });
        let both = [room, agent].into_iter().flatten().filter(|heard| !heard.transcript.is_empty());
        both.min_by_key(|heard| heard.over)
    }

    /// Prevent new work while the current profile is unavailable.
    pub(crate) fn work_locked(&self) -> bool {
        self.access.locked() || self.account.changing_profile
    }

    /// A session is open: listening, or paused.
    pub fn session_open(&self) -> bool {
        self.listening || self.session_started_at.is_some()
    }

    /// Meeting focus: switched on, or a session is open.
    pub fn focus_active(&self) -> bool {
        self.workbench.focus || self.session_open()
    }

    pub fn active_mode(&self) -> Option<&ModeInfo> {
        self.modes.iter().find(|m| m.id == self.selected_mode).or(self.modes.first())
    }
}
