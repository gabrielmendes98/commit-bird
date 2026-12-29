//! The controller: the Rust form of the flows in `src/main.ts`. Views send `Action`s;
//! the store updates `AppState`, runs services on the tokio runtime and emits
//! `StoreEvent`s for windows and views.
mod project_links;
mod replies;

use std::sync::Arc;
use std::time::{Duration, Instant};

use commit_bird_ai::auto_answer::{self, QuietTurn};
use commit_bird_ai::live::{LiveEvent, LiveOptions, LiveSession};
use commit_bird_ai::request::{self, AskInput, ChatTurn};
use commit_bird_core::{AudioSource, Env};
use gpui_kit::*;
use tokio_util::sync::CancellationToken;

use crate::model::{AppState, ContextFile, MeetingItem, ModeInfo, OverlayState, Page, Status, Turn};
use crate::services::Services;
use crate::windows::AppWindows;
use crate::workbench::{WorkbenchAction, WorkbenchServices};
use crate::{shortcuts, win};

#[derive(Clone, Debug)]
pub enum Action {
    Account(crate::account::Command),
    // Session (`toggleCapture`, `stopListening`, `endPausedSession`).
    Capture,
    StartDetected(crate::call_detection::Prompt),
    DismissDetected(crate::call_detection::Prompt),
    /// A stopped input can be retried only for the meeting that offered it.
    RetryListening(Instant),
    StartInterview,
    SetMeetingAudio(AudioSource),
    SetMeetingLayout(commit_bird_core::workbench::settings::MeetingLayout),
    SetOverlayLayout(commit_bird_core::workbench::settings::OverlayLayout),
    Pause,
    EndSession,
    /// HOTKEY: `endOrStartSession`.
    SessionHotkey,
    /// Overlay "Listen / Pause audio / Resume audio" (`overlay-action` "audio").
    OverlayAudio,
    // Chat (`runChat`, `cancelChat`, `clearChatContext`, `improveSolution`).
    Chat { question: String, screen: bool, smart: bool },
    CancelChat,
    NewChat,
    NewChatShortcut,
    AskShortcut,
    ImproveSolution,
    /// IMPROVE_SOLUTION_HOTKEY: the same, with errors shown in the overlay.
    ImproveSolutionShortcut,
    SetScreenContext(bool),
    // Screenshots.
    Screenshot,
    FullScreenshot,
    // Windows.
    OpenWorkspace,
    OpenPage(Page),
    /// A return through the header, after checking the record still exists.
    RestoreArchive { query: String, meeting: Option<Box<commit_bird_core::history::Meeting>> },
    RestoreCode { location: crate::workbench::code::CodeLocation, tab: Option<String> },
    ToggleOverlay,
    DismissOverlay,
    MoveOverlay(i32, i32),
    ScrollOverlay(f32),
    OverlayOpacity(f32),
    ResetOverlay,
    ToggleStealth,
    ToggleScreenShareProtection,
    // Modes.
    ChooseMode(String),
    /// `references`: `None` keeps the list, `Some(None)` uses every document,
    /// `Some(Some(ids))` limits the mode to those documents.
    SaveMode { id: Option<String>, title: String, instructions: String, references: Option<Option<Vec<String>>> },
    DeleteMode(String),
    // Clipboard and notices.
    CopyReply,
    ShortenReply,
    SaveReply,
    RemoveSavedAnswer(String),
    CopyTranscript,
    CopyText(String),
    // Settings.
    SaveSettings(Vec<(String, String)>),
    /// The whole settings page: the same, with the settings of the workbench.
    SaveAllSettings(Vec<(String, String)>, commit_bird_core::workbench::WorkbenchSettings),
    // History (`app-history-*`).
    SearchMeetings(String),
    OpenMeeting(String),
    SaveMeeting { id: String, title: String, notes: String },
    GenerateNotes(String),
    RetryMeetingTickets(String),
    ExportMeeting { id: String, copy: bool },
    DeleteMeeting(String),
    LinkProject(String, Option<String>),
    AskHistory { source: crate::workbench::ArchiveSource, question: String },
    // Context library (`app-context-*`).
    /// A transcript that another program wrote becomes a saved meeting.
    ImportTranscript,
    AddContext,
    RemoveContext(String),
    /// A file that is still being read.
    StopReading(u64),
    SaveContextText(String),
    // Permissions (`app-permissions`, `app-request-microphone`).
    CheckPermissions,
    CheckUpdates,
    Diagnostics(crate::diagnostics::Command),
    DownloadUpdate,
    ShowUpdate,
    OpenPrivacy(commit_bird_platform::permissions::PermissionKind),
    /// Meeting focus, projects and the ticket board.
    Workbench(WorkbenchAction),
    Quit,
}

/// The window whose question Ctrl+Enter sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskTarget {
    Overlay,
    Workspace,
}

/// The first two branches of `askShortcut`: a visible, focused window asks for itself,
/// unless stealth is on.
fn ask_target(overlay_in_front: bool, workspace_in_front: bool, stealth: bool) -> Option<AskTarget> {
    match (stealth, overlay_in_front, workspace_in_front) {
        (true, _, _) => None,
        (_, true, _) => Some(AskTarget::Overlay),
        (_, _, true) => Some(AskTarget::Workspace),
        _ => None,
    }
}

/// Whether the everyday Ctrl shortcuts belong to the app: the overlay shows or one of our windows
/// is in front, and the cursor is not in a terminal. The overlay in front always has them.
fn contextual_wanted(overlay_visible: bool, overlay_in_front: bool, workspace_in_front: bool, terminal_has_cursor: bool) -> bool {
    overlay_in_front || ((overlay_visible || workspace_in_front) && !(workspace_in_front && terminal_has_cursor))
}

#[derive(Clone, Debug)]
pub enum StoreEvent {
    ChatDone { question: String, ok: bool },
    NewChat,
    FocusComposer,
    AskShortcut(AskTarget),
    ScrollOverlay(f32),
    OpenPage(Page),
    OverlayVisibility(bool),
    WorkspaceRequested,
    MoveOverlay(i32, i32),
    ResetOverlay,
    StealthChanged(bool),
    SettingsSaved { retry_appearance: Option<crate::theme::Appearance> },
    /// A key while the shortcut of this setting is recorded.
    ShortcutPressed(&'static str, crate::recorder::Press),
    MeetingOpened { times: Option<(i64, i64)>, id: String, title: String, notes: String, transcript: String },
    /// Only a finished local session can take the workspace into its recap.
    MeetingArchived(String),
    MeetingClosed,
    RecapGenerated { id: String, title: String, notes: String },
    HistoryAnswer(String),
    ContextTextSaved(String),
    /// Documents were added to the context library.
    ContextImported,
    /// Saved meetings changed (`onHistoryChanged`).
    HistoryChanged,
    ArchiveSearched,
    /// A mode was saved and activated; `None` when the save failed.
    ModeSaved(bool),
    /// `askHistory` failed.
    HistoryAnswerFailed,
    /// Tickets, projects or workbench settings changed.
    WorkbenchChanged,
    /// A project was created.
    ProjectCreated(String),
    TicketCreated(String),
    /// Meeting focus started and closed the WORK page that was open.
    WorkPageClosed,
    Quit,
}

/// A one-session override. Never write interview preferences to the user's
/// settings, even if the app quits during an interview.
struct Interview {
    mode: String,
    previous_audio: Option<AudioSource>,
    previous_devices: commit_bird_platform::audio::Selection,
}

pub struct Store {
    pub state: AppState,
    pub(crate) started: bool,
    pub(crate) permission_epoch: u64,
    pub(crate) call_poller: crate::call_detection::Poller,
    capture_access: CancellationToken,
    pub services: Option<Services>,
    pub audio_devices: commit_bird_platform::audio::Selection,
    interview: Option<Interview>,
    #[cfg(target_os = "macos")]
    audio_start: Option<CancellationToken>,
    /// Automatic jobs still allowed to fill empty notes. An edit or an
    /// explicit rewrite wins even if the user later clears the notes.
    pub(crate) pending_auto_notes: std::collections::HashSet<String>,
    pub(crate) rewriting_notes: Option<String>,
    pub(crate) failed_notes: std::collections::HashSet<String>,
    pub(crate) layout_save_blocked: bool,
    pub(crate) keep_terminals: bool,
    pub(crate) checkpoint: Option<crate::meetings::Checkpoint>,
    pub(crate) private_drafts: std::collections::HashMap<(std::path::PathBuf,String),String>,
    pub(crate) recovery: std::collections::BTreeMap<String, crate::meetings::Work>,
    pub workbench: Option<WorkbenchServices>,
    /// The live terminals of the Code page. Not in the state, which is cloned.
    pub terminals: crate::workbench::code::Terminals,
    /// The workspace is the window in front.
    workspace_in_front: bool,
    pub recorder: crate::recorder::Recorder,
    pub overlay_suppressed: bool,
    pub stealth_transition: bool,
    /// Auto-answer: the pause being waited for or answered (`quietTurn`).
    quiet: QuietTurn,
    /// A pause that came while something else was running (`pendingQuietTurn`).
    pending_quiet: Option<u64>,
    /// How much of the transcript has been answered (`answeredThrough`).
    pub(crate) answered_through: usize,
    pub outstanding: std::collections::HashMap<String, Vec<String>>,
    pub(crate) meeting_projects: project_links::ProjectLinks,
    /// How many files were added so far: the last id of `context_reading`.
    pub files_seen: u64,
    /// A removal or a notes edit invalidates any import being prepared.
    pub context_revision: u64,
}

impl EventEmitter<StoreEvent> for Store {}

const IMPROVE_NEEDS_SOLUTION: &str = "Ask for a solution first.";

impl Store {
    pub fn new(state: AppState) -> Self {
        Self {
            state,
            started: false,
            permission_epoch: 0,
            call_poller: Default::default(),
            capture_access: CancellationToken::new(),
            services: None,
            audio_devices: Default::default(),
            interview: None,
            #[cfg(target_os = "macos")]
            audio_start: None,
            pending_auto_notes: Default::default(),
            rewriting_notes: None,
            failed_notes: Default::default(),
            layout_save_blocked: false,
            keep_terminals: false,
            checkpoint: None,private_drafts:Default::default(),
            recovery: Default::default(),
            workbench: None,
            terminals: Default::default(),
            workspace_in_front: false,
            recorder: Default::default(),
            overlay_suppressed: false,
            stealth_transition: false,
            quiet: QuietTurn::default(),
            pending_quiet: None,
            answered_through: 0,
            outstanding: Default::default(),
            meeting_projects: Default::default(),
            files_seen: 0,
            context_revision: 0,
        }
    }

    pub fn with_services(state: AppState, services: Services) -> Self {
        let mut store = Self::new(state);
        store.meeting_projects = project_links::ProjectLinks::load(&services.data_dir);
        store.state.saved_answers = commit_bird_core::saved_answers::SavedAnswers::load(&services.data_dir);
        store.services = Some(services);
        store.refresh_from_services();
        store
    }

    pub fn dispatch(this: &Entity<Store>, action: Action, cx: &mut App) {
        this.update(cx, |store, cx| {
            // First, so that the action finds every shortcut where it was.
            store.stop_recording(cx);
            store.handle(action, cx)
        });
    }

    /// Adds files to the context library without the file dialog (automation, drops).
    pub fn dispatch_paths(this: &Entity<Store>, paths: Vec<std::path::PathBuf>, cx: &mut App) {
        this.update(cx, |store, cx| {
            store.add_files(&paths, cx);
        });
    }

    fn svc(&mut self) -> &mut Services {
        self.services.as_mut().expect("services")
    }

    // ---------- state publishing ----------

    /// Rebuild the state that mirrors services (`appState()`).
    pub fn refresh_from_services(&mut self) {
        self.sync_account();
        let Some(s) = self.services.as_ref() else { return };
        let public = commit_bird_core::settings::public_settings(&s.env);
        self.state.settings = public.values.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        self.state.shortcut_defaults = public.shortcut_defaults.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        self.state.has_agent_key = public.has_agent_key;
        self.state.agent_ready = s.agent_ready();
        self.state.has_stt_key = public.has_transcription_key;
        self.state.configuration_error = s.configuration_error();
        self.state.live = commit_bird_core::config::read_transcription_config(&s.env).map(|c| c.mode != commit_bird_core::config::TranscriptionMode::Clip).unwrap_or(true);
        self.state.stealth_available = s.stealth_registered;
        let list = s.modes.list();
        self.state.selected_mode = self.interview.as_ref()
            .filter(|i| list.modes.iter().any(|m| m.mode.id == i.mode))
            .map(|i| i.mode.clone()).unwrap_or(list.selected);
        self.state.modes = list
            .modes
            .iter()
            .map(|m| ModeInfo {
                id: m.mode.id.clone(),
                title: m.mode.title.clone(),
                group: m.mode.group.clone(),
                description: m.mode.description.clone(),
                instructions: m.mode.instructions.clone(),
                built_in: m.built_in,
                reference_ids: m.mode.reference_ids.clone(),
            })
            .collect();
        self.state.context_files = s
            .context
            .list()
            .unwrap_or_default()
            .into_iter()
            .map(|f| ContextFile { id: f.id, name: f.name, size: f.size, added_at: f.added_at, available: f.available, error: f.error })
            .collect();
        self.state.context_text = s.context.text().unwrap_or_default();
    }

