//! The main window: one view that holds the state of every page, follows the events of the app,
//! and puts the open page into the frame of `ui::shell`.
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::*;

use crate::controller::{Action, AskTarget, Store, StoreEvent};
use crate::model::{AppState, Page};
use crate::ui::board::{self, BoardView};
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::github::{self as github_ui, GithubView};
use crate::ui::kit;
use crate::ui::people::{self as people_ui, PeopleView};
use crate::ui::projects::{self, ProjectsView};
use crate::ui::settings::{Section, SettingsForm};
use crate::ui::shell::{self, Frame, ShellState};
use crate::ui::{code, pages, probe};

pub struct WorkspaceView {
    pub store: Entity<Store>,
    pub focus: FocusHandle,
    pub view: WeakEntity<WorkspaceView>,
    pub question: Entity<TextareaState>,
    pub mode_select: SelectBox,
    pub settings: SettingsForm,
    pub page_state: pages::PageState,
    pub(crate) speech_check: super::settings::speech_check::SpeechCheck,
    pub(super) audio: super::audio::Readiness,
    pub(super) onboarding: super::onboarding::Onboarding,
    pub board: BoardView,
    pub projects: ProjectsView,
    pub github: GithubView,
    pub people: PeopleView,
    pub code: code::CodeView,
    pub shell: ShellState,
    pub desktop: super::desktop::Desktop,
    pub main_scroll: ScrollHandle,
    /// A place on a page to scroll to as soon as it is drawn, by its probe.
    reveal: Option<(Page, &'static str)>,
    pub(super) model_selections: std::collections::HashMap<String, String>,
    pub(super) _settings_subscriptions: Vec<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl WorkspaceView {
    pub(crate) fn can_navigate(&self, forward: bool, state: &AppState) -> bool {
        !state.work_locked() && !state.stealth && !state.focus_active() && !self.onboarding.showing(state)
            && self.shell.visits.target(forward).is_some()
    }

    pub(crate) fn has_unsaved_edits(&self, destination: Option<Page>, cx: &App) -> bool {
        let state = &self.store.read(cx).state;
        let affects = |page| state.page == page || destination.is_none_or(|target| target == page);
        (affects(Page::History) && pages::meeting_edited(&self.page_state, cx))
            || (affects(Page::Board) && board::unsaved(self, cx))
            || (affects(Page::Projects) && projects::unsaved(self, cx))
            || ((affects(Page::Meeting) || affects(Page::History)) && self.page_state.recap.has_drafts(cx))
            || (affects(Page::Modes) && self.page_state.mode_edited)
            || (state.page == Page::Settings && self.settings_changed(state, cx))
    }

    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = store.read(cx).state.clone();
        let question = pages::new_question(window, cx);
        let mode_select = fields::new_select(mode_options(&state), &state.selected_mode, window, cx);
        let settings = Self::build_settings(&state, window, cx);
        let page_state = pages::PageState::new(&store, &state, window, cx);
        let onboarding = super::onboarding::Onboarding::new(&store, &state, window, cx);
        let board = BoardView::new(&state, window, cx);
        let projects = ProjectsView::new(&state, window, cx);
        let github = GithubView::new(&state, window, cx);
        let people = PeopleView::new(&state, window, cx);
        let mut subs = vec![
            cx.observe_in(&store, window, |this, _, window, cx| {
                if !this.store.read(cx).state.access.locked() { this.onboarding.access_ready(cx); }
                let state = &this.store.read(cx).state;
                if fields::select_value(&this.mode_select, cx) != state.selected_mode {
                    let selected = state.selected_mode.clone();
                    fields::set_select(&this.mode_select, Some(mode_options(state)), &selected, window, cx);
                }
                if !this.onboarding.showing(&this.store.read(cx).state) {
                    this.onboarding.leave(window, cx);
                }
                super::audio::follow(this, cx);
                super::settings::speech_check::follow(this, cx);
                pages::follow(this, cx);
                cx.notify()
            }),
            cx.subscribe_in(&store, window, |this, _, event: &StoreEvent, window, cx| match event {
                StoreEvent::ChatDone { question, ok } => {
                    pages::answered(this, *ok, window, cx);
                    if *ok && fields::textarea_value(&this.question, cx) == *question {
                        this.question.update(cx, |q, cx| q.set_value("", window, cx));
                    }
                }
                StoreEvent::NewChat => this.question.update(cx, |q, cx| q.set_value("", window, cx)),
                StoreEvent::OpenPage(page) => {
                    this.main_scroll.set_offset(point(px(0.), px(0.)));
                    match page {
                        Page::Modes => pages::open_selected_mode(this, true, window, cx),
                        Page::History => pages::history_opened(this, cx),
                        Page::Board => board::page_opened(this, cx),
                        _ => {}
                    }
                }
                StoreEvent::ContextImported => pages::apply_mode_import(this, cx),
                StoreEvent::ArchiveSearched => {
                    let state = &this.store.read(cx).state;
                    if state.page == Page::History && !state.access.locked() {
                        this.shell.visits.remember_search(&state.meeting_search);
                    }
                }
                StoreEvent::HistoryChanged => {
                    let query = fields::input_value(&this.page_state.history_search, cx);
                    Store::dispatch(&this.store, Action::SearchMeetings(query), cx);
                }
                StoreEvent::ModeSaved(true) => pages::open_selected_mode(this, false, window, cx),
                StoreEvent::HistoryAnswerFailed => pages::history_failed(this, window, cx),
                StoreEvent::AskShortcut(AskTarget::Workspace) => {
                    // `showPage("meeting")`, then the form is submitted.
                    if this.store.read(cx).state.page != Page::Meeting {
                        Store::dispatch(&this.store, Action::OpenPage(Page::Meeting), cx);
                    }
                    this.submit_question(window, cx)
                }
                StoreEvent::SettingsSaved { retry_appearance } => {
                    // Clear saved credential fields even when the separate preferences file failed.
                    this.reload_settings(window, cx);
                    if let Some(choice) = retry_appearance { this.settings.appearance = *choice; }
                }
                StoreEvent::ShortcutPressed(key, press) => this.shortcut_pressed(key, press, cx),
                StoreEvent::WorkbenchChanged => {
                    let state = this.store.read(cx).state.clone();
                    this.settings.workbench.folders_saved(&state);
                    this.settings.code.follow(&state, window, cx);
                    board::reload(this, window, cx);
                    projects::reload(this, window, cx);
                    pages::follow_projects(this, false, window, cx);
                    github_ui::reload(this, window, cx);
                    people_ui::reload(this, window, cx);
                }
                StoreEvent::ProjectCreated(id) => projects::project_created(this, id, window, cx),
                StoreEvent::TicketCreated(id) => {
                    projects::ticket_created(this, window, cx);
                    if !board::unsaved(this, cx) {
                        board::open_ticket(this, id, window, cx);
                    }
                }
                StoreEvent::WorkPageClosed => this.main_scroll.set_offset(point(px(0.), px(0.))),
                StoreEvent::MeetingArchived(id) => {
                    let state = &this.store.read(cx).state;
                    if matches!(state.page, Page::Meeting | Page::Transcript) && !state.stealth
                        && !pages::meeting_edited(&this.page_state, cx) {
                        this.open_meeting(id, cx);
                    }
                }
                StoreEvent::MeetingOpened { times, id, title, notes, transcript } => {
                    let changed = this.page_state.selected_meeting.as_ref() != Some(id);
                    let ps = &mut this.page_state;
                    ps.selected_meeting = Some(id.clone());
                    ps.meeting_times = *times;
                    ps.meeting_transcript = transcript.clone();
                    let (title, notes) = (title.clone(), notes.clone());
                    ps.meeting_title.update(cx, |i, cx| i.set_value(title, window, cx));
                    ps.meeting_notes.update(cx, |i, cx| i.set_value(notes, window, cx));
                    let refresh = !changed && this.page_state.notes_open;
                    pages::meeting_shown(this, cx);
                    if refresh {
                        pages::notes_updated(&mut this.page_state, window, cx);
                    }
                    if changed {
                        this.main_scroll.set_offset(point(px(0.), px(0.)));
                        this.page_state.recap.open(id, window, cx);
                        board::meeting_opened(this, window, cx);
                        pages::follow_projects(this, true, window, cx);
                    }
                    github_ui::reload(this, window, cx);
                    cx.notify();
                }
                StoreEvent::RecapGenerated { id, title, notes } => {
                    let ps = &mut this.page_state;
                    if ps.selected_meeting.as_ref() == Some(id) {
                        // Never navigate back to an old meeting or replace a draft
                        // typed while the provider was running. Reset uses the new baseline.
                        if *title != ps.meeting_saved.0 && fields::input_value(&ps.meeting_title, cx) == ps.meeting_saved.0 {
                            ps.meeting_title.update(cx, |i, cx| i.set_value(title.clone(), window, cx));
                        }
                        ps.meeting_saved.0.clone_from(title);
                        if fields::textarea_value(&ps.meeting_notes, cx) == ps.meeting_saved.1 {
                            ps.meeting_notes.update(cx, |i, cx| i.set_value(notes.clone(), window, cx));
                            ps.notes_open = false;
                            pages::notes_updated(ps, window, cx);
                        }
                        ps.meeting_saved.1.clone_from(notes);
                        cx.notify();
                    }
                }
                StoreEvent::MeetingClosed => {
                    this.page_state.recap.forget(window, cx);
                    this.page_state.selected_meeting = None;
                    cx.notify();
                }
                StoreEvent::HistoryAnswer(answer) => {
                    this.page_state.history_answer = Some(answer.clone());
                    cx.notify();
                }
                StoreEvent::ContextTextSaved(text) => {
                    let text = text.clone();
                    this.page_state.context_text.update(cx, |i, cx| i.set_value(text, window, cx));
                }
                _ => {}
            }),
        ];
        // Background call prompts and transcript changes can arrive without
        // a native input event. Request a display pass only for a visible view.
        #[cfg(target_os = "macos")]
        {
            // Section changes and local check results update the view without
            // opening another page. Wake the visible Settings window once on
            // each change, even if its Metal display link has gone idle.
            subs.push(cx.observe_in(&cx.entity(), window, |this, _, window, cx| {
                if this.store.read(cx).state.page == Page::Settings
                    && crate::win::hwnd_of(window).is_some_and(crate::win::visible)
                {
                    window.refresh();
                    crate::win::request_display(window);
                }
            }));
            let mut prompt = state.call_prompt();
            subs.push(cx.observe_in(&store, window, move |this, _, window, cx| {
                let next = this.store.read(cx).state.call_prompt();
                if prompt != next {
                    window.refresh();
                    crate::win::request_display(window);
                    prompt = next;
                }
            }));
            // Find changes the virtual list's target without changing the store.
            // Observe the transcript itself so that the target rows get painted.
            subs.push(cx.observe_in(&page_state.heard, window, |this, _, window, cx| {
                if matches!(this.store.read(cx).state.page, Page::Meeting | Page::Transcript) {
                    window.refresh();
                    crate::win::request_display(window);
                }
            }));
        }
        // An idle Metal display link can leave a dirty workspace waiting for
        // an input event. Ask AppKit for one display pass on page transitions
        // and changes within the archive, including a return via Find a meeting.
        #[cfg(target_os = "macos")]
        subs.push(cx.subscribe_in(&store, window, |this, _, event: &StoreEvent, window, cx| {
            let in_archive = this.store.read(cx).state.page == Page::History;
            if matches!(event, StoreEvent::OpenPage(_))
                || (in_archive && matches!(event, StoreEvent::MeetingOpened { .. } | StoreEvent::MeetingClosed | StoreEvent::ArchiveSearched))
            {
                window.refresh();
                crate::win::request_display(window);
            }
        }));
        subs.push(cx.subscribe_in(&mode_select, window, |this, select, _: &fields::Picked, _, cx| {
            let id = fields::select_value(select, cx);
            if !id.is_empty() {
                Store::dispatch(&this.store, Action::ChooseMode(id), cx);
            }
        }));
        subs.push(cx.subscribe_in(&question, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                pages::question_changed(this, cx);
            }
        }));
        // History search updates as you type, 160 ms after the last key (`workflows.js`).
        subs.push(cx.subscribe_in(&page_state.history_search, window, |this, input, event: &InputEvent, _, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            this.page_state.search_generation += 1;
            this.page_state.history_answer = None;
            let generation = this.page_state.search_generation;
            let query = input.read(cx).value().to_string();
            let store = this.store.clone();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(160)).await;
                let current = this.update(cx, |v, _| v.page_state.search_generation).unwrap_or(0);
                if current == generation {
                    cx.update(|cx| Store::dispatch(&store, Action::SearchMeetings(query), cx));
                }
            })
            .detach();
        }));
        // Enter submits the form the field belongs to.
        subs.push(fields::on_enter(&page_state.history_search, window, cx, |this, _, cx| {
            let first = this.page_state.filters.visible(this.store.read(cx)).next().map(|m| m.id.clone());
            if let Some(id) = first {
                Store::dispatch(&this.store, Action::OpenMeeting(id), cx);
            }
        }));
        subs.push(fields::on_enter(&page_state.history_question, window, cx, |this, window, cx| pages::ask_history(this, this.page_state.selected_meeting.clone(), String::new(), window, cx)));
        subs.push(fields::on_enter(&page_state.meeting_title, window, cx, |this, _, cx| {
            this.save_open_meeting(cx);
        }));
        subs.push(fields::on_enter(&page_state.mode_name, window, cx, |this, _, cx| pages::save_mode(this, cx)));
        // `markModeEdited`.
        subs.push(cx.subscribe_in(&page_state.mode_name, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.page_state.mode_edited = true;
                cx.notify();
            }
        }));
        subs.push(cx.subscribe_in(&page_state.mode_instructions, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.page_state.mode_edited = true;
                cx.notify();
            }
        }));
        subs.extend(page_state.recap.watch(window, cx));
        subs.extend(board.subscriptions(window, cx));
        subs.extend(projects.subscriptions(window, cx));
        subs.extend(github.subscriptions(window, cx));
        subs.extend(people.subscriptions(window, cx));
        subs.extend(page_state.room.subscriptions(window, cx));
        let settings_subs = Self::subscribe_settings(&settings, window, cx);
        let focus = cx.focus_handle();
        page_state.heard.update(cx, |chat, _| chat.root_focus = Some(focus.clone()));
        window.focus(&focus, cx);
        let desktop = super::desktop::Desktop::load(store.read(cx));
        subs.push(cx.observe_window_appearance(window, |v, _, cx| {
            let saved = v.store.read(cx).state.workbench.settings.appearance.unwrap_or_default();
            crate::sync_theme(saved, cx);
        }));
        subs.push(cx.observe_window_bounds(window, |v, w, cx| v.desktop.bounds(w, cx)));
        subs.push(cx.observe_window_activation(window, |v, window, cx| {
            if window.is_window_active() {
                let saved = v.store.read(cx).state.workbench.settings.appearance.unwrap_or_default();
                crate::sync_theme(saved, cx);
                v.store.update(cx, |s,cx| {
                    s.check_device_access(cx);
                    s.returned_from_stripe(cx);
                });
                cx.notify();
            }
            if !window.is_window_active() {
                v.desktop.cancel_resize();
            }
        }));
        Self { desktop, store, focus, onboarding, speech_check: Default::default(), audio: Default::default(), view: cx.entity().downgrade(), question, mode_select, settings, page_state, board, projects, github, people, code: code::CodeView::default(), shell: ShellState::default(), main_scroll: ScrollHandle::new(), reveal: None, model_selections: Default::default(), _settings_subscriptions: settings_subs, _subscriptions: subs }
    }

    /// Test automation only.
    pub fn set_question(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.question.update(cx, |q, cx| q.set_value(text, window, cx));
    }

    pub fn submit_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let question = fields::textarea_value(&self.question, cx);
        let state = &self.store.read(cx).state;
        let screen = state.use_screen_context;
        if question.trim().is_empty() && !screen && state.session_started_at.is_none() {
            self.question.update(cx, |q, cx| q.focus(window, cx));
            return;
        }
        pages::ask(self, question, screen, window, cx);
    }

    /// What a press on a button does: one action of the app.
    pub(super) fn act(&self, action: Action) -> kit::Click {
        let store = self.store.clone();
        Box::new(move |_, _, cx| Store::dispatch(&store, action.clone(), cx))
    }

    /// The same for a switch or a checkbox.
    pub(super) fn change(&self, action: Action) -> impl Fn(bool, &mut Window, &mut App) + 'static + use<> {
        let store = self.store.clone();
        move |_, _, cx| Store::dispatch(&store, action.clone(), cx)
    }

    /// Settings, at one of its sections.
    pub fn open_settings_at(&mut self, section: Section, cx: &mut Context<Self>) {
        self.show_section(section, cx);
        Store::dispatch(&self.store, Action::OpenPage(Page::Settings), cx);
    }

    pub(crate) fn save_open_meeting(&self, cx: &mut Context<Self>) {
        let Some(id) = self.page_state.selected_meeting.clone() else { return };
        let title = fields::input_value(&self.page_state.meeting_title, cx);
        let notes = fields::textarea_value(&self.page_state.meeting_notes, cx);
        Store::dispatch(&self.store, Action::SaveMeeting { id, title, notes }, cx);
    }

    /// The same search control is used from every page, including meeting details.
    pub(crate) fn find_meeting(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.read(cx).state.work_locked() { return; }
        if self.has_unsaved_edits(Some(Page::History), cx) {
            self.store.update(cx, |s, cx| s.notify_user("Save or discard your edits before searching meetings.", false, cx));
            return;
        }
        Store::dispatch(&self.store, Action::OpenPage(Page::History), cx);
        self.page_state.history_search.update(cx, |i, cx| i.focus(window, cx));
    }

    /// A saved meeting, with its text in view.
    pub fn open_meeting(&mut self, id: &str, cx: &mut Context<Self>) {
        self.reveal = Some((Page::History, "meetingDetail"));
        Store::dispatch(&self.store, Action::OpenPage(Page::History), cx);
        Store::dispatch(&self.store, Action::OpenMeeting(id.to_string()), cx);
    }

    /// Scrolls to what was asked for, once a frame has measured it.
    fn follow_reveal(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        let Some((on, name)) = self.reveal else { return };
        if on != page {
            self.reveal = None;
            return;
        }
        let view = cx.entity().downgrade();
        window.on_next_frame(move |_, cx| {
            let Some([_, y, _, _]) = probe::get(name) else { return };
            let _ = view.update(cx, |v, cx| {
                v.reveal = None;
                let scroll = &v.main_scroll;
                let mut offset = scroll.offset();
                offset.y = (offset.y - (px(y) - scroll.bounds().top() - px(16.))).max(-scroll.max_offset().y).min(px(0.));
                scroll.set_offset(offset);
                cx.notify();
            });
        });
    }

    /// The open page in its parts.
    fn frame(&mut self, state: &AppState, window: &mut Window, cx: &mut Context<Self>) -> Frame {
        let header = shell::page_header(state.page);
        match state.page {
            Page::Meeting => {
                pages::agent_dialog(state, window, cx);
                pages::meeting(self, state, window, cx)
            }
            Page::Transcript => pages::transcript(self, state, window, cx),
            // It has the whole window: `settings_window`.
            Page::Settings => Frame::new(header, div()),
            Page::History => pages::history(self, state, window, cx),
            Page::Context => pages::context(self, state, window, cx),
            Page::Modes => pages::modes(self, state, window, cx),
            Page::Board => board::board(self, state, window, cx),
            Page::Projects => projects::projects(self, state, window, cx),
            Page::Code => code::page(self, state, window, cx),
            Page::Pulls => crate::ui::pulls::page(self, state, window, cx),
        }
    }
}

