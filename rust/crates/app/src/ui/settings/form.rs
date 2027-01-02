//! The form of Settings: its fields, what it compares with, and how it is saved.
use commit_bird_core::workbench::WorkbenchSettings;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;

use super::meeting_agent::AgentForm;
use super::agent::{agent_models, model_options};
use super::code::CodeForm;
use super::rooms::RoomsForm;
use super::shortcuts::Shortcut;
use super::{Navigation, Section};
use crate::controller::{Action, Store};
use crate::model::AppState;
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::projects::WorkbenchForm;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::FOCUS_HOTKEY;

/// In the empty field of a key. A stored one has its dots there (`key.rs`).
fn key_prompt(saved: bool) -> &'static str {
    if saved { "" } else { "Enter your API key" }
}

pub struct SettingsForm {
    pub provider: SelectBox,
    pub model: SelectBox,
    pub custom_model: Entity<InputState>,
    pub agent_key: Entity<InputState>,
    pub stt_provider: SelectBox,
    pub audio_source: SelectBox,
    pub auto_answer: bool,
    pub meeting_detection: bool,
    pub meeting_exclusions: u32,
    pub meeting_language: SelectBox,
    pub output_language: SelectBox,
    pub stt_key: Entity<InputState>,
    pub shortcuts: Vec<Shortcut>,
    /// What the last keys lacked, while a shortcut is recorded.
    pub(super) missing: Option<&'static str>,
    pub opacity: Entity<InputState>,
    pub display: SelectBox,
    pub auto_launch: bool,
    pub appearance: crate::theme::Appearance,
    pub workbench: WorkbenchForm,
    pub code: CodeForm,
    pub agent: AgentForm,
    pub rooms: RoomsForm,
    /// The provider whose models the Model list shows.
    pub model_provider: String,
    /// The main settings as the form showed them when it was filled: what is different now is
    /// not saved. The settings of the workbench are compared with the stored ones instead,
    /// because folders that are added on the Projects page reach the form by themselves.
    filled: Vec<(String, String)>,
    /// Where the person is in Settings. It stays when the form is filled again.
    pub place: Navigation,
}