    pub(crate) fn listening(&self) -> bool {
        self.services.as_ref().is_some_and(|s| s.live.as_ref().is_some_and(|l| l.active()))
    }

    pub fn notify_user(&mut self, text: impl Into<String>, error: bool, cx: &mut Context<Self>) {
        self.state.notice = Some(crate::model::Notice { text: text.into(), error, at: Instant::now(), link: None });
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(9100)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// `sendState` in `src/main.ts:122`.
    pub fn send_state(&mut self, status: Status, text: impl Into<String>, label: Option<&str>, cx: &mut Context<Self>) {
        let text = text.into();
        if status == Status::Answer {
            self.state.latest_reply = text.clone();
        }
        self.state.overlay = OverlayState { status, text, label: label.map(Into::into) };
        if status == Status::Hidden {
            self.set_overlay_visible(false, cx);
        } else if !self.overlay_suppressed {
            self.set_overlay_visible(true, cx);
        }
        cx.notify();
    }

    pub(crate) fn set_overlay_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        let visible = visible && !self.state.access.locked();
        if self.state.overlay_visible != visible {
            self.state.overlay_visible = visible;
            cx.emit(StoreEvent::OverlayVisibility(visible));
            self.sync_contextual_hotkeys(visible && !self.typing_in_terminal());
        }
    }

    /// Called from the poll loop: everyday Ctrl shortcuts are live while the overlay is
    /// visible or one of our windows is in front (`attachLocalShortcuts` equivalent), except
    /// while the cursor is in a terminal.
    pub fn update_contextual_hotkeys(&mut self, overlay_in_front: bool, workspace_in_front: bool) {
        self.workspace_in_front = workspace_in_front;
        self.sync_contextual_hotkeys(self.wants_contextual(overlay_in_front));
    }

    fn wants_contextual(&self, overlay_in_front: bool) -> bool {
        contextual_wanted(self.state.overlay_visible, overlay_in_front, self.workspace_in_front, self.terminal_has_cursor())
    }

    /// The keys of the person go to a terminal of the Code page now.
    fn typing_in_terminal(&self) -> bool {
        self.workspace_in_front && self.terminal_has_cursor()
    }

    fn listening_hint(&self) -> String {
        let key = self.services.as_ref().map(|s| s.shortcut("HOTKEY")).unwrap_or_default();
        if key.is_empty() { "End the session from Commit Bird.".into() } else { format!("Press {} to end the session.", crate::ui::overlay_kit::shortcut_chip(&key)) }
    }

    // ---------- actions ----------

    fn handle(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.state.account.changing_profile {
            return;
        }
        if self.started && !self.state.access.locked() && matches!(action,
            Action::Capture | Action::StartDetected(_) | Action::RetryListening(_) | Action::StartInterview | Action::SessionHotkey | Action::OverlayAudio |
            Action::Screenshot | Action::FullScreenshot | Action::Chat { screen: true, .. }) {
            self.recheck_capture_access(cx);
        }
        if self.state.access.locked() && !(self.state.stealth && matches!(action, Action::ToggleStealth))
            && !matches!(action, Action::Quit | Action::OpenPrivacy(_) | Action::DismissOverlay |
            Action::OpenWorkspace | Action::EndSession | Action::Pause | Action::CancelChat |
            Action::Workbench(WorkbenchAction::Code(crate::workbench::code::CodeAction::AnswerQuit(_) |
                crate::workbench::code::CodeAction::QuitKeepingTerminals))) {
            if !self.state.stealth { cx.emit(StoreEvent::WorkspaceRequested); }
            cx.notify();
            return;
        }
        let has_services = self.services.is_some();
        match action {
            Action::Account(command) => self.account_action(command, cx),
            Action::SetScreenContext(on) => self.state.use_screen_context = on,
            Action::SetMeetingLayout(layout) => self.set_layout(layout, |s| &mut s.meeting_layout, cx),
            Action::SetOverlayLayout(layout) => self.set_layout(layout, |s| &mut s.overlay_layout, cx),
            Action::SetMeetingAudio(source) => {
                if !self.state.session_open() && !self.state.busy {
                    self.state.meeting_audio = Some(source);
                }
            }
            Action::ToggleScreenShareProtection => {
                if !self.state.stealth {
                    let enabled = !self.state.screen_share_protection;
                    match crate::windows::set_protection(enabled, cx) {
                        Ok(()) => self.state.screen_share_protection = enabled,
                        Err(e) => self.notify_user(e, true, cx),
                    }
                }
            }
            Action::OpenPage(page) => {
                if self.state.stealth || (page.is_work() && self.state.focus_active()) {
                    return;
                }
                let changed = self.state.page != page && (self.state.page == Page::Code || page == Page::Code);
                self.state.page = page;
                if changed { self.save_sessions(); }
                match page {
                    Page::History if has_services => self.search_meetings(self.state.meeting_search.clone(), cx),
                    Page::Projects => self.check_repositories(cx),
                    Page::Code => self.code_opened(cx),
                    // Answers and speech may have used some of the plan since.
                    Page::Settings => self.sync_account(),
                    _ => {}
                }
                cx.emit(StoreEvent::OpenPage(page));
            }
            Action::RestoreArchive { query, meeting } => {
                if self.state.stealth || self.state.focus_active() || !has_services { return; }
                self.state.page = Page::History;
                self.search_meetings(query, cx);
                cx.emit(StoreEvent::OpenPage(Page::History));
                if let Some(m) = meeting { Self::show_meeting(*m, cx); }
            }
            Action::RestoreCode { location, tab } => {
                if self.state.stealth || self.state.focus_active() { return; }
                let w = &mut self.state.workbench;
                if !location.available(w, &w.active_workspace) { return; }
                w.code.restore_location(&location, tab.as_deref());
                self.state.page = Page::Code;
                self.save_sessions();
                self.reconnect_terminals(cx);
                cx.emit(StoreEvent::WorkbenchChanged);
                cx.emit(StoreEvent::OpenPage(Page::Code));
            }
            Action::OpenWorkspace => {
                if !self.state.stealth {
                    cx.emit(StoreEvent::WorkspaceRequested)
                }
            }
            Action::ChooseMode(id) => self.choose_mode(id, cx),
            Action::DismissOverlay => {
                self.overlay_suppressed = true;
                self.set_overlay_visible(false, cx);
            }
            Action::ToggleOverlay => self.toggle_overlay(cx),
            Action::MoveOverlay(dx, dy) => cx.emit(StoreEvent::MoveOverlay(dx, dy)),
            Action::ScrollOverlay(d) => cx.emit(StoreEvent::ScrollOverlay(d)),
            Action::OverlayOpacity(delta) => {
                self.state.overlay_opacity = (((self.state.overlay_opacity + delta) * 100.).round() / 100.).clamp(0.3, 1.0);
            }
            Action::ResetOverlay => {
                self.state.overlay_opacity = self.default_opacity();
                cx.emit(StoreEvent::ResetOverlay);
            }
            Action::Quit => self.ask_quit(cx),
            Action::Diagnostics(command) => self.diagnostics(command, cx),
            Action::CheckUpdates => self.check_updates(false, cx),
            Action::DownloadUpdate => self.check_updates(true, cx),
            Action::ShowUpdate => self.show_update(cx),
            Action::CheckPermissions => {
                self.inspect_speech(cx);
                use commit_bird_platform::permissions::{status, PermissionKind, PermissionStatus};
                let label = |permission| match permission {
                    PermissionStatus::Granted => "Allowed",
                    PermissionStatus::Denied => "Access denied",
                    PermissionStatus::Restricted => "Restricted",
                    PermissionStatus::NotDetermined => "Permission needed",
                    PermissionStatus::Unknown => "Could not verify access",
                };
                let mic = status(PermissionKind::Microphone);
                let screen = label(status(PermissionKind::Screen));
                self.state.microphone_denied = mic != PermissionStatus::Granted;
                let summary = format!("System audio: {screen} · Screen capture: {screen} · Microphone: {}", label(mic));
                self.state.permission_status = Some(summary.clone());
                #[cfg(target_os = "macos")]
                {
                    // The speech helper owns the authorization. It has its own
                    // event loop and may take a few seconds to report a status.
                    let read = cx.background_executor().spawn(async {
                        status(PermissionKind::Speech)
                    });
                    cx.spawn(async move |this, cx| {
                        let speech = label(read.await);
                        let _ = this.update(cx, |store, cx| {
                            if store.state.permission_status.as_deref() == Some(summary.as_str()) {
                                store.state.permission_status = Some(format!("{summary} · Speech: {speech}"));
                                cx.notify();
                            }
                        });
                    }).detach();
                }
            }
            Action::OpenPrivacy(kind) => {
                if self.state.access.locked()
                    && !matches!(self.state.access, crate::access::Gate::Missing(current, _) if current == kind) { return; }
                if commit_bird_platform::permissions::open_privacy_settings(kind).is_err() {
                    let hint = if cfg!(windows) {
                        "Could not open Settings. Open Windows Settings, search for Microphone privacy settings, then choose Check again."
                    } else {
                        "Could not open System Settings. Open Privacy & Security manually, allow the requested access, then choose Check again."
                    };
                    self.notify_user(hint, true, cx);
                }
            }
            Action::CopyText(text) => {
                crate::clipboard::copy(text, cx);
                self.notify_user("Copied.", false, cx);
            }
            Action::ShortenReply => self.shorten_reply(cx),
            Action::SaveReply => self.save_reply(cx),
            Action::RemoveSavedAnswer(id) => self.remove_saved_answer(&id, cx),
            Action::CopyReply => {
                crate::clipboard::copy(self.state.displayed_reply().to_owned(), cx);
                self.notify_user("Response copied.", false, cx);
            }
            Action::CopyTranscript => {
                crate::clipboard::copy(self.state.transcript.to_string(), cx);
                self.notify_user("Transcript copied.", false, cx);
            }
            Action::Workbench(action) => self.workbench_action(action, cx),
            _ if !has_services => self.notify_user("This action is not available in preview mode.", true, cx),
            Action::Capture => self.toggle_capture(cx),
            Action::StartDetected(prompt) => {
                // An old or double click must never pause an existing recording.
                if self.state.call_prompt() == Some(prompt) && self.state.transcription_ready()
                    && !self.stealth_transition && !self.listening() {
                    self.start_capture(false, cx);
                    if self.state.busy || self.state.listening {
                        crate::ui::recorder::after_start(cx);
                    }
                }
            }
            Action::DismissDetected(prompt) => {
                if self.state.call_prompt() == Some(prompt) { self.state.calls.consumed(); }
            }
            Action::RetryListening(started) => {
                if self.state.session_started_at == Some(started) && !self.state.listening && !self.state.busy && !self.listening() {
                    self.start_capture(false, cx);
                }
            }
            Action::StartInterview => self.start_interview(cx),
            Action::Pause => self.stop_listening(true, cx),
            Action::EndSession => {
                if self.listening() {
                    self.stop_listening(false, cx)
                } else {
                    self.end_paused_session(cx)
                }
            }
            Action::SessionHotkey => {
                if self.state.session_started_at.is_some() && !self.listening() {
                    self.end_paused_session(cx)
                } else {
                    self.toggle_capture(cx)
                }
            }
            Action::OverlayAudio => {
                if self.listening() {
                    self.stop_listening(true, cx)
                } else {
                    self.toggle_capture(cx)
                }
            }
            Action::Chat { question, screen, smart } => self.run_chat(question, screen, smart, cx),
            Action::CancelChat => {
                if let Some(c) = self.svc().chat_cancel.take() {
                    c.cancel();
                }
            }
            Action::NewChat => self.clear_chat(cx),
            Action::NewChatShortcut => {
                if !self.state.busy {
                    self.clear_chat(cx)
                }
            }
            Action::AskShortcut => self.ask_shortcut(cx),
            Action::ImproveSolution | Action::ImproveSolutionShortcut => {
                if self.state.busy {
                    return;
                }
                if self.state.conversation.is_empty() {
                    if matches!(action, Action::ImproveSolutionShortcut) {
                        self.send_state(Status::Error, IMPROVE_NEEDS_SOLUTION, None, cx);
                    } else {
                        self.notify_user(IMPROVE_NEEDS_SOLUTION, true, cx);
                    }
                    return;
                }
                self.run_chat(commit_bird_ai::prompts::IMPROVE_SOLUTION_QUESTION.to_string(), false, true, cx);
            }
            Action::Screenshot => self.run_screenshot(false, cx),
            Action::FullScreenshot => self.run_screenshot(true, cx),
            Action::ToggleStealth => self.toggle_stealth(cx),
            Action::SaveMode { id, title, instructions, references } => {
                use commit_bird_core::modes::ModeReferences;
                let refs = match references {
                    None => ModeReferences::Keep,
                    Some(None) => ModeReferences::Clear,
                    Some(Some(ids)) => ModeReferences::Set(ids),
                };
                let result = self.svc().modes.save(id.as_deref(), &title, &instructions, refs);
                let saved = result.is_ok();
                self.after_mode_change(result, cx);
                cx.emit(StoreEvent::ModeSaved(saved));
            }
            Action::DeleteMode(id) => {
                let result = self.svc().modes.remove(&id);
                self.after_mode_change(result, cx);
            }
            Action::SaveSettings(input) => self.save_settings(input, None, cx),
            Action::SaveAllSettings(input, workbench) => self.save_settings(input, Some(workbench), cx),
            Action::SearchMeetings(q) => {
                self.search_meetings(q, cx);
                cx.emit(StoreEvent::ArchiveSearched);
            }
            Action::OpenMeeting(id) => match self.svc().history.get(&id) {
                Ok(m) => Self::show_meeting(m, cx),
                Err(e) => self.notify_user(e, true, cx),
            },
            Action::SaveMeeting { id, title, notes } => {
                if self.state.busy {
                    return self.notify_user("Wait for the current action to finish.", true, cx);
                }
                match self.svc().history.edit(&id, &title, &notes) {
                    Ok(m) => {
                        if !m.notes.is_empty() {
                            self.failed_notes.remove(&id);
                            self.pending_auto_notes.remove(&id);
                            self.update_work(&id, |work| work.notes = crate::meetings::Phase::Done, cx);
                        }
                        self.notify_user("Meeting saved.", false, cx);
                        Self::show_meeting(m, cx);
                        self.history_changed(cx);
                    }
                    Err(e) => self.notify_user(e, true, cx),
                }
            }
            Action::GenerateNotes(id) => self.generate_notes(id, cx),
            Action::RetryMeetingTickets(id) => self.retry_drafts(&id, cx),
            Action::ExportMeeting { id, copy } => self.export_meeting(id, copy, cx),
            Action::DeleteMeeting(id) => {
                if self.state.busy {
                    return self.notify_user("Wait for the current action to finish.", true, cx);
                }
                let root=self.svc().data_dir.clone();
                // A leftover interrupted capture must never resurrect a deleted meeting.
                if self.svc().history.contains_file(&id) {
                    let checkpoint=root.join("interrupted-captures").join(format!("{id}.json"));
                    if let Err(e)=std::fs::remove_file(checkpoint) && e.kind()!=std::io::ErrorKind::NotFound{
                        return self.notify_user("Could not remove the recovery copy. Retry deletion.",true,cx)
                    }
                }
                match self.svc().history.delete(&id) {
                    Ok(()) => {
                        self.private_drafts.remove(&(root,id.clone()));
                        if matches!(&self.state.listening_status.save,crate::listening::Save::Saved(last) if last==&id){
                            self.state.transcript=String::new().into();self.state.heard_at=Default::default();self.state.listening_status=Default::default();
                        }
                        self.pending_auto_notes.remove(&id);
                        self.failed_notes.remove(&id);
                        let link_failed = self.meeting_projects.get(&id).is_some() && self.meeting_projects.set(id.clone(), None).is_err();
                        self.drop_work(&id, cx);
                        self.forget_speakers(&id);
                        cx.emit(StoreEvent::MeetingClosed);
                        if link_failed {
                            self.notify_user("Meeting deleted. Its saved project link could not be removed. Reopen the app to check links.", true, cx);
                        } else {
                            self.notify_user("Meeting deleted.", false, cx);
                        }
                        self.history_changed(cx);
                    }
                    Err(e) => self.notify_user(e, true, cx),
                }
            }
            Action::LinkProject(id, project) => {
                let owner = self.state.workbench.meeting_workspace(&id);
                if self.workbench.as_ref().is_none_or(|w| !w.can_link_meeting(&id, &owner, project.as_deref())) {
                    return self.notify_user("The meeting account or project changed. Reopen the app and review the link.", true, cx);
                }
                if let Err(error) = self.svc().history.get(&id) {
                    return self.notify_user(error, true, cx);
                }
                match self.meeting_projects.set(id, project) {
                    Ok(()) => cx.notify(),
                    Err(e) => self.notify_user(e, true, cx),
                }
            }
            Action::AskHistory { source, question } => self.ask_history(source, question, cx),
            Action::ImportTranscript => self.choose_transcript(cx),
            Action::AddContext => self.add_context(cx),
            Action::RemoveContext(id) => {
                self.context_revision += 1;
                if let Err(e) = self.svc().context.remove(&id) {
                    self.notify_user(e, true, cx);
                }
                self.refresh_from_services();
            }
            Action::StopReading(id) => self.stop_reading(id, cx),
            Action::SaveContextText(text) => match self.svc().context.save_text(&text) {
                Ok(saved) => {
                    self.context_revision += 1;
                    self.notify_user(if saved.trim().is_empty() { "Context text cleared." } else { "Context text saved." }, false, cx);
                    self.refresh_from_services();
                    cx.emit(StoreEvent::ContextTextSaved(saved));
                }
                Err(e) => self.notify_user(e, true, cx),
            },
        }
        cx.notify();
    }

