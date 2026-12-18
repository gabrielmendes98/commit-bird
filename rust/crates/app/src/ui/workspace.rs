//! The workspace window: `src/application/index.html`, `app.css`, `app.js`, `workflows.js`.
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, AskTarget, Store, StoreEvent};
use crate::model::{AppState, Page};
use crate::theme as t;
use crate::ui::board::{self, BoardView};
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::github::{self as github_ui, GithubView};
use crate::ui::kit::{self, noop};
use crate::ui::markdown;
use crate::ui::pages;
use crate::ui::people::{self as people_ui, PeopleView};
use crate::ui::projects::{self, ProjectsView, WorkbenchForm};
use crate::workbench::WorkbenchAction;

pub const SHORTCUT_FIELDS: &[(&str, &str)] = &[
    ("HOTKEY", "Start or end session"),
    ("SCREEN_ASSIST_HOTKEY", "Ask about your screen or audio"),
    ("IMPROVE_SOLUTION_HOTKEY", "Improve solution (also in stealth)"),
    ("CLEAR_CHAT_HOTKEY", "Start a new chat"),
    ("SETTINGS_HOTKEY", "Open settings"),
    ("SCREENSHOT_HOTKEY", "Region screenshot"),
    ("FULL_SCREENSHOT_HOTKEY", "Full screenshot"),
    ("STEALTH_HOTKEY", "Toggle stealth / restore app"),
];

pub const OVERLAY_SHORTCUT_FIELDS: &[(&str, &str)] = &[
    ("OVERLAY_TOGGLE_HOTKEY", "Show / hide overlay"),
    ("OVERLAY_RESET_HOTKEY", "Center / reset opacity"),
    ("OVERLAY_LEFT_HOTKEY", "Move left"),
    ("OVERLAY_RIGHT_HOTKEY", "Move right"),
    ("OVERLAY_UP_HOTKEY", "Move up"),
    ("OVERLAY_DOWN_HOTKEY", "Move down"),
    ("OVERLAY_SCROLL_UP_HOTKEY", "Scroll reply up"),
    ("OVERLAY_SCROLL_DOWN_HOTKEY", "Scroll reply down"),
    ("OVERLAY_OPACITY_DOWN_HOTKEY", "Decrease opacity"),
    ("OVERLAY_OPACITY_UP_HOTKEY", "Increase opacity"),
];

/// `agentModels` in `src/application/app.js:5-21`.
pub fn agent_models(provider: &str) -> Vec<(&'static str, &'static str, Option<&'static str>)> {
    match provider {
        "cursor" => vec![
            ("composer-2.5", "Composer 2.5 (Default)", Some("Uses Composer through your Cursor API account.")),
            ("auto", "Automatic", Some("Lets Cursor choose an available model for the request.")),
        ],
        _ => vec![
            ("gpt-6.2-sol", "GPT-6.2 Sol · Recommended", Some("A strong starting point for meeting help, follow-ups, and technical questions. Uses low reasoning effort for live assistance.")),
            ("gpt-6.2-sol-fast", "GPT-6.2 Sol · Fast", Some("Uses the Fast processing tier with low reasoning effort and higher API pricing.")),
            ("gpt-6.2-sol-ultrafast", "GPT-6.2 Sol · Ultrafast", Some("Uses the Ultrafast processing tier with low reasoning effort. Requires API project access and costs more.")),
            ("gpt-6.1-terra", "GPT-6.1 Terra · Screenshots & visual reasoning", Some("Designed for understanding screenshots, diagrams, and visual context. Uses low reasoning effort for live assistance.")),
            ("gpt-6-luna", "GPT-6 Luna · Lower cost", Some("Efficient for focused questions, short summaries, and routine meeting help. Uses low reasoning effort.")),
            ("gpt-6.2-astra", "GPT-6.2 Astra · Complex questions", Some("The most capable option for demanding reasoning and system design. Uses medium reasoning effort; expect higher cost and potentially longer waits.")),
            ("gpt-5.4-mini", "GPT-5.4 mini · Efficient coding & vision", Some("An efficient option for code and screenshot questions, with reasoning disabled for quick responses.")),
            ("gpt-4.1-mini", "GPT-4.1 mini (Default)", None),
            ("gpt-4.1", "GPT-4.1", None),
            ("gpt-4o-mini", "GPT-4o mini", None),
            ("gpt-4o", "GPT-4o", None),
        ],
    }
}

pub fn model_options(provider: &str) -> Vec<Opt> {
    let mut opts: Vec<Opt> = agent_models(provider).into_iter().map(|(id, name, _)| Opt::new(id, name)).collect();
    opts.push(Opt::new("__custom__", "Custom model…"));
    opts
}

/// `updateCustomModelField` hint text.
pub fn model_hint(provider: &str, model: &str) -> String {
    let custom = model == "__custom__";
    let hint = agent_models(provider).into_iter().find(|(id, _, _)| *id == model).and_then(|(_, _, h)| h);
    format!(
        "{} Availability depends on your API account. Your current selection is preserved until you save.",
        hint.unwrap_or(if custom { "Enter a model ID supported by your provider." } else { "An existing model option; newer recommended choices are also available." })
    )
}

pub struct SettingsForm {
    pub provider: SelectBox,
    pub model: SelectBox,
    pub custom_model: Entity<InputState>,
    pub agent_key: Entity<InputState>,
    pub stt_provider: SelectBox,
    pub audio_source: SelectBox,
    pub auto_answer: SelectBox,
    pub meeting_language: SelectBox,
    pub output_language: SelectBox,
    pub stt_key: Entity<InputState>,
    pub shortcuts: Vec<(&'static str, &'static str, Entity<InputState>)>,
    pub opacity: Entity<InputState>,
    pub display: SelectBox,
    pub auto_launch: SelectBox,
    pub workbench: WorkbenchForm,
    /// The provider whose models the Model list shows.
    pub model_provider: String,
    pub saving: bool,
}