impl WorkspaceView {
    /// The form's live behaviour. The fields are rebuilt after every save, so these are too.
    pub(in crate::ui) fn subscribe_settings(f: &SettingsForm, window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        let mut subs = vec![cx.subscribe_in(&f.provider, window, |this, select, _: &fields::Picked, window, cx| {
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
        for select in [&f.model, &f.stt_provider, &f.audio_source, &f.meeting_language, &f.output_language, &f.display, &f.code.shell, &f.code.code_cli, &f.code.review_cli, &f.agent.service] {
            subs.push(cx.subscribe_in(select, window, |_, _, _: &fields::Picked, _, cx| cx.notify()));
        }
        let inputs = [&f.custom_model, &f.agent_key, &f.stt_key, &f.opacity].into_iter().chain([&f.code.folder, &f.agent.key, &f.agent.address, &f.agent.name, &f.agent.model]).chain(f.rooms.inputs());
        for input in inputs {
            // The bar at the foot follows what is typed.
            subs.push(cx.subscribe_in(input, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
            subs.push(fields::on_enter(input, window, cx, |this, _, cx| this.save_settings(cx)));
        }
        subs.push(cx.observe_window_activation(window, |this, window, cx| {
            // The keys go to another app now.
            if !window.is_window_active() {
                this.stop_recording(cx);
            }
        }));
        subs.extend(f.place.subscriptions(window, cx));
        subs
    }

    /// `selectedModel`.
    fn selected_model(&self, cx: &App) -> String {
        self.settings.model_value(cx)
    }

    pub(super) fn save_settings(&mut self, cx: &mut Context<Self>) {
        let state = &self.store.read(cx).state;
        if state.busy || state.listening || state.session_started_at.is_some() {
            return;
        }
        let input = self.settings_input(cx);
        let workbench = self.settings.workbench_input(state, cx);
        // First the keys: what is saved fills the form again, and that empties their fields.
        let keys: Vec<Action> = super::meeting_agent::save_key(self, cx).into_iter().chain(self.settings.rooms.typed_keys(cx)).collect();
        for key in keys {
            Store::dispatch(&self.store, key, cx);
        }
        Store::dispatch(&self.store, Action::SaveAllSettings(input, workbench), cx);
    }

    pub(in crate::ui) fn build_settings(state: &AppState, window: &mut Window, cx: &mut App) -> SettingsForm {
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
        let mut form = SettingsForm {
            provider: fields::new_select(vec![Opt::new("openai", "OpenAI"), Opt::new("codex", "Codex CLI · Your own sign-in").icon(crate::ui::kit::icons::Mark::Codex), Opt::new("claude", "Claude Code · Your own sign-in").icon(crate::ui::kit::icons::AGENT), Opt::new("cursor", "Cursor"), Opt::new("included", "Commit Bird · Included")], &provider, window, cx),
            model: fields::new_select(model_options(&provider), if known { &model } else { "__custom__" }, window, cx),
            custom_model: fields::new_input(if known { "" } else { &model }, "Enter a model ID supported by the provider", false, window, cx),
            agent_key: fields::new_input("", key_prompt(state.has_agent_key), true, window, cx),
            stt_provider: fields::new_select(
                vec![
                    Opt::new("included", "Commit Bird · Included"),
                    Opt::new("macos", "On-device · macOS 26+"),
                    Opt::new("openai", "OpenAI · Cloud"),
                    Opt::new("groq", "Groq · Cloud"),
                    Opt::new("auto", if state.has_stt_key { "Automatic · OpenAI with saved key" } else if cfg!(target_os = "macos") { "Automatic · On-device only" } else { "Choose a speech provider" }),
                ].into_iter().filter(|o| o.value.as_ref() != "macos" || v("STT_PROVIDER") == "macos"
                    || commit_bird_platform::macos_major_version().is_some_and(|version| version >= 26)).collect(),
                &v("STT_PROVIDER"),
                window,
                cx,
            ),
            audio_source: fields::new_select(
                vec![Opt::new("system", "System audio"), Opt::new("microphone", "Microphone"), Opt::new("both", "System audio and microphone")]
                    .into_iter().filter(|o| crate::readiness::mic_supported() || o.value.as_ref() == "system" || o.value.as_ref() == v("AUDIO_SOURCE")).collect(),
                &v("AUDIO_SOURCE"),
                window,
                cx,
            ),
            auto_answer: v("AUTO_ANSWER") == "on",
            meeting_exclusions: state.workbench.settings.meeting_exclusions.unwrap_or_default(),
            meeting_detection: state.workbench.settings.meeting_detection.unwrap_or(true),
            meeting_language: fields::new_select(languages.clone(), &v("MEETING_AUDIO_LANGUAGE"), window, cx),
            output_language: fields::new_select(languages, &v("OUTPUT_LANGUAGE"), window, cx),
            stt_key: fields::new_input("", key_prompt(state.has_stt_key), true, window, cx),
            shortcuts: Shortcut::all(state),
            missing: None,
            opacity: fields::new_input(&v("OVERLAY_OPACITY"), "", false, window, cx),
            display: fields::new_select(displays, &saved_display, window, cx),
            auto_launch: v("AUTO_LAUNCH") == "on",
            appearance: state.workbench.settings.appearance.unwrap_or_default(),
            workbench: WorkbenchForm::new(state),
            code: CodeForm::new(state, window, cx),
            agent: AgentForm::new(state, window, cx),
            rooms: RoomsForm::new(state, window, cx),
            model_provider: provider,
            filled: Vec::new(),
            place: Navigation::new(window, cx),
        };
        form.filled = form.input(cx);
        form
    }

    /// Re-fill the form from saved settings (`populateSettings`).
    pub fn reload_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.store.read(cx).state.clone();
        let place = self.settings.place.clone();
        self.speech_check = Default::default();
        self.settings = SettingsForm { place, ..Self::build_settings(&state, window, cx) };
        self._settings_subscriptions = Self::subscribe_settings(&self.settings, window, cx);
        cx.notify();
    }

    /// "Reset": everything as it is stored.
    pub(super) fn reset_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.model_selections.clear();
        self.reload_settings(window, cx);
    }

    /// The form values as the settings map sent to `save_settings`.
    pub fn settings_input(&self, cx: &App) -> Vec<(String, String)> {
        self.settings.input(cx)
    }

    /// Whether something in the form is not saved.
    pub(in crate::ui) fn settings_changed(&self, state: &AppState, cx: &App) -> bool {
        let f = &self.settings;
        let workbench = f.workbench_input(state, cx);
        let stored = &state.workbench;
        let code = [workbench.shell.is_some(), workbench.code_cli.is_some(), workbench.review_cli.is_some(), workbench.pair_programming.is_some(), workbench.sessions_folder.is_some()].contains(&true);
        f.appearance != stored.settings.appearance.unwrap_or_default()
            || workbench.meeting_exclusions.is_some()
            || f.meeting_detection != stored.settings.meeting_detection.unwrap_or(true)
            || code || workbench.rooms.is_some() || !f.rooms.typed_keys(cx).is_empty() || workbench.agent.is_some() ||!f.agent.typed_key(cx).0.trim().is_empty() || workbench.focus_hotkey != stored.focus_hotkey || workbench.repo_folders != stored.repo_folders || f.input(cx) != f.filled
    }

    /// Opens a section at its top.
    pub(in crate::ui) fn show_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        self.settings.place.section = section;
        super::speech_check::follow(self, cx);
        self.main_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }
}

impl SettingsForm {
    /// The part that is kept with the Board.
    fn workbench_input(&self, state: &AppState, cx: &App) -> WorkbenchSettings {
        let mut input = self.workbench.input();
        input.appearance = Some(self.appearance);
        // Older profiles omit this setting. Editing another section should not add it.
        input.meeting_exclusions = (self.meeting_exclusions != state.workbench.settings.meeting_exclusions.unwrap_or_default())
            .then_some(self.meeting_exclusions);
        input.meeting_detection = (self.meeting_detection != state.workbench.settings.meeting_detection.unwrap_or(true))
            .then_some(self.meeting_detection);
        input.focus_hotkey = self.shortcuts.iter().find(|s| s.key == FOCUS_HOTKEY).map(Shortcut::stored).unwrap_or_default();
        self.code.fill(&mut input, &state.workbench.settings, cx);
        if crate::agents::CAN_SEND_AGENT {
            input.agent = self.agent.changed(state.workbench.settings.agent.as_ref(), cx);
        }
        input.rooms = self.rooms.changed(state.workbench.settings.rooms.as_ref(), cx);
        input
    }

    fn model_value(&self, cx: &App) -> String {
        let model = fields::select_value(&self.model, cx);
        if model == "__custom__" { fields::input_value(&self.custom_model, cx) } else { model }
    }

    fn input(&self, cx: &App) -> Vec<(String, String)> {
        let f = self;
        let switch = |on: bool| if on { "on" } else { "off" }.to_string();
        let model = self.model_value(cx);
        let provider = fields::select_value(&f.provider, cx);
        // Its field is not on the page with a CLI. Empty keeps the saved key.
        let agent_key = if matches!(provider.as_str(), "codex" | "claude" | "included") { String::new() } else { fields::input_value(&f.agent_key, cx) };
        let mut out = vec![
            ("AGENT_PROVIDER".to_string(), provider),
            ("AGENT_MODEL".to_string(), model),
            ("AGENT_API_KEY".to_string(), agent_key),
            ("STT_PROVIDER".to_string(), fields::select_value(&f.stt_provider, cx)),
            ("AUDIO_SOURCE".to_string(), fields::select_value(&f.audio_source, cx)),
            ("AUTO_ANSWER".to_string(), switch(f.auto_answer)),
            ("MEETING_AUDIO_LANGUAGE".to_string(), fields::select_value(&f.meeting_language, cx)),
            ("OUTPUT_LANGUAGE".to_string(), fields::select_value(&f.output_language, cx)),
            ("STT_PROVIDER_API_KEY".to_string(), fields::input_value(&f.stt_key, cx)),
            ("OVERLAY_OPACITY".to_string(), fields::input_value(&f.opacity, cx)),
            ("OVERLAY_DISPLAY".to_string(), fields::select_value(&f.display, cx)),
            ("AUTO_LAUNCH".to_string(), switch(f.auto_launch)),
        ];
        out.extend(f.shortcuts.iter().filter(|s| s.key != FOCUS_HOTKEY).map(|s| (s.key.to_string(), s.stored())));
        out
    }
}