    fn default_opacity(&self) -> f32 {
        let percent: i32 = self.state.settings.get("OVERLAY_OPACITY").and_then(|v| v.parse().ok()).unwrap_or(100);
        if (30..=100).contains(&percent) { percent as f32 / 100. } else { 1.0 }
    }

    /// `toggleOverlayVisibility`.
    fn toggle_overlay(&mut self, cx: &mut Context<Self>) {
        if self.state.overlay_visible {
            self.overlay_suppressed = true;
            self.set_overlay_visible(false, cx);
            return;
        }
        self.overlay_suppressed = false;
        if self.state.overlay.status == Status::Hidden {
            if !self.state.latest_reply.is_empty() {
                let reply = self.state.latest_reply.clone();
                self.send_state(Status::Answer, reply, None, cx);
            } else {
                let label = if self.state.stealth { "Stealth" } else { "Ready" };
                self.send_state(Status::Idle, "", Some(label), cx);
            }
        } else {
            let o = self.state.overlay.clone();
            self.send_state(o.status, o.text, o.label.as_deref(), cx);
        }
    }

    /// `askShortcut`.
    fn ask_shortcut(&mut self, cx: &mut Context<Self>) {
        if self.state.busy {
            return;
        }
        let windows = cx.global::<AppWindows>();
        let foreground = win::foreground();
        let in_front = |hwnd: isize| hwnd == foreground && win::visible(hwnd);
        let overlay = windows.overlay.as_ref().is_some_and(|o| in_front(o.2));
        let workspace = windows.workspace.as_ref().is_some_and(|w| in_front(w.2));
        if let Some(target) = ask_target(overlay, workspace, self.state.stealth) {
            cx.emit(StoreEvent::AskShortcut(target));
        } else if self.state.use_screen_context || self.state.session_started_at.is_some() {
            let screen = self.state.use_screen_context;
            self.run_chat(String::new(), screen, false, cx);
        } else {
            if !self.state.overlay_visible {
                self.toggle_overlay(cx);
            }
            if !self.state.stealth {
                cx.emit(StoreEvent::FocusComposer);
            }
        }
    }

    fn choose_mode(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(interview) = &mut self.interview {
            if self.state.modes.iter().any(|mode| mode.id == id) {
                interview.mode = id.clone();
                self.state.selected_mode = id;
            }
            return;
        }
        if let Some(s) = self.services.as_mut() {
            if let Err(e) = s.modes.choose(&id) {
                return self.notify_user(e, true, cx);
            }
            self.refresh_from_services();
        } else {
            self.state.selected_mode = id;
        }
    }

    fn meeting_mode(&self) -> commit_bird_core::modes::MeetingMode {
        let id = &self.state.selected_mode;
        let modes = &self.services.as_ref().expect("services").modes;
        modes.find(id).unwrap_or_else(|| modes.active())
    }

    fn after_mode_change(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        match result {
            Ok(()) => self.refresh_from_services(),
            Err(e) => self.notify_user(e, true, cx),
        }
    }

    fn clear_chat(&mut self, cx: &mut Context<Self>) {
        self.quiet.cancel();
        if self.state.busy {
            return self.notify_user("Wait for the current action to finish.", true, cx);
        }
        self.state.conversation.clear();
        let len = self.state.transcript.len();
        if let Some(s) = self.services.as_mut() {
            s.context_starts_at = len;
        }
        self.state.latest_reply.clear();
        self.state.reply_edit = Default::default();
        let status = if self.state.overlay_visible { Status::Idle } else { Status::Hidden };
        self.send_state(status, "", None, cx);
        cx.emit(StoreEvent::NewChat);
    }

    // ---------- session ----------

    // A flush can complete after a pause or a new recording. Its aggregate
    // text may be empty or contain the original wording of corrected turns.
    // Only append newly confirmed IDs from the same, still active session.
    fn receive_current(&mut self, recording: &std::sync::Weak<LiveSession>) {
        if let Some(live) = self.services.as_ref().and_then(|s| s.live.clone())
            && recording.ptr_eq(&Arc::downgrade(&live))
        {
            self.receive_passages(&live);
        }
    }

    /// Plain text supplied by the desktop rehearsal, without a device clock.
    fn update_transcript(&mut self, segment: &str) {
        let paused = self.services.as_ref().map(|s| s.paused_transcript.as_str()).unwrap_or_default();
        let segment = segment.trim();
        let sep = if paused.is_empty() || segment.is_empty() { "" } else { "\n\n" };
        if self.state.transcript.strip_prefix(paused).and_then(|s| s.strip_prefix(sep)) == Some(segment) {
            return;
        }
        let before = std::mem::replace(&mut self.state.transcript, format!("{paused}{sep}{segment}").into());
        let marks = Arc::unwrap_or_clone(std::mem::take(&mut self.state.heard_at));
        self.state.heard_at = crate::model::heard_marks(marks, &before, &self.state.transcript, commit_bird_core::history::now_ms()).into();
        if let Some(c)=self.checkpoint.as_mut(){
            if let Some(rest)=self.state.transcript.strip_prefix(before.as_ref()){
                c.review.append_plain(rest);
            } else if c.review.generation==0{
                c.review=commit_bird_core::review::Review::legacy(&c.id,&self.state.transcript);
            }
        }
        self.checkpoint_transcript();
        self.sync_account();
    }

    /// For the off-screen checks, where nobody speaks.
    pub fn heard(&mut self, segment: &str, cx: &mut Context<Self>) {
        if self.state.access.locked() { return; }
        self.update_transcript(segment);
        cx.notify();
    }

    /// Listening did not start, or stopped by itself: the main window says so until it works again.
    fn listening_failed(&mut self, message: String, cx: &mut Context<Self>) {
        self.state.listen_problem = message.clone();
        self.send_state(Status::Error, message, None, cx);
    }

    fn begin_session(&mut self) {
        if self.state.session_started_at.is_some() {
            return;
        }
        // Pin even the default source so a preferences change cannot switch inputs on resume.
        self.state.meeting_audio = Some(self.state.audio_source());
        self.state.workbench.listening_workspace = Some(self.state.workbench.listening_destination().id);
        self.checkpoint = Some(crate::meetings::Checkpoint::default());
        self.state.session_started_at = Some(Instant::now());
        self.state.listening_status = Default::default();
        self.state.latest_reply.clear();
        self.state.reply_edit = Default::default();
        self.state.conversation.clear();
        let s = self.svc();
        s.session_started_ms = Some(commit_bird_core::history::now_ms());
        s.paused_transcript.clear();
        s.context_starts_at = 0;
    }

    /// Reconfigure a meeting in place. Changing devices never archives the meeting,
    /// resets its transcript or creates a new transcription worker.
    pub fn route_audio(&mut self, source: AudioSource, devices: commit_bird_platform::audio::Selection,
                       retry: Option<commit_bird_core::CaptureDevice>, cx: &mut Context<Self>) -> Result<(), String> {
        if self.started && self.state.listening && retry.is_some() { self.recheck_capture_access(cx); }
        if self.state.work_locked() || self.capture_access.is_cancelled() { return Err("Check device access before retrying audio.".into()); }
        if self.state.busy { return Err("Wait for the current action to finish.".into()); }
        if self.state.listening {
            let monitor = self.auto_answer_for(source);
            let svc = self.services.as_mut().ok_or("Audio capture is unavailable.")?;
            let capture = svc.capture.as_mut().ok_or("Audio capture is unavailable.")?;
            capture.switch(source, &devices, retry)?;
            if source != self.state.audio_source() {
                self.quiet.cancel();
                self.pending_quiet = None;
                if let Some(live) = &svc.live {
                    live.set_source(source, monitor);
                }
            }
        }
        self.state.meeting_audio = Some(source);
        self.audio_devices = devices;
        cx.notify();
        Ok(())
    }