pub fn mode_options(state: &AppState) -> Vec<Opt> {
    state.modes.iter().map(|m| Opt::new(m.id.clone(), m.title.clone())).collect()
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Keep keyboard input routed through the root when no control has focus, so the
        // in-window shortcuts work (`attachLocalShortcuts`).
        if window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
        let state = self.store.read(cx).state.clone();
        let opacity = self.desktop.measure(&state, window, cx);
        probe::clear();
        probe::rendered(probe::Part::Workspace);
        if kit::restrict_to_quit(state.work_locked(), cx) {
            window.focus(&self.focus, cx);
        }
        kit::begin_frame(cx);
        code::begin_frame(cx);
        if state.account.changing_profile {
            return div().size_full().flex().items_center().justify_center()
                .bg(crate::theme::chrome()).text_color(crate::theme::text())
                .track_focus(&self.focus).child("Changing profile…").into_any_element();
        }
        if state.access.locked() {
            code::quit_question(self, &state, window, cx);
            return super::onboarding::permissions(self, &state, window)
                .track_focus(&self.focus).child(kit::layers()).into_any_element();
        }
        if !self.onboarding.showing(&state) && !state.stealth && !state.focus_active() {
            use shell::history::{List, Position, Visit};
            let list = match state.page {
                Page::History => List::Archive {
                    query: state.meeting_search.clone(),
                    filters: self.page_state.filters.clone(),
                },
                Page::Board => List::Board(state.workbench.filter.clone(), self.board.position()),
                Page::Pulls => List::Pulls(state.workbench.pulls.filter),
                Page::Code => List::Code { tab: state.workbench.code.active.clone() },
                _ => List::None,
            };
            self.shell.visits.record(Visit {
                page: state.page,
                meeting: if state.page == Page::History { self.page_state.selected_meeting.clone() } else { None },
                answers: state.page == Page::History && self.page_state.saved_answers_open,
                section: (state.page == Page::Settings).then_some(self.settings.place.section),
                ticket: (state.page == Page::Board).then(|| self.board.selected_ticket()).flatten(),
                project: (state.page == Page::Projects).then(|| projects::selected(self, &state.workbench)).flatten(),
                pull: (state.page == Page::Pulls).then(|| state.workbench.pulls.open.clone()).flatten(),
                code: (state.page == Page::Code).then(|| state.workbench.code.location()),
                owner: state.page.is_work().then(|| state.workbench.active_workspace.clone()),
            }, Position { offset: self.main_scroll.offset(), list });
        }
        self.shell.follow(state.page);
        if self.settings.place.follow(state.page, state.focus_active(), matches!(self.settings.model_provider.as_str(), "codex" | "claude")) {
            // Looks for them once, in the background.
            let store = self.store.clone();
            cx.defer(move |cx| store.update(cx, |store, cx| store.code_opened(cx)));
        }
        self.follow_reveal(state.page, window, cx);
        shell::add_workspace_dialog(self, &state, window, cx);
        crate::ui::home::room::dialog(&state, window, cx);
        code::questions(self, &state, window, cx);
        crate::ui::pulls::begin_frame(self, &state, window, cx);
        super::settings::speech_check::follow(self, cx);
        let shown = if self.onboarding.showing(&state) {
            super::onboarding::render(self, &state, window, cx)
        } else if state.page == Page::Settings {
            self.settings_window(&state, window, cx)
        } else {
            let frame = self.frame(&state, window, cx);
            shell::window(self, &state, frame, window, cx)
        };
        shown
            .opacity(opacity)
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), super::desktop::mouse_history)
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), super::desktop::mouse_history)
            .capture_key_down(cx.listener(pages::transcript_shortcut))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() && super::audio::escape(view, cx) {
                    cx.stop_propagation();
                    return;
                }
                crate::ui::pulls::key_down(view, event, cx)
            }))
            .child(super::desktop::resize_listeners(cx.entity()))
            .child(kit::layers()).into_any_element()
    }
}