pub struct WorkspaceView {
    pub store: Entity<Store>,
    pub focus: FocusHandle,
    pub view: WeakEntity<WorkspaceView>,
    pub question: Entity<TextareaState>,
    pub mode_select: SelectBox,
    pub settings: SettingsForm,
    pub page_state: pages::PageState,
    pub board: BoardView,
    pub projects: ProjectsView,
    pub github: GithubView,
    pub people: PeopleView,
    pub main_scroll: ScrollHandle,
    model_selections: std::collections::HashMap<String, String>,
    last_transcript: String,
    _settings_subscriptions: Vec<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl WorkspaceView {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = store.read(cx).state.clone();
        let question = fields::new_textarea("", "Ask anything about your screen or conversation…", window, cx);
        let mode_select = fields::new_select(mode_options(&state), &state.selected_mode, window, cx);
        let settings = Self::build_settings(&state, window, cx);
        let page_state = pages::PageState::new(&state, window, cx);
        let board = BoardView::new(&state, window, cx);
        let projects = ProjectsView::new(&state, window, cx);
        let github = GithubView::new(&state, window, cx);
        let people = PeopleView::new(&state, window, cx);
        let mut subs = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.subscribe_in(&store, window, |this, _, event: &StoreEvent, window, cx| match event {
                StoreEvent::ChatDone { question, ok: true } => {
                    if fields::textarea_value(&this.question, cx) == *question {
                        this.question.update(cx, |q, cx| q.set_value("", window, cx));
                    }
                }
                StoreEvent::NewChat => this.question.update(cx, |q, cx| q.set_value("", window, cx)),
                StoreEvent::OpenPage(page) => {
                    this.main_scroll.set_offset(point(px(0.), px(0.)));
                    match page {
                        Page::Modes => pages::open_selected_mode(this, true, window, cx),
                        Page::Board => board::page_opened(this, cx),
                        _ => {}
                    }
                }
                StoreEvent::ContextImported => pages::apply_mode_import(this, cx),
                StoreEvent::HistoryChanged => {
                    let query = fields::input_value(&this.page_state.history_search, cx);
                    Store::dispatch(&this.store, Action::SearchMeetings(query), cx);
                }
                StoreEvent::ModeSaved(true) => pages::open_selected_mode(this, false, window, cx),
                StoreEvent::HistoryAnswerFailed => {
                    this.page_state.history_answer = None;
                    cx.notify();
                }
                StoreEvent::AskShortcut(AskTarget::Workspace) => {
                    // `showPage("meeting")`, then the form is submitted.
                    if this.store.read(cx).state.page != Page::Meeting {
                        Store::dispatch(&this.store, Action::OpenPage(Page::Meeting), cx);
                    }
                    this.submit_question(window, cx)
                }
                StoreEvent::SettingsSaved => this.reload_settings(window, cx),
                StoreEvent::WorkbenchChanged => {
                    let state = this.store.read(cx).state.clone();
                    this.settings.workbench.folders_saved(&state);
                    board::reload(this, window, cx);
                    projects::reload(this, window, cx);
                    github_ui::reload(this, window, cx);
                    people_ui::reload(this, window, cx);
                }
                StoreEvent::ProjectCreated(id) => projects::project_created(this, id, window, cx),
                StoreEvent::WorkPageClosed => this.main_scroll.set_offset(point(px(0.), px(0.))),
                StoreEvent::MeetingOpened { id, title, notes, transcript } => {
                    let changed = this.page_state.selected_meeting.as_ref() != Some(id);
                    let ps = &mut this.page_state;
                    ps.selected_meeting = Some(id.clone());
                    ps.meeting_transcript = transcript.clone();
                    let (title, notes) = (title.clone(), notes.clone());
                    ps.meeting_title.update(cx, |i, cx| i.set_value(title, window, cx));
                    ps.meeting_notes.update(cx, |i, cx| i.set_value(notes, window, cx));
                    if changed {
                        board::meeting_opened(this, window, cx);
                    }
                    github_ui::reload(this, window, cx);
                    cx.notify();
                }
                StoreEvent::MeetingClosed => {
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
        subs.push(cx.subscribe_in(&mode_select, window, |this, select, _: &gpui_kit::component::select::SelectEvent<Vec<Opt>>, _, cx| {
            let id = fields::select_value(select, cx);
            if !id.is_empty() {
                Store::dispatch(&this.store, Action::ChooseMode(id), cx);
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
            if let Some(id) = this.store.read(cx).state.meetings.first().map(|m| m.id.clone()) {
                Store::dispatch(&this.store, Action::OpenMeeting(id), cx);
            }
        }));
        subs.push(fields::on_enter(&page_state.history_question, window, cx, |this, window, cx| pages::ask_history(this, None, String::new(), window, cx)));
        subs.push(fields::on_enter(&page_state.meeting_title, window, cx, |this, _, cx| {
            let Some(id) = this.page_state.selected_meeting.clone() else { return };
            let title = fields::input_value(&this.page_state.meeting_title, cx);
            let notes = fields::textarea_value(&this.page_state.meeting_notes, cx);
            Store::dispatch(&this.store, Action::SaveMeeting { id, title, notes }, cx);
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
        subs.extend(board.subscriptions(window, cx));
        subs.extend(projects.subscriptions(window, cx));
        subs.extend(github.subscriptions(window, cx));
        subs.extend(people.subscriptions(window, cx));
        let settings_subs = Self::subscribe_settings(&settings, window, cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self { store, focus, view: cx.entity().downgrade(), question, mode_select, settings, page_state, board, projects, github, people, main_scroll: ScrollHandle::new(), model_selections: Default::default(), last_transcript: String::new(), _settings_subscriptions: settings_subs, _subscriptions: subs }
    }

    /// The form's live behaviour. The fields are rebuilt after every save, so these are too.
    fn subscribe_settings(f: &SettingsForm, window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        let mut subs = vec![cx.subscribe_in(&f.provider, window, |this, select, _: &gpui_kit::component::select::SelectEvent<Vec<Opt>>, window, cx| {
            let provider = fields::select_value(select, cx);
            if provider == this.settings.model_provider {
                return;
            }
            // `modelSelections`: each provider keeps the model chosen for it.
            let previous = this.selected_model(cx);
            this.model_selections.insert(std::mem::replace(&mut this.settings.model_provider, provider.clone()), previous);
            let choice = this.model_selections.get(&provider).cloned().filter(|m| !m.is_empty()).unwrap_or_else(|| agent_models(&provider)[0].0.to_string());
            let known = agent_models(&provider).iter().any(|(id, _, _)| *id == choice);
            fields::set_select(&this.settings.model, Some(model_options(&provider)), if known { &choice } else { "__custom__" }, window, cx);
            this.settings.custom_model.update(cx, |i, cx| i.set_value(if known { String::new() } else { choice }, window, cx));
            cx.notify();
        })];
        for select in [&f.model, &f.stt_provider] {
            subs.push(cx.subscribe_in(select, window, |_, _, _: &gpui_kit::component::select::SelectEvent<Vec<Opt>>, _, cx| cx.notify()));
        }
        let inputs = [&f.custom_model, &f.agent_key, &f.stt_key, &f.opacity].into_iter().chain(f.shortcuts.iter().map(|(_, _, input)| input)).chain([&f.workbench.hotkey]);
        for input in inputs {
            subs.push(fields::on_enter(input, window, cx, |this, _, cx| this.save_settings(cx)));
        }
        subs
    }

    /// `selectedModel`.
    fn selected_model(&self, cx: &App) -> String {
        let model = fields::select_value(&self.settings.model, cx);
        if model == "__custom__" { fields::input_value(&self.settings.custom_model, cx) } else { model }
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        let state = &self.store.read(cx).state;
        if state.busy || state.listening || state.session_started_at.is_some() {
            return;
        }
        let input = self.settings_input(cx);
        let workbench = self.settings.workbench.input(cx);
        Store::dispatch(&self.store, Action::SaveAllSettings(input, workbench), cx);
    }

    fn build_settings(state: &AppState, window: &mut Window, cx: &mut App) -> SettingsForm {
        let v = |k: &str| state.setting(k);
        let provider = v("AGENT_PROVIDER");
        let model = v("AGENT_MODEL");
        let known = agent_models(&provider).iter().any(|(id, _, _)| *id == model);
        let languages: Vec<Opt> = state.languages.iter().map(|(code, name)| Opt::new(code.clone(), name.clone())).collect();
        let mut displays = vec![Opt::new("primary", "Primary display"), Opt::new("cursor", "Display under cursor")];
        displays.extend(state.displays.iter().map(|(id, label)| Opt::new(id.clone(), label.clone())));
        let saved_display = v("OVERLAY_DISPLAY");
        if !displays.iter().any(|o| o.value.as_ref() == saved_display) {
            displays.push(Opt::new(saved_display.clone(), "Disconnected display"));
        }
        SettingsForm {
            provider: fields::new_select(vec![Opt::new("openai", "OpenAI"), Opt::new("cursor", "Cursor")], &provider, window, cx),
            model: fields::new_select(model_options(&provider), if known { &model } else { "__custom__" }, window, cx),
            custom_model: fields::new_input(if known { "" } else { &model }, "Enter a model ID supported by the provider", false, window, cx),
            agent_key: fields::new_input("", "Enter your agent API key", true, window, cx),
            stt_provider: fields::new_select(
                vec![
                    Opt::new("macos", "On-device · Not available on Windows yet"),
                    Opt::new("openai", "OpenAI · Cloud"),
                    Opt::new("groq", "Groq · Cloud"),
                    Opt::new("auto", "Automatic · Based on available API key"),
                ],
                &v("STT_PROVIDER"),
                window,
                cx,
            ),
            audio_source: fields::new_select(
                vec![Opt::new("system", "System audio"), Opt::new("microphone", "Microphone"), Opt::new("both", "System audio and microphone")],
                &v("AUDIO_SOURCE"),
                window,
                cx,
            ),
            auto_answer: fields::new_select(vec![Opt::new("off", "Off"), Opt::new("on", "On · system audio only")], &v("AUTO_ANSWER"), window, cx),
            meeting_language: fields::new_select(languages.clone(), &v("MEETING_AUDIO_LANGUAGE"), window, cx),
            output_language: fields::new_select(languages, &v("OUTPUT_LANGUAGE"), window, cx),
            stt_key: fields::new_input("", "Enter your transcription API key", true, window, cx),
            shortcuts: SHORTCUT_FIELDS
                .iter()
                .chain(OVERLAY_SHORTCUT_FIELDS)
                .map(|(key, label)| (*key, *label, fields::new_input(&v(key), "", false, window, cx)))
                .collect(),
            opacity: fields::new_input(&v("OVERLAY_OPACITY"), "", false, window, cx),
            display: fields::new_select(displays, &saved_display, window, cx),
            auto_launch: fields::new_select(vec![Opt::new("off", "Off"), Opt::new("on", "On")], &v("AUTO_LAUNCH"), window, cx),
            workbench: WorkbenchForm::new(state, window, cx),
            model_provider: provider,
            saving: false,
        }
    }

    /// Re-fill the form from saved settings (`populateSettings`).
    pub fn reload_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.store.read(cx).state.clone();
        self.settings = Self::build_settings(&state, window, cx);
        self._settings_subscriptions = Self::subscribe_settings(&self.settings, window, cx);
        cx.notify();
    }

    /// The form values as the settings map sent to `save_settings`.
    pub fn settings_input(&self, cx: &App) -> Vec<(String, String)> {
        let f = &self.settings;
        let model = self.selected_model(cx);
        let mut out = vec![
            ("AGENT_PROVIDER".to_string(), fields::select_value(&f.provider, cx)),
            ("AGENT_MODEL".to_string(), model),
            ("AGENT_API_KEY".to_string(), fields::input_value(&f.agent_key, cx)),
            ("STT_PROVIDER".to_string(), fields::select_value(&f.stt_provider, cx)),
            ("AUDIO_SOURCE".to_string(), fields::select_value(&f.audio_source, cx)),
            ("AUTO_ANSWER".to_string(), fields::select_value(&f.auto_answer, cx)),
            ("MEETING_AUDIO_LANGUAGE".to_string(), fields::select_value(&f.meeting_language, cx)),
            ("OUTPUT_LANGUAGE".to_string(), fields::select_value(&f.output_language, cx)),
            ("STT_PROVIDER_API_KEY".to_string(), fields::input_value(&f.stt_key, cx)),
            ("OVERLAY_OPACITY".to_string(), fields::input_value(&f.opacity, cx)),
            ("OVERLAY_DISPLAY".to_string(), fields::select_value(&f.display, cx)),
            ("AUTO_LAUNCH".to_string(), fields::select_value(&f.auto_launch, cx)),
        ];
        for (key, _, input) in &f.shortcuts {
            out.push((key.to_string(), fields::input_value(input, cx)));
        }
        out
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
        Store::dispatch(&self.store, Action::Chat { question, screen, smart: false }, cx);
    }

    fn act(&self, action: Action) -> kit::Click {
        let store = self.store.clone();
        Box::new(move |_, _, cx| Store::dispatch(&store, action.clone(), cx))
    }

    fn sidebar(&self, state: &AppState) -> impl IntoElement {
        let nav = |id: &'static str, icon: &'static str, label: &'static str, page: Page, count: Option<usize>| {
            let active = state.page == page;
            let store = self.store.clone();
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(11.))
                .px(px(13.))
                .py(px(12.))
                .rounded(px(10.))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .text_color(if active { white() } else { t::nav_text().into() })
                .when(active, |d| {
                    d.bg(t::line()).shadow(vec![BoxShadow { color: rgba(0x514a4655).into(), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(1.), inset: true }])
                })
                .when(!active, |d| d.hover(|s| s.bg(t::nav_hover())))
                // On press and ahead of other listeners: an open dropdown closes on a press
                // outside it and keeps that press to itself.
                .capture_any_mouse_down(move |event, _, cx| {
                    if event.button == MouseButton::Left {
                        Store::dispatch(&store, Action::OpenPage(page), cx);
                    }
                })
                .child(div().w(px(22.)).font_family("Segoe UI Symbol").text_size(px(20.)).line_height(px(27.67)).text_color(t::nav_icon()).child(icon))
                .child(label)
                .when_some(count, |d, n| {
                    d.child(div().ml_auto().bg(t::count_bg()).text_color(t::count_text()).rounded(px(5.)).px(px(6.)).py(px(2.)).text_size(px(10.)).child(n.to_string()))
                })
        };
        let section = |label: &'static str| div().flex_none().text_size(px(10.)).text_color(t::nav_label()).pt(px(24.)).px(px(12.)).pb(px(8.)).child(label);
        let status = if state.busy {
            "Copilot is working"
        } else if state.listening {
            if state.live { "Listening to your meeting" } else { "Recording your meeting" }
        } else if state.focus_active() {
            "Meeting focus is on"
        } else {
            "Ready when you are"
        };
        div()
            .w(px(224.))
            .flex_none()
            .h_full()
            .bg(t::sidebar())
            .border_r_1()
            .border_color(t::line())
            .pt(px(66.))
            .px(px(16.))
            .pb(px(20.))
            .flex()
            .flex_col()
            .window_control_area(WindowControlArea::Drag)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(8.))
                    .pb(px(28.))
                    .child(img(crate::assets::app_icon()).size(px(34.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Meeting Copilot")
                            .child(div().mt(px(5.)).text_size(px(11.)).font_weight(FontWeight::NORMAL).text_color(t::muted()).child("Your personal copilot")),
                    ),
            )
            .child(
                div()
                    .id("nav")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(nav("nav-meeting", "◉", "Meeting", Page::Meeting, None))
                    .child(nav("nav-transcript", "✎", "Transcript", Page::Transcript, None))
                    .child(nav("nav-history", "◷", "History", Page::History, None))
                    .child(nav("nav-context", "▤", "Context library", Page::Context, Some(state.context_files.len())))
                    .when(!state.focus_active(), |d| {
                        d.child(section("WORK"))
                            .child(nav("nav-board", "▥", "Board", Page::Board, Some(state.workbench.open_count()).filter(|n| *n > 0)))
                            .child(nav("nav-projects", "◫", "Projects", Page::Projects, None))
                    })
                    .child(section("PERSONALIZE"))
                    .child(nav("nav-modes", "▦", "Modes", Page::Modes, None))
                    .child(nav("nav-settings", "⚙", "Settings", Page::Settings, None)),
            )
            .when(state.session_open(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .px(px(8.))
                        .py(px(10.))
                        .text_size(px(11.))
                        .text_color(t::footer_text())
                        .child(div().size(px(6.)).rounded_full().bg(t::dot_listening()))
                        .child("Meeting focus"),
                )
            })
            .child(
                div()
                    .flex_none()
                    .mt_auto()
                    .pt(px(18.))
                    .px(px(8.))
                    .border_t_1()
                    .border_color(t::line())
                    .text_size(px(11.))
                    .text_color(t::footer_text())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(div().size(px(6.)).mr(px(7.)).rounded_full().bg(if state.listening { t::dot_listening() } else { t::dot_ready() }))
                            .child(status),
                    )
                    .child(div().mt(px(8.)).text_size(px(10.)).text_color(t::footer_small()).child("Available from your system tray, too.")),
            )
    }

    /// The slim line under the title bar while Meeting focus was switched on by hand. During
    /// a session the pages stay as they are: nothing moves when listening starts.
    fn focus_line(&self, state: &AppState) -> Option<Div> {
        (state.focus_active() && !state.session_open()).then(|| {
            div()
                .flex_none()
                .h(px(38.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .px(px(34.))
                .bg(t::banner_bg())
                .border_t_1()
                .border_b_1()
                .border_color(t::banner_border())
                .text_size(px(12.))
                .text_color(t::banner_text())
                .child(div().flex_1().min_w_0().truncate().child("Meeting focus is on. Board and Projects are hidden, and their messages wait until it ends."))
                .child(
                    kit::secondary_button("leave-focus", "Leave focus", None, false, self.act(Action::Workbench(WorkbenchAction::LeaveFocus)))
                        .px(px(12.))
                        .py(px(4.))
                        .text_size(px(12.))
                        .relative()
                        .child(crate::ui::probe::probe("leaveFocus")),
                )
        })
    }

    fn titlebar(&self, state: &AppState) -> impl IntoElement {
        let caption = |id: &'static str, glyph: &'static str, area: WindowControlArea, close: bool| {
            div()
                .id(id)
                .w(px(46.))
                .h(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.))
                .text_color(t::privacy_label())
                .window_control_area(area)
                .hover(move |s| if close { s.bg(rgb(0xc42b1c)).text_color(white()) } else { s.bg(rgba(0xffffff12)) })
                .child(glyph)
        };
        div()
            .h(px(60.))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .pl(px(30.))
            .bg(rgba(0x272525f5))
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(t::titlebar_text())
            .window_control_area(WindowControlArea::Drag)
            .child(state.page.title())
            .child(
                div()
                    .flex()
                    .items_center()
                    .h_full()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .mr(px(30.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(t::privacy_label())
                            .child(img(crate::assets::app_icon()).size(px(18.)))
                            .child("Meeting Copilot"),
                    )
                    .when(!crate::shots::active(), |d| {
                        d.child(
                            div()
                                .flex()
                                .self_start()
                                .child(caption("min", "─", WindowControlArea::Min, false))
                                .child(caption("max", "☐", WindowControlArea::Max, false))
                                .child(caption("close", "✕", WindowControlArea::Close, true)),
                        )
                    }),
            )
    }

    fn meeting_page(&mut self, state: &AppState, cx: &mut Context<Self>) -> Div {
        let shortcut = |key: &str| Some(kit::shortcut_label(&state.setting(key)));
        let listening = state.listening;
        let busy = state.busy;
        let (title, description) = if listening {
            if state.live {
                ("Listening to the conversation", "Ask for help at any point. Listening continues.")
            } else {
                ("Recording a meeting clip", "Choose an action to stop and transcribe this clip.")
            }
        } else {
            ("Ready for your next meeting", "Capture the conversation from your meeting app.")
        };
        let capture_label = if listening {
            if state.live { "End session" } else { "Stop recording" }
        } else if state.session_started_at.is_some() {
            "Resume audio"
        } else {
            "Listen"
        };
        let is_error = state.overlay.status == crate::model::Status::Error;
        let reply_text = if is_error {
            state.overlay.text.clone()
        } else if busy && !state.overlay.text.is_empty() {
            state.overlay.text.clone()
        } else {
            state.latest_reply.clone()
        };
        let heading = if is_error {
            "Something needs attention"
        } else if busy {
            "Your copilot is working…"
        } else {
            "Your copilot’s response"
        };
        let mode = state.active_mode().cloned();
        let has_code = state.latest_reply.contains("```");

        let waveform = div()
            .size(px(38.))
            .flex_none()
            .flex()
            .gap(px(3.))
            .items_center()
            .justify_center()
            .bg(t::waveform_bg())
            .rounded(px(10.))
            .children([10., 18., 25., 18., 10., 25., 10.].map(|h| div().w(px(2.)).h(px(h)).rounded(px(2.)).bg(t::waveform_bar())));

        let session_card = div()
            .border_1()
            .border_color(t::line())
            .bg(t::card())
            .rounded(px(13.))
            .px(px(20.))
            .py(px(19.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .mb(px(18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(15.))
                    .child(waveform)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(kit::h2(title))
                            .child(div().mt(px(6.)).text_size(px(12.)).line_height(relative(1.5)).text_color(t::muted()).child(description)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .when_some(state.clock(), |d, c| d.child(div().text_size(px(14.)).child(c)))
                    .when(state.session_started_at.is_some(), |d| {
                        d.child(if listening {
                            kit::secondary_button("pause-session", "Pause audio", None, busy, self.act(Action::Pause))
                        } else {
                            kit::secondary_button("end-session", "End session", None, busy, self.act(Action::EndSession))
                        })
                    })
                    .child(kit::primary_button("capture", capture_label, shortcut("HOTKEY"), busy, self.act(Action::Capture))),
            );

        let conversation = (!state.conversation.is_empty()).then(|| {
            // `.conversation` is an <ol> with the default 1em (14 px) block margins.
            div().id("conversation").flex().flex_col().mt(px(4.)).mb(px(14.)).max_h(px(260.)).overflow_y_scroll().track_scroll(&self.page_state.conversation_scroll).children(state.conversation.iter().map(|turn| {
                div()
                    .flex_none()
                    .border_t_1()
                    .border_color(t::line())
                    .pt(px(12.))
                    .child(div().line_height(px(18.6)).text_size(px(12.)).font_weight(FontWeight::BOLD).text_color(t::conversation_q()).child(turn.question.clone()))
                    .child(div().mt(px(7.)).mb(px(12.)).child(markdown::render_at(&turn.answer, 13., t::ink().into())))
            }))
        });

        let store = self.store.clone();
        let screen_on = state.use_screen_context;
        let ask_card = kit::settings_card()
            .child(
                div()
                    .py(px(15.))
                    .border_b_1()
                    .border_color(t::line())
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(13.)).font_weight(FontWeight(550.)).child("Ask AI"))
                    .child(kit::text_button("clear-chat", "New chat", shortcut("CLEAR_CHAT_HOTKEY"), false, self.act(Action::NewChat))),
            )
            .child(
                div()
                    .my(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Mode")
                            .child(div().w(px(160.)).child(fields::select_sized(&self.mode_select, 32., 10.))),
                    )
                    .child(kit::text_button("new-mode", "New mode", None, false, {
                        let view = cx.entity();
                        Box::new(move |_, window, cx| {
                            view.update(cx, |v, cx| {
                                pages::open_mode_editor(v, None, window, cx);
                                Store::dispatch(&v.store, Action::OpenPage(Page::Modes), cx);
                            })
                        })
                    }))
                    .child(kit::text_button(
                        "edit-mode",
                        if mode.as_ref().is_some_and(|m| !m.built_in) { "Edit mode" } else { "Customize mode" },
                        None,
                        false,
                        {
                            let view = cx.entity();
                            Box::new(move |_, window, cx| {
                                view.update(cx, |v, cx| {
                                    pages::open_selected_mode(v, false, window, cx);
                                    Store::dispatch(&v.store, Action::OpenPage(Page::Modes), cx);
                                })
                            })
                        },
                    )),
            )
            .children(conversation)
            .child(div().mb(px(17.)).text_size(px(12.)).font_weight(FontWeight::MEDIUM).child("Your question"))
            .child(fields::textarea_el(&self.question, 120.).font_weight(FontWeight::NORMAL))
            .child(
                div()
                    .mt(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .id("chat-screen")
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .text_color(t::inline_check())
                            .cursor_pointer()
                            .on_click(move |_, _, cx| Store::dispatch(&store, Action::SetScreenContext(!screen_on), cx))
                            .child(kit::checkbox_square(screen_on, 13.))
                            .child("Use screen context"),
                    )
                    .when(state.chat_active, |d| d.child(kit::secondary_button("stop-chat", "Stop response", None, false, self.act(Action::CancelChat))))
                    .child(kit::primary_button("submit-chat", "Ask AI", shortcut("SCREEN_ASSIST_HOTKEY"), busy, {
                        let view = cx.entity();
                        Box::new(move |_, window, cx| view.update(cx, |v, cx| v.submit_question(window, cx)))
                    })),
            );

        let reply_card = div()
            .bg(t::card())
            .border_1()
            .border_color(t::line())
            .rounded(px(13.))
            .overflow_hidden()
            .child(
                div()
                    .px(px(19.))
                    .py(px(15.))
                    .border_b_1()
                    .border_color(t::line())
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(13.)).font_weight(FontWeight(550.)).child(heading))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .when(has_code, |d| {
                                d.child(kit::text_button("improve-solution", "Improve solution", None, busy || state.conversation.is_empty(), self.act(Action::ImproveSolution)))
                            })
                            .child(kit::text_button("copy-reply", "Copy response", None, state.latest_reply.is_empty(), self.act(Action::CopyReply))),
                    ),
            )
            .child(if reply_text.is_empty() {
                div().p(px(20.)).min_h(px(108.)).text_size(px(12.)).line_height(relative(1.8)).text_color(t::reply_empty()).child("Your response will appear here and in the floating overlay.")
            } else {
                div().p(px(20.)).min_h(px(108.)).child(markdown::render_at(&reply_text, 14., t::ink().into()))
            });

        let footer = div()
            .mt(px(14.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .text_size(px(11.))
            .text_color(t::muted())
            .child("Something on your screen?")
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(kit::text_button("ask-screenshot", "Ask from a screenshot", shortcut("SCREENSHOT_HOTKEY"), busy, self.act(Action::Screenshot)))
                    .child(kit::text_button("ask-full-screenshot", "Full screenshot", shortcut("FULL_SCREENSHOT_HOTKEY"), busy, self.act(Action::FullScreenshot))),
            );

        div()
            .children(self.banner(state))
            .child(
                div()
                    .pt(px(18.))
                    .mb(px(30.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(20.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().mb(px(15.)).text_size(px(10.)).text_color(t::eyebrow()).child("YOUR COPILOT, IN THE MOMENT"))
                            .child(kit::h1("What’s on your mind?"))
                            .child(kit::subtitle("Ask anything. Your screen and conversation add the context.")),
                    )
                    .child(kit::secondary_button("open-widget", "Open floating widget", shortcut("OVERLAY_TOGGLE_HOTKEY"), busy, self.act(Action::ToggleOverlay))),
            )
            .child(session_card)
            .child(ask_card)
            .child(reply_card)
            .child(footer)
    }

    fn banner(&self, state: &AppState) -> Option<Div> {
        (!state.configuration_error.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .border_1()
                .border_color(t::banner_border())
                .bg(t::banner_bg())
                .rounded(px(9.))
                .px(px(15.))
                .py(px(12.))
                .text_size(px(12.))
                .line_height(relative(1.65))
                .mb(px(20.))
                .text_color(t::banner_text())
                .child(state.configuration_error.clone())
                .child(kit::text_button("banner-settings", "Open settings →", None, false, self.act(Action::OpenPage(Page::Settings))).text_size(px(11.)).text_color(t::banner_button()))
        })
    }

    fn transcript_page(&mut self, state: &AppState, max_height: f32) -> Div {
        let text = state.transcript.trim().to_string();
        let empty = text.is_empty();
        // `renderTranscript`: follow new speech unless the user scrolled up.
        if text != self.last_transcript {
            let scroll = &self.page_state.transcript_scroll;
            if f32::from(scroll.max_offset().y + scroll.offset().y) <= 48. {
                scroll.scroll_to_bottom();
            }
            self.last_transcript = text.clone();
        }
        div()
            .child(div().mb(px(30.)).child(kit::h1("Transcript")).child(kit::subtitle("What the copilot has heard in this meeting.")))
            .child(
                div()
                    .bg(t::card())
                    .border_1()
                    .border_color(t::line())
                    .rounded(px(13.))
                    .overflow_hidden()
                    .child(
                        div()
                            .px(px(19.))
                            .py(px(15.))
                            .border_b_1()
                            .border_color(t::line())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_size(px(13.)).font_weight(FontWeight(550.)).child("Live transcript"))
                            .child(kit::text_button("copy-transcript", "Copy transcript", None, empty, self.act(Action::CopyTranscript))),
                    )
                    .child(if empty {
                        div()
                            .id("transcript")
                            .p(px(20.))
                            .min_h(px(108.))
                            .text_size(px(12.))
                            .line_height(relative(1.8))
                            .text_color(t::reply_empty())
                            .child(if state.live {
                                "Start listening from Meeting. Recognized speech will appear here and stay until the next meeting starts."
                            } else {
                                "Cloud transcripts appear when you pause or stop recording."
                            })
                    } else {
                        div()
                            .id("transcript")
                            .p(px(20.))
                            .min_h(px(108.))
                            .max_h(px(max_height))
                            .overflow_y_scroll()
                            .track_scroll(&self.page_state.transcript_scroll)
                            .text_size(px(14.))
                            .line_height(relative(1.75))
                            .child(text)
                    }),
            )
    }

    fn settings_page(&mut self, state: &AppState, cx: &mut Context<Self>) -> Div {
        let f = &self.settings;
        let provider = fields::select_value(&f.provider, cx);
        let model = fields::select_value(&f.model, cx);
        let stt = fields::select_value(&f.stt_provider, cx);
        let stealth_hint = if state.stealth_available {
            format!("Press {} to restore the app, even while it is working. Restarting restores normal mode.", kit::shortcut_label(&state.setting("STEALTH_HOTKEY")))
        } else {
            "Stealth mode requires an available restore shortcut. Check Settings for shortcut conflicts.".to_string()
        };
        let shortcut_grid = |fields_list: &[(&'static str, &'static str, Entity<InputState>)], keys: &[(&str, &str)], store: &Entity<Store>| {
            let defaults = store.read(cx).state.shortcut_defaults.clone();
            div().grid().grid_cols(2).gap(px(18.)).children(fields_list.iter().filter(|(k, _, _)| keys.iter().any(|(kk, _)| kk == k)).map(|(key, label, input)| {
                let fallback = defaults.get(*key).cloned().unwrap_or_default();
                let input2 = input.clone();
                kit::field(*label, fields::input_el(input)).child(kit::text_button(SharedString::from(format!("reset-{key}")), "Reset", None, false, Box::new(move |_, window, cx| {
                    let fallback = fallback.clone();
                    input2.update(cx, |i, cx| i.set_value(fallback, window, cx));
                })).self_start())
            }))
        };
        let custom = model == "__custom__";
        div()
            .child(div().mb(px(30.)).child(kit::h1("Settings")).child(kit::subtitle("Choose how your copilot listens and thinks.")))
            .child(
                kit::settings_card()
                    .child(kit::settings_heading_tight(
                        "Stealth mode",
                        Some("Hide the app from the taskbar, Alt+Tab, and the system tray. The floating overlay lets clicks pass through to your meeting, without taking focus. Use keyboard shortcuts to show, hide, move, scroll, and adjust it."),
                    ))
                    .child(
                        div()
                            .mb(px(16.))
                            .p(px(12.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(t::warning_border())
                            .bg(t::warning_bg())
                            .text_size(px(11.))
                            .line_height(relative(1.7))
                            .text_color(t::warning_text())
                            .child("Screen-share protection is best effort. On Windows, full-screen sharing in Meet, Slack, or Teams may still show the overlay. Share a specific app window and verify the viewer’s screen before relying on it."),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(16.))
                            .child(div().text_size(px(11.)).text_color(t::muted()).line_height(relative(1.5)).child(stealth_hint))
                            .child(kit::secondary_button("screen-share-protection", "Screen-share protection", None, state.stealth, self.act(Action::ToggleScreenShareProtection)).when(state.screen_share_protection, |b| b.border_color(t::accent())))
                            .child(kit::secondary_button("enter-stealth", "Enter stealth mode", Some(kit::shortcut_label(&state.setting("STEALTH_HOTKEY"))), !state.stealth_available, self.act(Action::ToggleStealth))),
                    ),
            )
            .child(
                kit::settings_card()
                    .child(kit::settings_heading("AI agent", Some("The service that generates your answers and meeting notes.")))
                    .child(
                        div()
                            .grid()
                            .grid_cols(2)
                            .gap(px(18.))
                            .child(kit::field("Provider", fields::select_el(&f.provider)))
                            .child(kit::field("Model", fields::select_el(&f.model)).child(kit::small_hint(model_hint(&provider, &model)))),
                    )
                    .when(custom, |d| d.child(kit::field("Provider model ID", fields::input_el(&f.custom_model)).mt(px(17.))))
                    .child(
                        kit::field("API key", fields::input_el(&f.agent_key)).mt(px(17.)).child(kit::small_hint(if state.has_agent_key {
                            "A key is configured. Leave blank to keep it, or enter a replacement. Keys are saved in Windows Credential Manager on this PC."
                        } else {
                            "Keys are saved in Windows Credential Manager on this PC."
                        })),
                    ),
            )
            .child(
                kit::settings_card()
                    .child(kit::settings_heading("Transcription", Some("Choose on-device transcription or a cloud service that receives audio in short segments.")))
                    .child(kit::field("Speech provider", fields::select_el(&f.stt_provider)).mb(px(17.)))
                    .child(
                        div()
                            .grid()
                            .grid_cols(2)
                            .gap(px(18.))
                            .child(kit::field("Audio source", fields::select_el(&f.audio_source)))
                            .child(kit::field("Auto-answer interview prompts", fields::select_el(&f.auto_answer)))
                            .child(kit::field("Meeting audio language", fields::select_el(&f.meeting_language)))
                            .child(kit::field("AI output language", fields::select_el(&f.output_language))),
                    )
                    .child(
                        div()
                            .mt(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(kit::secondary_button("check-permissions", "Check Windows permissions", None, false, self.act(Action::CheckPermissions)))
                            .when(state.microphone_denied, |d| d.child(kit::text_button("allow-microphone", "Allow microphone", None, false, self.act(Action::OpenMicrophoneSettings)))),
                    )
                    .when_some(state.permission_status.clone(), |d, text| d.child(div().mt(px(10.)).text_size(px(11.)).text_color(t::muted()).child(text)))
                    .when(stt != "macos", |d| {
                        d.child(
                            kit::field("Transcription API key", fields::input_el(&f.stt_key)).mt(px(17.)).child(kit::small_hint(if state.has_stt_key {
                                "A key is configured. Leave blank to keep it, or enter a replacement."
                            } else {
                                "Use a key from your selected transcription provider."
                            })),
                        )
                    }),
            )
            .child(
                kit::settings_card()
                    .child(kit::settings_heading("Keyboard shortcuts", Some("Use Alt for Option and CommandOrControl for Ctrl. To disable a shortcut, clear its field. Reset restores the default.")))
                    .child(shortcut_grid(&f.shortcuts, SHORTCUT_FIELDS, &self.store)),
            )
            .child(
                kit::settings_card()
                    .child(kit::settings_heading(
                        "Overlay shortcuts",
                        Some("Control the panel without switching away from your meeting. Hiding it keeps the latest reply and prevents streaming updates from showing it again. These shortcuts also work while an agent is busy."),
                    ))
                    .child(shortcut_grid(&f.shortcuts, OVERLAY_SHORTCUT_FIELDS, &self.store)),
            )
            .child(
                kit::settings_card()
                    .child(kit::settings_heading("Overlay appearance", Some("Choose how opaque the floating reply panel is.")))
                    .child(kit::field("Default opacity (%)", fields::input_el(&f.opacity)).child(kit::small_hint(
                        "30% is more transparent; 100% is fully opaque. Applies when saved, on startup, and when resetting the overlay. Keyboard shortcuts can still adjust it temporarily.",
                    ))),
            )
            .child(
                kit::settings_card()
                    .child(kit::settings_heading("Desktop", None))
                    .child(div().grid().grid_cols(2).gap(px(18.)).child(kit::field("Overlay display", fields::select_el(&f.display))).child(kit::field("Open at login", fields::select_el(&f.auto_launch)))),
            )
            .child(projects::settings_section(&f.workbench, cx))
            .child(github_ui::settings_section(self, state))
            .child(people_ui::settings_section(self, state, &cx.entity(), cx))
    }

    fn save_bar(&self, state: &AppState) -> impl IntoElement {
        let blocked = state.busy || state.listening || state.session_started_at.is_some() || self.settings.saving;
        let hint = if state.listening {
            "Stop listening before saving settings."
        } else if state.busy {
            "Wait for the current action to finish."
        } else {
            "Changes apply immediately after saving."
        };
        div()
            .flex_none()
            .bg(t::surface())
            .child(
                div()
                    .max_w(px(1100.))
                    .mx_auto()
                    .px(px(34.))
                    .py(px(15.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(18.))
                    .text_size(px(11.))
                    .text_color(t::muted())
                    .child(hint)
                    .child(kit::primary_button("save-settings", "Save settings", None, blocked, {
                        let view = self.view.clone();
                        Box::new(move |_, _, cx| {
                            if let Some(view) = view.upgrade() {
                                view.update(cx, |v, cx| v.save_settings(cx));
                            }
                        })
                    })),
            )
    }

    fn notice(&self, state: &AppState) -> Option<impl IntoElement> {
        let notice = state.notice.as_ref()?;
        let link = notice.link.filter(|page| !page.is_work() || !state.focus_active());
        let ttl = if notice.error || link.is_some() { 9 } else { 4 };
        (notice.at.elapsed().as_secs() < ttl).then(|| {
            div().absolute().bottom(px(24.)).left_0().right_0().flex().justify_center().child(
                div()
                    .max_w(px(600.))
                    .bg(if notice.error { t::notice_error_bg() } else { t::notice_bg() })
                    .text_color(t::notice_text())
                    .px(px(20.))
                    .py(px(14.))
                    .border_1()
                    .border_color(t::notice_border())
                    .rounded(px(10.))
                    .text_size(px(12.))
                    .shadow_lg()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().min_w_0().child(notice.text.clone()))
                    .when_some(link, |d, page| d.child(kit::secondary_button("notice-link", format!("Open {}", page.title()), None, false, self.act(Action::OpenPage(page))).px(px(10.)).py(px(6.)).occlude())),
            )
        })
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
        crate::ui::probe::clear();
        // `.transcript-body { max-height: min(60vh, 560px) }`
        let transcript_max = (f32::from(window.viewport_size().height) * 0.6).min(560.);
        let page: Div = match state.page {
            Page::Meeting => self.meeting_page(&state, cx),
            Page::Transcript => self.transcript_page(&state, transcript_max),
            Page::Settings => self.settings_page(&state, cx),
            Page::History => pages::history_page(self, &state, transcript_max, cx),
            Page::Context => pages::context_page(self, &state, cx),
            Page::Board => board::board_page(self, &state, cx),
            Page::Projects => projects::projects_page(self, &state, cx),
            // The pages come with the new shell; until then nothing leads here.
            Page::Code | Page::Pulls => div(),
            Page::Modes => pages::modes_page(self, &state, cx),
        };
        let _ = noop;
        div()
            .size_full()
            .relative()
            .flex()
            .flex_row()
            .track_focus(&self.focus)
            .bg(t::surface())
            .text_color(t::ink())
            .font_family(t::FONT)
            .text_size(px(14.))
            .line_height(relative(1.33))
            .child(self.sidebar(&state))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(self.titlebar(&state))
                    .children(self.focus_line(&state))
                    .child(
                        div()
                            .id("main")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.main_scroll)
                            .child(div().max_w(px(1100.)).mx_auto().px(px(34.)).pt(px(30.)).pb(px(42.)).child(page)),
                    )
                    .when(state.page == Page::Settings, |d| d.child(self.save_bar(&state)))
                    .when_some((state.page == Page::Board).then(|| board::ticket_actions(self, &state, cx)).flatten(), |d, bar| {
                        // Its own background and top border, so a list that runs under it reads as scrollable.
                        d.child(div().flex_none().bg(t::settings_card()).border_t_1().border_color(t::line()).child(div().max_w(px(1100.)).mx_auto().px(px(34.)).child(bar)))
                    })
                    .when_some((state.page == Page::Modes).then(|| pages::mode_actions(self, &state, cx)).flatten(), |d, bar| {
                        d.child(
                            div().flex_none().bg(t::surface()).child(
                                div().max_w(px(1100.)).mx_auto().pl(px(34. + 205. + 28.)).pr(px(34.)).child(bar.border_t_1().border_color(t::line())),
                            ),
                        )
                    }),
            )
            .children(self.notice(&state))
    }
}

/// Keeps `InputEvent` in scope for page modules that subscribe to inputs.
pub type _InputEvent = InputEvent;