    /// `toggleCapture` + `toggleLiveListening`.
    fn toggle_capture(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        if self.cancel_capture_start(cx) { return; }
        if self.state.busy {
            return;
        }
        if self.listening() {
            return self.stop_listening(false, cx);
        }
        self.start_capture(false, cx);
    }

    /// A start-only action. A second click must never stop an open session or
    /// cancel a pending macOS permission prompt.
    fn start_interview(&mut self, cx: &mut Context<Self>) {
        if self.state.busy || self.state.session_open() || self.listening() || self.stealth_transition || self.state.stealth {
            return;
        }
        if !self.state.stealth_available {
            return self.notify_user("Set an available Stealth shortcut in Settings before starting an interview.", true, cx);
        }
        if let Err(error) = self.assert_agent_ready().and_then(|_| self.svc().provider().map(|_| ())) {
            return self.notify_user(error, true, cx);
        }
        self.start_capture(true, cx);
    }

    fn use_interview_settings(&mut self) {
        let mode = "interview".to_owned();
        self.state.selected_mode.clone_from(&mode);
        self.interview = Some(Interview {
            mode,
            previous_audio: self.state.meeting_audio.replace(AudioSource::System),
            previous_devices: self.audio_devices.clone(),
        });
    }

    fn restore_meeting_settings(&mut self) {
        // Leave Stealth under the user's control while screen sharing may continue.
        if let Some(interview) = self.interview.take() {
            self.state.meeting_audio = interview.previous_audio;
            self.audio_devices = interview.previous_devices;
            self.state.selected_mode = self.svc().modes.active().id;
        } else {
            self.state.meeting_audio = None;
            self.audio_devices = Default::default();
        }
    }

    fn start_capture(&mut self, interview: bool, cx: &mut Context<Self>) {
        if self.state.workbench.room.active().is_some() {
            return self.notify_user(crate::rooms::IN_A_ROOM, true, cx);
        }
        let source = if interview { AudioSource::System } else { self.state.audio_source() };
        if source != AudioSource::System && !crate::readiness::mic_supported() {
            return self.listening_failed(crate::readiness::MIC_LIMIT.into(), cx);
        }
        if self.state.local_transcription() && !self.state.speech.can_start() {
            return self.listening_failed(self.state.speech.hint().into(), cx);
        }
        let s = self.svc();
        let check = (|| -> Result<_, String> {
            if !commit_bird_core::config::missing_transcription_keys(&s.env)?.is_empty() {
                return Err("Add your transcription API key in Settings.".into());
            }
            if source != AudioSource::System {
                let status = commit_bird_platform::permissions::microphone_status();
                if matches!(status, commit_bird_platform::permissions::PermissionStatus::Denied | commit_bird_platform::permissions::PermissionStatus::Restricted) {
                    return Err(commit_bird_platform::permissions::MICROPHONE_DENIED_MESSAGE.into());
                }
            }
            Ok((s.transcriber()?, source))
        })();
        let (transcriber, source) = match check {
            Ok(v) => v,
            Err(e) => return self.listening_failed(e, cx),
        };
        self.state.listen_problem.clear();
        if !interview {
            let hint = self.listening_hint();
            self.send_state(Status::Recording, format!("Listening… {hint}"), None, cx);
        }
        self.state.busy = true;
        cx.notify();

        let (tx, rx) = std::sync::mpsc::channel();
        crate::timing::listening(&tx);
        #[cfg(target_os = "macos")]
        {
            let selection = self.audio_devices.clone();
            let cancel = CancellationToken::new();
            self.audio_start = Some(cancel.clone());
            let worker_cancel = cancel.clone();
            let preparing = transcriber.clone();
            let prepare_cancel = cancel.clone();
            let ready = self.svc().runtime.spawn(async move { preparing.prepare(prepare_cancel).await });
            // ScreenCaptureKit can wait for a native permission prompt. Keep the
            // application responsive while SpeechAnalyzer prepares local assets
            // and ScreenCaptureKit starts, including the hotkey that cancels startup.
            let opening = cx.background_executor().spawn(async move {
                ready.await.map_err(|e| format!("Could not prepare transcription: {e}"))??;
                commit_bird_platform::audio::start_selected_cancellable(source, &selection, tx, || worker_cancel.is_cancelled())
            });
            cx.spawn(async move |this, cx| {
                let capture = opening.await;
                if cancel.is_cancelled() { return; }
                let _ = this.update(cx, |store, cx| {
                    store.audio_start = None;
                    store.capture_started(capture, rx, source, transcriber, interview, cx);
                });
            }).detach();
        }
        #[cfg(not(target_os = "macos"))]
        {
            let capture = commit_bird_platform::audio::start_selected(source, &self.audio_devices, tx);
            self.capture_started(capture, rx, source, transcriber, interview, cx);
        }
    }

    #[cfg(target_os = "macos")]
    fn cancel_capture_start(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(cancel) = self.audio_start.take() else { return false; };
        cancel.cancel();
        self.state.busy = false;
        self.show_stopped_recording(cx);
        true
    }

    fn capture_started(&mut self, capture: Result<commit_bird_platform::audio::CaptureHandle, String>,
        rx: std::sync::mpsc::Receiver<commit_bird_core::AudioFrame>, source: AudioSource,
        transcriber: Arc<dyn commit_bird_ai::live::Transcribe>, interview: bool, cx: &mut Context<Self>) {
        if self.state.workbench.room.active().is_some() {
            self.state.busy = false;
            return self.listening_failed(crate::rooms::IN_A_ROOM.into(), cx);
        }
        let mut capture = match capture {
            Ok(c) => c,
            Err(e) => {
                self.state.busy = false;
                return self.listening_failed(e, cx);
            }
        };
        if interview {
            // Keep permission prompts visible. Only commit the temporary settings
            // after both native audio and the normal Stealth protections succeed.
            if !self.state.stealth {
                self.toggle_stealth(cx);
            }
            if !self.state.stealth {
                capture.stop();
                self.state.busy = false;
                cx.notify();
                return;
            }
            self.use_interview_settings();
            self.overlay_suppressed = false;
            let key = crate::ui::overlay_kit::shortcut_chip(&self.state.setting("STEALTH_HOTKEY"));
            let hint = self.listening_hint();
            self.send_state(Status::Recording, format!("Interview · System audio · Auto-answer on\n{key} restores the app. {hint}"), None, cx);
        }
        let paused = self.svc().paused_transcript.clone();
        self.quiet.cancel();
        self.answered_through = if self.state.session_started_at.is_none() { 0 } else { paused.len() };
        self.state.transcript = if self.state.session_started_at.is_none() { String::new() } else { paused }.into();
        if self.state.transcript.is_empty() { self.state.heard_at = Default::default(); }
        let auto_answer = self.auto_answer_enabled();
        let (session, mut events) = {
            let _guard = self.svc().runtime.enter();
            let options = LiveOptions { monitor_activity: auto_answer, ..LiveOptions::default() };
            LiveSession::start_with(rx, source, transcriber, options)
        };
        let session = Arc::new(session);
        let current = Arc::downgrade(&session);
        let s = self.svc();
        s.capture = Some(capture);
        s.live = Some(session);
        self.begin_session();
        let elapsed = self.state.meeting_seconds();
        if let Some(c)=&mut self.checkpoint{
            c.seen=0;
            c.offset=self.state.session_started_at.map_or(0,|at|at.elapsed().as_millis() as u64);
        }
        self.state.listening_status.resume(elapsed);
        self.checkpoint_transcript();
        self.state.listening = true;
        self.state.calls.consumed();
        self.watch_listening(current.clone(), cx);
        self.state.busy = false;
        cx.notify();
        // Live transcript and unexpected stops (`onTranscript`, `onUnexpectedExit`).
        let (etx, erx) = async_channel::unbounded();
        self.svc().runtime.spawn(async move {
            while let Some(event) = events.recv().await {
                if etx.send(event).await.is_err() {
                    break;
                }
            }
        });
        cx.spawn(async move |this, cx| {
            while let Ok(event) = erx.recv().await {
                let alive = this.update(cx, |store, cx| {
                    if !store.services.as_ref().and_then(|s| s.live.as_ref()).is_some_and(|live| current.ptr_eq(&Arc::downgrade(live))) {
                        return;
                    }
                    match event {
                        LiveEvent::Transcript(_) => {
                            let at = store.state.meeting_seconds();
                            store.state.listening_status.confirmed(at);
                            store.receive_current(&current);
                        }
                        LiveEvent::Activity => return store.heard_activity(cx),
                        LiveEvent::Error(_) if !store.state.listening => return, // Final flush owns this result.
                        LiveEvent::Error(message) => {
                            store.quiet.cancel();
                            let at = store.state.meeting_seconds();
                            store.state.listening_status.transcription_failed(at, &message);
                            store.checkpoint_transcript();
                            let transcript = store.state.transcript.to_string();
                            store.svc().paused_transcript = transcript;
                            store.teardown_capture();
                            store.listening_failed(message, cx);
                        }
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// The window and overlay may both be closed. Observe the active session
    /// once at the store, never from individual views or a device test.
    fn watch_listening(&self, current: std::sync::Weak<LiveSession>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut second = None;
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let keep = this.update(cx, |store, cx| {
                    use commit_bird_core::CaptureDevice::{Microphone, System};
                    let Some(s) = store.services.as_ref() else { return false };
                    let (Some(capture), Some(live)) = (&s.capture, &s.live) else { return false };
                    if !store.state.listening || !current.ptr_eq(&Arc::downgrade(live)) { return false; }
                    let at = store.state.meeting_seconds();
                    let source = store.state.audio_source();
                    let inputs = [Microphone, System].map(|kind| capture.input(kind).map(|meter| meter.read()));
                    let request = if store.state.live { live.request_age() } else { None };
                    let events=store.state.listening_status.event_version();
                    let changed = store.state.listening_status.observe(at, source, inputs, request);
                    if changed && events!=store.state.listening_status.event_version(){
                        store.checkpoint_transcript();
                    }
                    if changed || second != Some(at) {
                        second = Some(at);
                        cx.notify();
                    }
                    true
                });
                if !matches!(keep, Ok(true)) { break }
            }
        }).detach();
    }

    /// A native picker can outlive a denial and a subsequent grant. Only the
    /// action that obtained this token may use its result. A routine recheck
    /// that confirms access leaves it valid.
    pub(crate) fn device_action(&self) -> Option<CancellationToken> {
        (!self.state.work_locked()).then(|| self.capture_access.child_token())
    }

    pub(crate) fn invalidate_capture_access(&mut self) {
        std::mem::take(&mut self.capture_access).cancel();
        self.pending_quiet = None;
        self.quiet.cancel();
    }

    /// A normal pause waits for a final transcription. On revocation, stop
    /// the input immediately even if a question or a flush is still pending.
    pub(crate) fn suspend_capture(&mut self, cx: &mut Context<Self>) {
        self.invalidate_capture_access();
        #[cfg(target_os = "macos")]
        self.cancel_capture_start(cx);
        if let Some(live) = self.svc().live.clone() {
            self.receive_passages(&live);
            let at = self.state.meeting_seconds();
            self.state.listening_status.failed(at, true);
            self.teardown_capture();
            self.checkpoint_transcript();
            self.svc().paused_transcript = self.state.transcript.to_string();
            self.show_stopped_recording(cx);
        }
    }

    fn teardown_capture(&mut self) {
        let s = self.svc();
        if let Some(mut c) = s.capture.take() {
            c.stop();
        }
        if let Some(live) = s.live.take() {
            s.runtime.spawn(async move { live.stop().await });
        }
        self.state.listening = false;
    }

    /// `stopListening(pause)`: flush the last words, stop, and archive unless pausing.
    /// The window stays open until the transcription worker has flushed and
    /// the meeting has actually been saved. Terminal confirmation still applies.
    pub(crate) fn finish_and_quit(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        self.cancel_capture_start(cx);
        if self.state.busy && self.state.session_open() {
            self.notify_user("Wait for the current action to finish before quitting.", false, cx);
        } else if self.listening() {
            self.finish_audio(false, true, cx);
        } else if self.archive_session(true, cx) {
            self.ask_quit(cx);
        }
    }

    pub(crate) fn stop_listening(&mut self, pause: bool, cx: &mut Context<Self>) {
        self.finish_audio(pause, false, cx);
    }

    fn finish_audio(&mut self, pause: bool, quitting: bool, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        if self.cancel_capture_start(cx) {
            if !pause { self.end_paused_session(cx); }
            return;
        }
        self.quiet.cancel();
        if self.state.busy {
            return;
        }
        let Some(live) = self.svc().live.clone() else {
            if !pause {
                self.end_paused_session(cx);
            }
            return;
        };
        self.state.busy = true;
        if let Some(capture) = self.svc().capture.as_mut() { capture.stop_inputs(); }
        self.state.listening = false;
        let at = self.state.meeting_seconds();
        self.state.listening_status.stop(at, pause);
        self.checkpoint_transcript();
        cx.notify();
        let access = self.capture_access.clone();
        let current = Arc::downgrade(&live);
        let flush = self.svc().runtime.spawn(async move {
            let text = live.flush_and_transcript().await;
            live.stop().await;
            text
        });
        cx.spawn(async move |this, cx| {
            let result = flush.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |store, cx| {
                if access.is_cancelled() {
                    store.state.busy = false;
                    cx.notify();
                    return;
                }
                let Some(live) = store.svc().live.clone().filter(|live| current.ptr_eq(&Arc::downgrade(live))) else { return };
                store.svc().capture = None;
                store.svc().live = None;
                store.state.listening_status.save = crate::listening::Save::None;
                store.receive_passages(&live);
                store.checkpoint_transcript();
                let transcript = store.state.transcript.to_string();
                store.svc().paused_transcript = transcript;
                store.state.busy = false;
                let failed = matches!(&result, Err(e) if e != commit_bird_ai::live::NOT_LISTENING_MESSAGE && e != commit_bird_ai::live::STOPPED_MESSAGE);
                if failed && let Err(error) = &result {
                    let at = store.state.meeting_seconds();
                    store.state.listening_status.transcription_failed(at, error);
                    store.state.listen_problem = store.state.listening_status.transcription_issue()
                        .unwrap_or("Transcription stopped. Some speech may be missing.").to_owned();
                }
                let saved = !pause && !(failed && quitting) && store.archive_session(quitting, cx);
                match result {
                    Err(e) if e != commit_bird_ai::live::NOT_LISTENING_MESSAGE && e != commit_bird_ai::live::STOPPED_MESSAGE => store.send_state(Status::Error, e, None, cx),
                    _ => store.show_stopped_recording(cx),
                }
                if quitting && saved { store.ask_quit(cx); }
                cx.notify();
            });
        })
        .detach();
    }

    fn show_stopped_recording(&mut self, cx: &mut Context<Self>) {
        let o = self.state.overlay.clone();
        if matches!(o.status, Status::Answer | Status::Error) {
            self.send_state(o.status, o.text, o.label.as_deref(), cx);
        } else if !self.state.latest_reply.is_empty() {
            let reply = self.state.latest_reply.clone();
            self.send_state(Status::Answer, reply, None, cx);
        } else {
            self.send_state(Status::Idle, "Recording stopped. Commit Bird is ready when you are.", None, cx);
        }
    }

    fn end_paused_session(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        self.cancel_capture_start(cx);
        if self.state.busy || self.state.session_started_at.is_none() {
            return;
        }
        self.archive_session(false, cx);
    }

    /// `archiveSession`: save the transcript, then ask for meeting notes.
    fn archive_session(&mut self, quitting: bool, cx: &mut Context<Self>) -> bool {
        if self.state.session_started_at.is_none() {
            return true;
        }
        let transcript = self.state.transcript.trim().to_string();
        let started = self.svc().session_started_ms.unwrap_or_else(commit_bird_core::history::now_ms);
        if !transcript.is_empty() || self.checkpoint.as_ref().is_some_and(|c|c.review.generation>0) {
            let elapsed=self.state.meeting_seconds();
            self.state.listening_status.close(elapsed);
            let workspace = self.state.workbench.listening_workspace.clone();
            if let Err(e) = self.link_capture_owner() {
                self.state.listening_status.save = crate::listening::Save::Failed;
                self.notify_user(format!("Could not save the meeting account. Keep this recording open and retry End. {e}"), true, cx);
                return false;
            }
            let ended = crate::meetings::Ended { started, transcript, workspace, ..Default::default() };
            // Avoid sending a request that immediate shutdown would abandon. If
            // terminal confirmation can still be cancelled, process normally.
            let defer = self.state.access.locked() || (quitting && self.quits_immediately());
            match self.archive_meeting(ended, defer, self.checkpoint.as_ref().map(|c| c.id.clone()), cx) {
                Ok(meeting) => {
                    if !self.state.heard_at.is_empty() {
                        let marks = self.state.heard_at.as_slice();
                        let result = self
                            .services
                            .as_ref()
                            .unwrap()
                            .history
                            .time_file(&meeting.id)
                            .and_then(|file| commit_bird_core::history::write_private_json(&file, &(started, marks)));
                        if let Err(e) = result {
                            self.notify_user(format!("Transcript saved without timestamps. {e}"), true, cx);
                        }
                    }
                    self.state.listening_status.save = crate::listening::Save::Saved(meeting.id.clone());
                    cx.emit(StoreEvent::MeetingArchived(meeting.id))
                },
                Err(e) => {
                    self.state.listening_status.save = crate::listening::Save::Failed;
                    self.notify_user(format!("Transcript not saved. Retry End. {e}"), true, cx);
                    return false;
                }
            }
        }
        let at = self.state.meeting_seconds();
        self.state.listening_status.close(at);
        self.close_checkpoint();
        self.svc().session_started_ms = None;
        self.state.session_started_at = None;
        self.state.workbench.listening_workspace = None;
        self.restore_meeting_settings();
        self.state.listen_problem.clear();
        self.svc().paused_transcript.clear();
        true
    }

    /// For the off-screen checks: a meeting where this was said, without opening a sound device.
    pub(crate) fn hold_meeting(&mut self, words: &str, cx: &mut Context<Self>) {
        if !self.state.work_locked() && self.services.is_some() && !self.state.session_open() && !self.state.busy {
            self.begin_session();
            self.state.transcript = words.into();
            self.archive_session(false, cx);
            cx.notify();
        }
    }

    /// The last step of the app, also when Windows shuts down: the open meeting first, then the
    /// terminal layout. Detach only if the tabs can be reached again.
    pub fn end_on_quit(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(cancel) = self.audio_start.take() { cancel.cancel(); }
        self.save_on_quit();
        self.save_room_on_quit();
        if self.save_sessions() && self.keep_terminals {
            self.detach_terminals();
        } else {
            self.end_terminals();
        }
        // Some milliseconds each. The files of a question must not outlive the app.
        crate::codex::end_all(Duration::from_secs(2));
    }

    /// `before-quit`: keep a transcript that was never archived.
    pub fn save_on_quit(&mut self) {
        let transcript = self.state.transcript.trim().to_string();
        if self.state.session_started_at.is_none() || (transcript.is_empty() && self.checkpoint.as_ref().is_none_or(|c|c.review.generation==0)) || self.link_capture_owner().is_err() {
            return;
        }
        let review=self.capture_review();
        let Some(s) = self.services.as_mut() else { return };
        let started = s.session_started_ms.take().unwrap_or_else(commit_bird_core::history::now_ms);
        let saved = match &self.checkpoint {
            Some(c) => s.history.save_reviewed(&c.id,None, started, commit_bird_core::history::now_ms(), &transcript,review.as_ref(),|_|Ok(())),
            None => s.history.add(started, &transcript),
        };
        if let Ok(meeting) = saved {
            if !self.state.heard_at.is_empty() {
                let _ = s
                    .history
                    .time_file(&meeting.id)
                    .and_then(|file| commit_bird_core::history::write_private_json(&file, &(started, self.state.heard_at.as_slice())));
            }
            let workspace = self.state.workbench.listening_workspace.clone();
            self.defer_work(&meeting, workspace.as_deref());
            self.close_checkpoint();
        }
        self.state.session_started_at = None;
        self.state.workbench.listening_workspace = None;
        self.state.meeting_audio = None;
    }

    // ---------- chat ----------

    pub(crate) fn assert_agent_ready(&mut self) -> Result<(), String> {
        if self.state.busy {
            return Err("Wait for the current action to finish.".into());
        }
        if !commit_bird_core::config::missing_agent_keys(&self.svc().env)?.is_empty() {
            return Err("Add your AI provider key in Settings.".into());
        }
        Ok(())
    }

    // ---------- auto-answer ----------

    /// `AUTO_ANSWER` works on system audio only.
    fn auto_answer_for(&self, source: AudioSource) -> bool {
        source == AudioSource::System && (self.interview.is_some() || self.state.setting("AUTO_ANSWER") == "on")
    }

    pub(crate) fn auto_answer_enabled(&self) -> bool {
        self.auto_answer_for(self.state.audio_source())
    }

    /// `autoAnswerMode`: interview templates and custom modes.
    fn auto_answer_mode(&self) -> bool {
        self.state.active_mode().is_some_and(|mode| mode.group.as_deref() == Some(commit_bird_core::modes::LOOKING_FOR_WORK) || !mode.built_in)
    }

    fn may_answer(&self, turn: u64) -> bool {
        self.quiet.is_current(turn) && self.listening() && self.auto_answer_mode()
    }

    /// `transcription.onActivity`: wait for the speaker to finish.
    fn heard_activity(&mut self, cx: &mut Context<Self>) {
        if !self.auto_answer_enabled() {
            return;
        }
        let turn = self.quiet.activity();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(auto_answer::QUIET).await;
            let _ = this.update(cx, |s, cx| s.answer_after_pause(turn, cx));
        })
        .detach();
    }

    /// Answers a pause that came while something else was running (`setBusy(false)`).
    pub fn resume_quiet_turn(&mut self, cx: &mut Context<Self>) {
        if !self.state.busy
            && let Some(turn) = self.pending_quiet.take()
        {
            self.answer_after_pause(turn, cx);
        }
    }

    /// `answerAfterPause`.
    fn answer_after_pause(&mut self, turn: u64, cx: &mut Context<Self>) {
        if !self.may_answer(turn) || self.state.session_started_at.is_none() {
            return;
        }
        if self.state.busy {
            self.pending_quiet = Some(turn);
            return;
        }
        let Some(live) = self.svc().live.clone() else { return };
        let recording = Arc::downgrade(&live);
        let flush = self.svc().runtime.spawn(async move { live.flush_and_transcript().await });
        cx.spawn(async move |this, cx| {
            let result = flush.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |s, cx| {
                match result {
                    Ok(_) => (),
                    Err(e) if s.quiet.is_current(turn) => return s.send_state(Status::Error, e, None, cx),
                    Err(_) => return,
                };
                if !s.may_answer(turn) {
                    return;
                }
                if s.state.busy {
                    s.pending_quiet = Some(turn);
                    return;
                }
                s.receive_current(&recording);
                cx.notify();
                let from = s.answered_through.max(s.svc().context_starts_at);
                let prompt = slice_from(&s.state.transcript, from).trim().to_string();
                if auto_answer::is_acknowledgment(&prompt) {
                    s.answered_through = s.state.transcript.len();
                } else if auto_answer::is_interview_prompt(&prompt) {
                    s.ask(prompt, false, false, Some(turn), cx);
                }
            });
        })
        .detach();
    }

    /// `runChat`.
    fn run_chat(&mut self, question: String, use_screen: bool, smart: bool, cx: &mut Context<Self>) {
        self.ask(question, use_screen, smart, None, cx);
    }

    /// `runChat`, for the user or for the pause `turn` (whose words are already transcribed).
    fn ask(&mut self, question: String, use_screen: bool, smart: bool, turn: Option<u64>, cx: &mut Context<Self>) {
        if self.state.busy || turn.is_some_and(|turn| !self.quiet.is_current(turn)) {
            return;
        }
        if let Err(e) = self.assert_agent_ready() {
            self.send_state(Status::Error, e.clone(), None, cx);
            cx.emit(StoreEvent::ChatDone { question, ok: false });
            return;
        }
        let provider = match self.svc().provider() {
            Ok(p) => p,
            Err(e) => return self.send_state(Status::Error, e, None, cx),
        };
        let cancel = self.capture_access.child_token();
        self.svc().chat_cancel = Some(cancel.clone());
        self.state.chat_active = true;
        self.state.busy = true;
        let previous_reply = self.state.latest_reply.clone();
        let mode = self.meeting_mode();
        let reference = match self.svc().context.agent_context(mode.reference_ids.as_deref()) {
            Ok(r) => r,
            Err(e) => return self.finish_chat_error(e, &question, cx),
        };
        let history: Vec<ChatTurn> = self.state.conversation.iter().map(|t| ChatTurn { question: t.question.clone(), answer: t.answer.clone() }).collect();
        let language = self.svc().output_language();
        let live = self.svc().live.clone().filter(|_| turn.is_none());
        let handle = self.svc().runtime.handle().clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            // Screen context: hide our windows, capture, restore (`withWindowsHidden`).
            let mut screenshot = None;
            if use_screen {
                let restore = cx.update(hide_windows_for_capture);
                cx.background_executor().timer(Duration::from_millis(100)).await;
                if cancel.is_cancelled() {
                    cx.update(|cx| restore_windows_after_capture(restore, cx));
                    let _ = this.update(cx, |s, cx| s.finish_chat_cancelled(previous_reply, &question, cx));
                    return;
                }
                win::flush_composition();
                // AppKit display enumeration stays on the foreground thread.
                // The utility, decoding and PNG scaling run off the event loop.
                let bounds = context_display_bounds();
                let shot = cx.background_executor().spawn(async move {
                    let image = commit_bird_platform::screen::capture_rect_rgba(bounds?)?;
                    commit_bird_platform::screen::scaled_png(&image, commit_bird_platform::screen::CONTEXT_MAX_SIDE)
                }).await;
                cx.update(|cx| restore_windows_after_capture(restore, cx));
                match shot {
                    Ok(png) => screenshot = Some(png),
                    Err(e) => {
                        let _ = this.update(cx, |s, cx| s.finish_chat_error(e, &question, cx));
                        return;
                    }
                }
            }
            if cancel.is_cancelled() {
                let _ = this.update(cx, |s, cx| s.finish_chat_cancelled(previous_reply, &question, cx));
                return;
            }
            // Flush the latest words before asking (`transcription.flushAndTranscript()`).
            if let Some(live) = live.filter(|l| l.active()) {
                let recording = Arc::downgrade(&live);
                match handle.spawn(async move { live.flush_and_transcript().await }).await.map_err(|e| e.to_string()).and_then(|r| r) {
                    Ok(_) => {
                        if !cancel.is_cancelled() { let _ = this.update(cx, |s, _| s.receive_current(&recording)); }
                    }
                    Err(e) => {
                        let _ = this.update(cx, |s, cx| if cancel.is_cancelled() { s.finish_chat_cancelled(previous_reply, &question, cx) } else { s.finish_chat_error(e, &question, cx) });
                        return;
                    }
                }
            }
            if cancel.is_cancelled() {
                let _ = this.update(cx, |s, cx| s.finish_chat_cancelled(previous_reply, &question, cx));
                return;
            }
            let prepared = this.update(cx, |s, cx| {
                let transcript = s.state.transcript.clone();
                let starts_at = s.svc().context_starts_at;
                let in_session = s.state.session_started_at.is_some();
                // Without a typed question, the words since the last answer are the question.
                let spoken = if in_session { utf16_suffix(slice_from(&transcript, starts_at.max(s.answered_through)).trim(), 8_000).to_string() } else { String::new() };
                let asked = if !question.is_empty() {
                    question.clone()
                } else if use_screen {
                    String::new()
                } else {
                    spoken
                };
                s.send_state(Status::Thinking, "Thinking…", Some("Ask AI"), cx);
                (transcript.len(), asked, in_session.then(|| slice_from(&transcript, starts_at)))
            });
            let Ok((transcript_end, asked, transcript)) = prepared else { return };
            let input = AskInput {
                question: asked.clone(),
                transcript,
                history: Some(history),
                mode: Some(mode.instructions.clone()),
                reference,
                screenshot,
                archive: false,
                smart,
                language,
            };
            let req = request::ask_with_context_request(&input);
            let (tx, rx) = async_channel::unbounded::<String>();
            let job_cancel = cancel.clone();
            let job = handle.spawn(async move { provider.answer(&req, &mut move |full: &str| drop(tx.try_send(full.to_string())), job_cancel).await });
            while let Ok(full) = rx.recv().await {
                if cancel.is_cancelled() {
                    continue;
                }
                let _ = this.update(cx, |s, cx| s.send_state(Status::Answer, full, Some("Ask AI"), cx));
            }
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |s, cx| {
                if cancel.is_cancelled() {
                    return s.finish_chat_cancelled(previous_reply, &question, cx);
                }
                match result {
                    Ok(answer) if !answer.is_empty() => {
                        s.answered_through = transcript_end;
                        let asked = if !asked.is_empty() {
                            asked
                        } else if use_screen {
                            "Ask about my screen".into()
                        } else {
                            "Ask about this session".into()
                        };
                        let keep = s.state.conversation.len().saturating_sub(15);
                        s.state.conversation.drain(..keep);
                        s.state.reply_edit = Default::default();
                        s.state.conversation.push(Turn { question: asked, answer: answer.clone() });
                        s.send_state(Status::Answer, answer, Some("Ask AI"), cx);
                        s.end_chat();
                        cx.emit(StoreEvent::ChatDone { question: question.clone(), ok: true });
                    }
                    Ok(_) => s.finish_chat_error("The provider did not return a response.".into(), &question, cx),
                    Err(e) => s.finish_chat_error(e, &question, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn end_chat(&mut self) {
        self.state.busy = false;
        self.state.chat_active = false;
        if let Some(s) = self.services.as_mut() {
            s.chat_cancel = None;
        }
    }

    fn finish_chat_error(&mut self, message: String, question: &str, cx: &mut Context<Self>) {
        self.end_chat();
        self.send_state(Status::Error, message, None, cx);
        cx.emit(StoreEvent::ChatDone { question: question.into(), ok: false });
    }

    fn finish_chat_cancelled(&mut self, previous_reply: String, question: &str, cx: &mut Context<Self>) {
        self.end_chat();
        self.state.latest_reply = previous_reply;
        self.send_state(Status::Idle, "Response stopped.", Some("Ask AI"), cx);
        cx.emit(StoreEvent::ChatDone { question: question.into(), ok: false });
    }

    // ---------- screenshots ----------

    /// `runScreenshot`: region (`captureRegion`) or full primary display.
    fn run_screenshot(&mut self, full: bool, cx: &mut Context<Self>) {
        if self.state.busy {
            return;
        }
        if !commit_bird_core::config::missing_agent_keys(&self.svc().env).map(|m| m.is_empty()).unwrap_or(false) {
            return self.send_state(Status::Error, "Add your API keys in Commit Bird → Settings to get started.", None, cx);
        }
        let provider = match self.svc().provider() {
            Ok(p) => p,
            Err(e) => return self.send_state(Status::Error, e, None, cx),
        };
        let access = self.capture_access.clone();
        let overlay_was_visible = self.state.overlay_visible;
        self.set_overlay_visible(false, cx);
        self.state.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(80)).await;
            if access.is_cancelled() {
                let _ = this.update(cx, |s, cx| { s.state.busy = false; cx.notify(); });
                return;
            }
            let restore = cx.update(hide_windows_for_capture);
            // The original's capture starts a process, which gives the windows time to go.
            cx.background_executor().timer(Duration::from_millis(100)).await;
            if access.is_cancelled() {
                cx.update(|cx| restore_windows_after_capture(restore, cx));
                let _ = this.update(cx, |s, cx| { s.state.busy = false; cx.notify(); });
                return;
            }
            win::flush_composition();
            #[cfg(target_os = "macos")]
            let png = cx.background_executor().spawn(async move {
                commit_bird_platform::screen::capture_screenshot(full)
            }).await;
            #[cfg(not(target_os = "macos"))]
            let png: Result<Option<Vec<u8>>, String> = if full {
                commit_bird_platform::screen::primary_display_png().map(Some).map_err(|_| "Could not capture the primary display. Check Screen Recording permission.".to_string())
            } else {
                match crate::win::primary_screenshot() {
                    Some(shot) => {
                        let selector = access.child_token();
                        let rx = cx.update(|cx| crate::ui::region::open(shot, selector.clone(), cx));
                        let selected = rx.recv().await.ok().flatten();
                        selector.cancel();
                        Ok(selected)
                    }
                    None => Err("Could not capture the screen.".into()),
                }
            };
            cx.update(|cx| restore_windows_after_capture(restore, cx));
            if access.is_cancelled() {
                let _ = this.update(cx, |s, cx| { s.state.busy = false; cx.notify(); });
                return;
            }
            let png = match png {
                Ok(Some(png)) => png,
                Ok(None) => {
                    let _ = this.update(cx, |s, cx| {
                        s.state.busy = false;
                        if overlay_was_visible && !s.overlay_suppressed {
                            s.set_overlay_visible(true, cx);
                        }
                        cx.notify();
                    });
                    return;
                }
                Err(e) => {
                    let _ = this.update(cx, |s, cx| {
                        s.state.busy = false;
                        s.send_state(Status::Error, e, None, cx);
                    });
                    return;
                }
            };
            let _ = this.update(cx, |s, cx| s.answer_screenshot(png, full, provider, cx));
        })
        .detach();
    }

    /// The part of `runScreenshot` after the capture.
    fn answer_screenshot(&mut self, png: Vec<u8>, full: bool, provider: Arc<dyn commit_bird_ai::service::AgentProvider>, cx: &mut Context<Self>) {
        if self.state.access.locked() { self.state.busy = false; cx.notify(); return; }
        let access = self.capture_access.clone();
        self.send_state(Status::Thinking, "Reading the screenshot…", None, cx);
        let mode = self.meeting_mode();
        let reference = match self.svc().context.agent_context(mode.reference_ids.as_deref()) {
            Ok(reference) => reference,
            Err(e) => {
                self.state.busy = false;
                return self.send_state(Status::Error, e, None, cx);
            }
        };
        let req = if full {
            request::full_screenshot_request(&png, &reference, Some(&mode.instructions))
        } else {
            request::screenshot_request(&png, &reference, Some(&mode.instructions))
        };
        let handle = self.svc().runtime.handle().clone();
        cx.spawn(async move |this, cx| {
            let (tx, rx) = async_channel::unbounded::<String>();
            let cancel = access.child_token();
            let job = handle.spawn(async move { provider.answer(&req, &mut move |full: &str| drop(tx.try_send(full.to_string())), cancel).await });
            while let Ok(text) = rx.recv().await {
                if access.is_cancelled() { continue; }
                let _ = this.update(cx, |s, cx| s.send_state(Status::Answer, text, None, cx));
            }
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |s, cx| {
                s.state.busy = false;
                if access.is_cancelled() { cx.notify(); return; }
                match result {
                    Ok(answer) => {
                        let text = if answer.is_empty() { "The request wasn't clear.".to_string() } else { answer };
                        let keep = s.state.conversation.len().saturating_sub(15);
                        s.state.conversation.drain(..keep);
                        s.state.reply_edit = Default::default();
                        s.state.conversation.push(Turn { question: "Solve the problem in my screenshot".into(), answer: text.clone() });
                        s.send_state(Status::Answer, text.clone(), None, cx);
                        crate::clipboard::copy(text, cx);
                    }
                    Err(e) => s.send_state(Status::Error, e, None, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Test automation only: a screenshot question about a PNG file, without capturing.
    pub fn ask_about_png(&mut self, png: Vec<u8>, cx: &mut Context<Self>) {
        match self.svc().provider() {
            Ok(provider) => {
                self.state.busy = true;
                self.answer_screenshot(png, true, provider, cx);
            }
            Err(e) => self.send_state(Status::Error, e, None, cx),
        }
    }

    // ---------- stealth and protection ----------

    /// `setStealthMode`.
    fn toggle_stealth(&mut self, cx: &mut Context<Self>) {
        if self.stealth_transition {
            return;
        }
        let enable = !self.state.stealth;
        if enable && !self.state.stealth_available {
            return self.send_state(Status::Error, "Configure an available stealth shortcut in Settings before enabling stealth mode.", None, cx);
        }
        self.stealth_transition = true;
        let protect = !self.state.screen_share_protection;
        if enable {
            if protect && let Err(e) = crate::windows::set_protection(true, cx) {
                self.stealth_transition = false;
                return self.notify_user(e, true, cx);
            }
            if let Err(mut e) = crate::windows::configure_stealth(true, cx) {
                if let Err(restore) = crate::windows::configure_stealth(false, cx) {
                    e.push_str(&format!(" {restore}"));
                }
                if protect && let Err(restore) = crate::windows::set_protection(false, cx) {
                    e.push_str(&format!(" {restore}"));
                }
                self.stealth_transition = false;
                return self.notify_user(e, true, cx);
            }
        } else {
            // A native failure must never lock the person out of their workspace.
            if let Err(e) = crate::windows::configure_stealth(false, cx) {
                self.notify_user(e, true, cx);
            }
            if protect && let Err(e) = crate::windows::set_protection(false, cx) {
                self.state.screen_share_protection = true;
                self.notify_user(e, true, cx);
            }
        }
        self.state.stealth = enable;
        cx.emit(StoreEvent::StealthChanged(enable));
        if enable {
            if self.state.overlay.status == Status::Hidden {
                let (stealth_key, hotkey) = {
                    let s = self.svc();
                    (crate::ui::overlay_kit::shortcut_chip(&s.shortcut("STEALTH_HOTKEY")), crate::ui::overlay_kit::shortcut_chip(&s.shortcut("HOTKEY")))
                };
                self.send_state(
                    Status::Idle,
                    format!("Stealth mode is on. {stealth_key} restores the app.\n{hotkey} starts or stops listening. Screen-share invisibility is not guaranteed."),
                    Some("Stealth"),
                    cx,
                );
            } else {
                let o = self.state.overlay.clone();
                self.send_state(o.status, o.text, o.label.as_deref(), cx);
            }
        } else {
            let o = self.state.overlay.clone();
            self.send_state(o.status, o.text, o.label.as_deref(), cx);
            cx.emit(StoreEvent::WorkspaceRequested);
        }
        self.stealth_transition = false;
    }

    // ---------- settings ----------

    /// `app-save-settings`.
    fn save_settings(&mut self, input: Vec<(String, String)>, workbench: Option<commit_bird_core::workbench::WorkbenchSettings>, cx: &mut Context<Self>) {
        if self.state.stealth {
            return self.notify_user("Turn off stealth mode before changing settings.", true, cx);
        }
        if self.state.busy || self.state.session_started_at.is_some() || self.listening() {
            return self.notify_user("Stop listening and wait for the current action before changing settings.", true, cx);
        }
        let json = serde_json::Value::Object(input.into_iter().map(|(k, v)| (k, serde_json::Value::String(v))).collect());
        let validated = match commit_bird_core::settings::validate_settings(&json) {
            Ok(v) => v,
            Err(e) => return self.notify_user(e, true, cx),
        };
        let previous: Env = self.svc().env.clone();
        // Register the new shortcuts first; roll back on failure.
        let mut trial = previous.clone();
        for (k, v) in &validated {
            trial.insert(k.clone(), v.clone());
        }
        // The Meeting focus shortcut must differ from every new shortcut, and the other way round.
        let workbench = match self.check_workbench_settings(workbench, &trial) {
            Ok(w) => w,
            Err(e) => return self.notify_user(e, true, cx),
        };
        // An existing OS shortcut conflict must not block unrelated setup.
        let shortcuts_changed = shortcuts::SHORTCUT_KEYS.iter().any(|key| {
            let effective = |env: &Env| env.get(*key).map(|s| s.trim().to_owned())
                .unwrap_or_else(|| commit_bird_core::settings::setting_default(key).unwrap_or("").into());
            effective(&trial) != effective(&previous)
        });
        let bindings = if shortcuts_changed { self.register_hotkeys_from(&trial) } else { Ok(()) };
        if let Err(e) = bindings.and_then(|()| self.try_focus_hotkey(workbench.as_ref())) {
            self.register_hotkeys(cx);
            return self.notify_user(e, true, cx);
        }
        let s = self.svc();
        let mut env = previous.clone();
        if let Err(e) = s.settings.save(&validated, &mut env) {
            self.register_hotkeys(cx);
            return self.notify_user(e, true, cx);
        }
        let s = self.svc();
        s.env = env;
        s.reset_provider();
        s.startup_error.clear();
        let auto = s.env.get("AUTO_LAUNCH").cloned().unwrap_or_default();
        // Isolated automation profiles must not change the user's login items.
        let login_error = if std::env::var_os("COMMIT_BIRD_DATA_DIR").is_none()
            && auto != previous.get("AUTO_LAUNCH").map_or("off", String::as_str)
        {
            std::env::current_exe().map_err(|e| e.to_string())
                .and_then(|exe| commit_bird_platform::autostart::set_auto_launch(auto == "on", &exe))
                .err()
        } else {
            None
        };
        let previous_audio = self.state.setting("AUDIO_SOURCE");
        self.refresh_from_services();
        if !self.state.session_open() && self.state.setting("AUDIO_SOURCE") != previous_audio {
            self.state.meeting_audio = None;
        }
        self.state.overlay_opacity = self.default_opacity();
        if self.state.setting("OVERLAY_DISPLAY") != previous.get("OVERLAY_DISPLAY").cloned().unwrap_or_else(|| "primary".into()) {
            cx.emit(StoreEvent::ResetOverlay);
        }
        let requested = workbench.as_ref().and_then(|w| w.appearance);
        let mut retry_appearance = None;
        match self.apply_workbench_settings(workbench) {
            Ok(()) => {
                let choice = self.state.workbench.settings.appearance.unwrap_or_default();
                crate::sync_theme(choice, cx);
                if let Some(error) = login_error {
                    self.notify_user(format!("Settings saved. Could not update the login item. {error}"), true, cx);
                } else {
                    self.notify_user("Settings saved. Commit Bird is ready to use them.", false, cx);
                }
            }
            Err(e) => {
                retry_appearance = requested.filter(|choice| *choice != self.state.workbench.settings.appearance.unwrap_or_default());
                self.notify_user(e, true, cx);
            }
        }
        // What kept it from listening may be put right now.
        self.state.listen_problem.clear();
        self.inspect_speech(cx);
        cx.emit(StoreEvent::SettingsSaved { retry_appearance });
    }

    /// Registers every shortcut from `env`, returning the original's error on the first
    /// one that cannot be registered (`registerHotkeys` / save rollback).
    pub fn register_hotkeys_from(&mut self, env: &Env) -> Result<(), String> {
        let result = self.register_main_hotkeys_from(env);
        // Every shortcut was unregistered, Meeting focus included.
        let _ = self.register_focus_hotkey();
        result
    }

    fn register_main_hotkeys_from(&mut self, env: &Env) -> Result<(), String> {
        let overlay_visible = self.state.overlay_visible && !self.typing_in_terminal();
        self.recorder = Default::default();
        let s = self.svc();
        let Some(hotkeys) = s.hotkeys.as_mut() else { return Ok(()) };
        hotkeys.unregister_all();
        s.contextual.clear();
        s.stealth_registered = false;
        for key in shortcuts::SHORTCUT_KEYS {
            let value = env.get(*key).map(|v| v.trim().to_string()).unwrap_or_else(|| commit_bird_core::settings::setting_default(key).unwrap_or("").into());
            if value.is_empty() {
                continue;
            }
            if shortcuts::register_contextually(key, &value) {
                s.contextual.push(key.to_string());
                if !overlay_visible {
                    continue;
                }
            }
            hotkeys.register(key, &value).map_err(|_| format!("Cannot register {value}. Choose a different shortcut."))?;
            if *key == "STEALTH_HOTKEY" {
                s.stealth_registered = true;
            }
        }
        s.contextual_registered = overlay_visible;
        Ok(())
    }

    /// Startup registration: failures show the original error but keep the others.
    pub fn register_hotkeys(&mut self, cx: &mut Context<Self>) {
        self.register_main_hotkeys(cx);
        self.register_focus_hotkey_at_startup();
    }

    fn register_main_hotkeys(&mut self, cx: &mut Context<Self>) {
        if let Some((_, value)) = self.register_each_hotkey().first() {
            self.notify_user(format!("Shortcut {value} is in use. Choose another in Settings → Shortcuts."), true, cx);
        }
    }

    /// Registers the saved shortcuts one by one and gives those that did not work. The everyday
    /// Ctrl combinations follow with the next poll.
    pub fn register_each_hotkey(&mut self) -> Vec<(&'static str, String)> {
        let Some(s) = self.services.as_mut() else { return Vec::new() };
        let env = s.env.clone();
        let Some(hotkeys) = s.hotkeys.as_mut() else { return Vec::new() };
        hotkeys.unregister_all();
        s.contextual.clear();
        s.stealth_registered = false;
        let mut failures = Vec::new();
        for key in shortcuts::SHORTCUT_KEYS {
            let value = env.get(*key).map(|v| v.trim().to_string()).unwrap_or_else(|| commit_bird_core::settings::setting_default(key).unwrap_or("").into());
            if value.is_empty() {
                continue;
            }
            if shortcuts::register_contextually(key, &value) {
                s.contextual.push(key.to_string());
                continue;
            }
            match hotkeys.register(key, &value) {
                Ok(()) => {
                    if *key == "STEALTH_HOTKEY" {
                        s.stealth_registered = true;
                    }
                }
                Err(_) => failures.push((*key, value)),
            }
        }
        s.contextual_registered = false;
        self.state.stealth_available = s.stealth_registered;
        failures
    }

    /// Retry unavailable shortcuts on the next visibility transition, never per poll.
    pub fn sync_contextual_hotkeys(&mut self, visible: bool) {
        if self.shortcuts_off() {
            return;
        }
        let Some(s) = self.services.as_mut() else { return };
        if s.contextual_registered == visible {
            return;
        }
        if std::env::var_os("COMMIT_BIRD_DEBUG").is_some() {
            eprintln!("contextual hotkeys -> {visible} ({:?})", s.contextual);
        }
        let env = s.env.clone();
        let contextual = s.contextual.clone();
        let Some(hotkeys) = s.hotkeys.as_mut() else { return };
        for key in contextual {
            if visible {
                let value = env.get(&key).cloned().unwrap_or_else(|| commit_bird_core::settings::setting_default(&key).unwrap_or("").into());
                if let Err(error) = hotkeys.register(&key, &value) {
                    eprintln!("Could not enable shortcut {key}: {error}");
                }
            } else {
                hotkeys.unregister(&key);
            }
        }
        s.contextual_registered = visible;
    }

    // ---------- history ----------

    fn show_meeting(m: commit_bird_core::history::Meeting, cx: &mut Context<Self>) {
        cx.emit(StoreEvent::MeetingOpened {
            times: Some((m.started_at, m.ended_at)), id: m.id, title: m.title, notes: m.notes, transcript: m.transcript,
        });
    }

    fn search_meetings(&mut self, query: String, cx: &mut Context<Self>) {
        let mut tasks = std::collections::HashMap::new();
        match self.svc().history.list_with(&query, |m| {
            let open = crate::ui::home::outstanding(&m.notes);
            if !open.is_empty() {
                tasks.insert(m.id.clone(), open);
            }
        }) {
            Ok(items) => {
                self.outstanding = tasks;
                self.state.meetings = items.into_iter().map(meeting_item).collect();
                self.state.meeting_search = query;
            }
            Err(e) => self.notify_user(e, true, cx),
        }
        cx.notify();
    }

    pub(crate) fn history_changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(StoreEvent::HistoryChanged);
        cx.notify();
    }

    fn generate_notes(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(access) = self.device_action() else { return };
        if let Err(e) = self.assert_agent_ready() {
            return self.notify_user(e, true, cx);
        }
        let meeting = match self.svc().history.get(&id) {
            Ok(m) => m,
            Err(e) => return self.notify_user(e, true, cx),
        };
        let provider = match self.svc().provider() {
            Ok(p) => p,
            Err(e) => return self.notify_user(e, true, cx),
        };
        let language = self.svc().output_language();
        self.state.busy = true;
        self.pending_auto_notes.remove(&id);
        self.failed_notes.remove(&id);
        if meeting.notes.is_empty() {
            self.retry_recap(&id, cx);
        }
        self.rewriting_notes = Some(id.clone());
        let cancel = access.child_token();
        let job = self.svc().runtime.spawn(async move {
            commit_bird_ai::notes::meeting_recap_with_cancel(provider.as_ref(), &meeting, &language, cancel)
                .await.map(|recap| (meeting, recap))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |s, cx| {
                if access.is_cancelled() { return; }
                s.state.busy = false;
                s.rewriting_notes = None;
                match result {
                    Ok((meeting, recap)) if !recap.notes.trim().is_empty() => s.apply_recap(&meeting, &recap, cx),
                    other => {
                        s.failed_notes.insert(id.clone());
                        s.notify_user(other.err().unwrap_or_else(|| "The provider did not return notes.".into()), true, cx);
                    }
                }
                let failed = s.failed_notes.contains(&id);
                s.update_work(&id, |w| w.notes = if failed { crate::meetings::Phase::Failed } else { crate::meetings::Phase::Done }, cx);
                s.resume_drafts(&id, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn export_meeting(&mut self, id: String, copy: bool, cx: &mut Context<Self>) {
        let (meeting, markdown) = match (self.svc().history.get(&id), self.svc().history.markdown(&id)) {
            (Ok(m), Ok(md)) => (m, md),
            (Err(e), _) | (_, Err(e)) => return self.notify_user(e, true, cx),
        };
        if copy {
            crate::clipboard::copy(markdown, cx);
            return self.notify_user("Meeting copied as Markdown.", false, cx);
        }
        let name: String = meeting.title.chars().map(|c| if c.is_alphanumeric() || " ._-".contains(c) { c } else { ' ' }).collect::<String>().trim().to_string();
        let name = if name.is_empty() { "Meeting".to_string() } else { name };
        let dir = dirs_documents();
        let rx = cx.prompt_for_new_path(&dir, Some(&format!("{name}.md")));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let result = std::fs::write(&path, markdown).map_err(|e| e.to_string());
                let _ = this.update(cx, |s, cx| match result {
                    Ok(()) => s.notify_user("Meeting exported.", false, cx),
                    Err(e) => s.notify_user(e, true, cx),
                });
            }
        })
        .detach();
    }

    fn ask_history(&mut self, source: crate::workbench::ArchiveSource, question: String, cx: &mut Context<Self>) {
        if let Err(e) = self.assert_agent_ready() {
            cx.emit(StoreEvent::HistoryAnswerFailed);
            return self.notify_user(e, true, cx);
        }
        let prompt = match commit_bird_core::text::bounded_text(Some(&question), 4000, "Question", false) {
            Ok(p) => p,
            Err(e) => {
                cx.emit(StoreEvent::HistoryAnswerFailed);
                return self.notify_user(e, true, cx);
            }
        };
        let Some(services) = &self.services else { cx.emit(StoreEvent::HistoryAnswerFailed); return; };
        let req = match source.request(
            &services.history,
            |owner, ids| self.workbench.as_ref().is_some_and(|w| w.verify_archive_group(owner, ids)),
            prompt,
            services.output_language(),
        ) {
            Ok(request) => request,
            Err(e) => {
                cx.emit(StoreEvent::HistoryAnswerFailed);
                return self.notify_user(e, true, cx);
            }
        };
        let provider = match self.svc().provider() {
            Ok(p) => p,
            Err(e) => { cx.emit(StoreEvent::HistoryAnswerFailed); return self.notify_user(e, true, cx); }
        };
        self.state.busy = true;
        let access = self.capture_access.clone();
        let cancel = access.child_token();
        let job = self.svc().runtime.spawn(async move { provider.answer(&req, &mut |_: &str| {}, cancel).await });
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |s, cx| {
                s.state.busy = false;
                if access.is_cancelled() {
                    cx.emit(StoreEvent::HistoryAnswerFailed);
                    cx.notify();
                    return;
                }
                match result {
                    Ok(answer) => cx.emit(StoreEvent::HistoryAnswer(if answer.is_empty() { "The provider returned no answer.".into() } else { answer })),
                    Err(e) => {
                        s.notify_user(e, true, cx);
                        cx.emit(StoreEvent::HistoryAnswerFailed);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---------- context library ----------

    fn add_context(&mut self, cx: &mut Context<Self>) {
        if self.state.stealth {
            return self.notify_user("Turn off stealth mode before importing documents.", true, cx);
        }
        let Some(access) = self.device_action() else { return };
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Add to context library".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |s, cx| {
                    if !access.is_cancelled() { s.add_files(&paths, cx); }
                });
            }
        })
        .detach();
    }
}

fn meeting_item(m: commit_bird_core::history::MeetingListItem) -> MeetingItem {
    MeetingItem { id: m.id, title: m.title, started_at: m.started_at, ended_at: m.ended_at, has_notes: m.has_notes, line: m.line }
}

/// Select the display under the cursor before passing its bounds to a worker.
fn context_display_bounds() -> Result<commit_bird_core::Rect, String> {
    let (x, y) = win::cursor_position();
    commit_bird_platform::screen::nearest_display(x, y).map(|display| display.bounds)
}

/// `liveTranscript.slice(contextStartsAt)`, on a char boundary.
fn slice_from(text: &str, start: usize) -> String {
    let mut i = start.min(text.len());
    while !text.is_char_boundary(i) {
        i -= 1;
    }
    text[i..].to_string()
}

/// `.slice(-n)` in UTF-16 code units.
fn utf16_suffix(text: &str, units: usize) -> &str {
    let mut count = 0;
    for (i, c) in text.char_indices().rev() {
        count += c.len_utf16();
        if count > units {
            return &text[i + c.len_utf8()..];
        }
    }
    text
}

fn dirs_documents() -> std::path::PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|p| std::path::PathBuf::from(p).join("Documents")).unwrap_or_else(|| ".".into())
}

/// Hides the overlay and workspace for a capture; returns what was visible.
/// The windows hidden for a capture (`withWindowsHidden`).
pub struct HiddenWindows {
    overlay: Option<isize>,
    workspace: Option<isize>,
    workspace_focused: bool,
    recorder: Vec<(isize, bool)>,
}

pub fn hide_windows_for_capture(cx: &mut App) -> HiddenWindows {
    let windows = cx.global::<AppWindows>();
    let overlay = windows.overlay.as_ref().map(|o| o.2).filter(|h| win::visible(*h));
    let workspace = windows.workspace.as_ref().map(|w| w.2).filter(|h| win::visible(*h));
    let workspace_focused = workspace.is_some_and(|h| h == win::foreground());
    let recorder = crate::ui::recorder::handles(cx).filter(|h| win::visible(*h))
        .map(|h| (h, h == win::foreground())).collect::<Vec<_>>();
    for h in [overlay, workspace].into_iter().flatten().chain(recorder.iter().map(|x| x.0)) {
        win::hide_now(h);
    }
    HiddenWindows { overlay, workspace, workspace_focused, recorder }
}

pub fn restore_windows_after_capture(hidden: HiddenWindows, cx: &mut App) {
    let windows = cx.global::<AppWindows>();
    let stealth = windows.store.read(cx).state.stealth;
    // The overlay may have been dismissed, or the workspace closed, during the capture.
    let overlay_wanted = windows.store.read(cx).state.overlay_visible;
    if let Some(h) = hidden.workspace.filter(|h| windows.workspace.as_ref().is_some_and(|w| w.2 == *h)) {
        if !stealth {
            win::show_again(h, hidden.workspace_focused);
        }
    }
    if !stealth {
        crate::ui::recorder::restore(hidden.recorder, cx);
    }
    if let Some(h) = hidden.overlay.filter(|_| overlay_wanted) {
        win::show_no_activate(h, true);
    }
}

#[cfg(test)]
mod tests {
    use super::{ask_target, contextual_wanted, slice_from, utf16_suffix, AskTarget, Page, Store};

    #[test]
    fn restoring_permissions_cannot_revive_an_in_flight_capture_or_answer() {
        let mut store = Store::new(crate::shots::base_state());
        let turn = store.quiet.activity();
        store.pending_quiet = Some(turn);
        let picker = store.device_action().unwrap();
        let recap = store.device_action().unwrap();
        let capture = store.capture_access.clone();
        let answer = capture.child_token();
        let region = capture.child_token();
        answer.cancel();
        assert!(!capture.is_cancelled() && !region.is_cancelled());
        store.invalidate_capture_access();
        assert!(capture.is_cancelled() && region.is_cancelled());
        assert!(picker.is_cancelled() && recap.is_cancelled());
        store.state.access = crate::access::Gate::Checking;
        assert!(store.device_action().is_none());
        store.state.access = crate::access::Gate::Ready;
        assert!(!store.device_action().unwrap().is_cancelled());
        assert!(picker.is_cancelled() && recap.is_cancelled());
        assert!(store.pending_quiet.is_none() && !store.quiet.is_current(turn));
        assert!(!store.capture_access.is_cancelled());
    }

    #[test]
    fn meeting_audio_overrides_the_default_and_gates_auto_answer() {
        use commit_bird_core::AudioSource;
        let mut store = Store::new(crate::shots::base_state());
        store.state.settings.insert("AUTO_ANSWER".into(), "on".into());
        store.state.settings.insert("AUDIO_SOURCE".into(), AudioSource::System.as_str().into());
        assert!(store.auto_answer_enabled());
        for source in [AudioSource::Microphone, AudioSource::Both] {
            store.state.meeting_audio = Some(source);
            store.state.session_started_at = Some(std::time::Instant::now());
            for listening in [true, false, true] {
                store.state.listening = listening;
                assert_eq!(store.state.audio_source(), source);
                assert!(!store.auto_answer_enabled());
            }
        }
        store.state.meeting_audio = None;
        assert_eq!(store.state.audio_source(), AudioSource::System);
    }

    /// A store whose Code page shows one terminal with the cursor in it, in the window in front.
    fn typing() -> Store {
        use crate::workbench::code::{Tab, TabKind};
        let mut store = Store::new(crate::shots::base_state());
        store.state.page = Page::Code;
        store.state.overlay_visible = true;
        store.workspace_in_front = true;
        let code = &mut store.state.workbench.code;
        code.tabs = vec![Tab { id: "a".into(), session: "s".into(), name: "Terminal".into(), title: "Terminal".into(), kind: TabKind::Shell, starting: false, running: true, program: false, exit: None, started_at: 1, bell: false }];
        code.active = Some("a".into());
        store.terminal_cursor("a", true);
        store
    }

    #[test]
    fn the_everyday_shortcuts_come_back_when_the_cursor_leaves_the_terminal_in_any_way() {
        let ways: [(&str, fn(&mut Store)); 7] = [
            ("the cursor leaves", |s| s.terminal_cursor("a", false)),
            ("Meeting focus starts", |s| s.state.workbench.focus = true),
            ("listening starts", |s| s.state.listening = true),
            ("the tab closes", |s| s.state.workbench.code.tabs.clear()),
            ("another page opens", |s| s.state.page = Page::Board),
            ("another tab is chosen", |s| s.state.workbench.code.active = None),
            ("another app is in front", |s| s.workspace_in_front = false),
        ];
        for (way, leave) in ways {
            let mut store = typing();
            assert!(store.typing_in_terminal() && !store.wants_contextual(false), "released before: {way}");
            assert!(store.wants_contextual(true), "the overlay in front always has them");
            leave(&mut store);
            assert!(store.wants_contextual(false) && !store.typing_in_terminal(), "{way}");
        }
    }

    /// Services in a folder, without the environment or the settings of this PC.
    fn services(dir: std::path::PathBuf) -> crate::services::Services {
        use commit_bird_core as core;
        crate::services::Services {
            account: Default::default(),
            runtime: tokio::runtime::Builder::new_current_thread().build().unwrap(),
            env: Default::default(),
            history: core::history::MeetingHistory::new(dir.join("meetings")),
            context: core::context::ContextLibrary::new(dir.clone()),
            settings: core::settings::SettingsStore::new(dir.clone(), std::sync::Arc::new(core::MemorySecretStore::default())),
            modes: core::modes::MeetingModes::new(dir.join("meeting-modes.json")),
            data_dir: dir,
            hotkeys: None,
            contextual: Vec::new(),
            contextual_registered: false,
            provider: None,
            capture: None,
            live: None,
            chat_cancel: None,
            startup_error: String::new(),
            paused_transcript: String::new(),
            context_starts_at: 0,
            session_started_ms: Some(1),
            stealth_registered: false,
        }
    }

    #[test]
    fn interview_overrides_the_agent_prompt_for_just_one_session() {
        use commit_bird_core::AudioSource;
        let dir = std::env::temp_dir().join(format!("commit-bird-interview-{}", commit_bird_core::workbench::new_id()));
        let mut store = Store::new(crate::shots::base_state());
        store.services = Some(services(dir));
        store.refresh_from_services();
        store.state.meeting_audio = Some(AudioSource::Microphone);
        let before = store.meeting_mode();
        store.use_interview_settings();
        store.refresh_from_services();
        assert_eq!(store.meeting_mode().id, "interview");
        assert!(store.meeting_mode().instructions.contains(commit_bird_core::modes::SPOKEN_ANSWER));
        assert!(store.auto_answer_enabled() && store.auto_answer_mode());
        assert!(!store.auto_answer_for(AudioSource::Both));
        assert_eq!(store.svc().modes.active(), before);
        assert!(!store.svc().modes.file().exists());
        store.restore_meeting_settings();
        assert_eq!(store.meeting_mode(), before);
        assert_eq!(store.state.audio_source(), AudioSource::Microphone);
        assert!(!store.auto_answer_enabled());
    }

    #[test]
    fn quitting_saves_the_open_meeting_with_terminals_open() {
        let dir = std::env::temp_dir().join(format!("commit-bird-quit-test-{}", commit_bird_core::workbench::new_id()));
        let mut store = typing();
        store.services = Some(services(dir.clone()));
        store.state.session_started_at = Some(std::time::Instant::now());
        store.state.listening = true;
        store.state.transcript = "We ship on Friday.".into();
        store.end_on_quit();
        let saved = store.services.as_ref().unwrap().history.list("").unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(store.services.as_ref().unwrap().history.get(&saved[0].id).unwrap().transcript, "We ship on Friday.");
        // A second call, as when Windows ends the app while it quits, saves nothing twice.
        store.end_on_quit();
        assert_eq!(store.services.as_ref().unwrap().history.list("").unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_terminal_with_the_cursor_releases_the_everyday_shortcuts() {
        for overlay_visible in [false, true] {
            for overlay_in_front in [false, true] {
                for workspace_in_front in [false, true] {
                    let want = |cursor| contextual_wanted(overlay_visible, overlay_in_front, workspace_in_front, cursor);
                    // Without a terminal it is what it was before there were any.
                    assert_eq!(want(false), overlay_visible || overlay_in_front || workspace_in_front);
                    // With the cursor in one, only the workspace in front gives them away.
                    assert_eq!(want(true), overlay_in_front || (overlay_visible && !workspace_in_front));
                }
            }
        }
    }

    #[test]
    fn text_cuts_count_utf16_units_on_char_boundaries() {
        assert_eq!(utf16_suffix("abcdef", 3), "def");
        assert_eq!(utf16_suffix("ab", 3), "ab");
        assert_eq!(utf16_suffix("a😀b", 2), "b");
        assert_eq!(utf16_suffix("a😀b", 3), "😀b");
        // An offset inside a character moves to its start.
        assert_eq!(slice_from("aéb", 2), "éb");
        assert_eq!(slice_from("abc", 99), "");
    }

    #[test]
    fn ctrl_enter_goes_to_the_window_in_front_only() {
        assert_eq!(ask_target(true, false, false), Some(AskTarget::Overlay));
        assert_eq!(ask_target(false, true, false), Some(AskTarget::Workspace));
        // Another app is in front: ask with the session or screen, or open the overlay.
        assert_eq!(ask_target(false, false, false), None);
        // Stealth never uses the windows.
        assert_eq!(ask_target(true, false, true), None);
        assert_eq!(ask_target(false, true, true), None);
    }
}
