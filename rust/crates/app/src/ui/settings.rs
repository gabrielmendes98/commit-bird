//! Settings: the models and shortcuts to choose from, the form, and its page.
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::kit::{self, Tone};
use crate::ui::probe::probe;
use crate::ui::projects::{self, WorkbenchForm};
use crate::ui::workspace::WorkspaceView;
use crate::ui::{github, people};

/// A part of the page another place can lead to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Github,
    People,
}

impl Section {
    /// The probe at its top.
    pub fn probe(self) -> &'static str {
        match self {
            Section::Github => "settingsGithub",
            Section::People => "settingsPeople",
        }
    }
}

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

impl WorkspaceView {
    /// The form's live behaviour. The fields are rebuilt after every save, so these are too.
    pub(super) fn subscribe_settings(f: &SettingsForm, window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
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
        for select in [&f.model, &f.stt_provider] {
            subs.push(cx.subscribe_in(select, window, |_, _, _: &fields::Picked, _, cx| cx.notify()));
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

    pub(super) fn build_settings(state: &AppState, window: &mut Window, cx: &mut App) -> SettingsForm {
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

    /// The page: the whole form, with the save bar at the foot of the window.
    pub(super) fn settings_page(&mut self, state: &AppState, cx: &mut Context<Self>) -> Div {
        let f = &self.settings;
        let provider = fields::select_value(&f.provider, cx);
        let model = fields::select_value(&f.model, cx);
        let stt = fields::select_value(&f.stt_provider, cx);
        let stealth_hint = if state.stealth_available {
            format!("Press {} to restore the app, even while it is working. Restarting restores normal mode.", kit::shortcut_chip(&state.setting("STEALTH_HOTKEY")))
        } else {
            "Stealth mode requires an available restore shortcut. Check Settings for shortcut conflicts.".to_string()
        };
        let shortcut_grid = |fields_list: &[(&'static str, &'static str, Entity<InputState>)], keys: &[(&str, &str)], store: &Entity<Store>| {
            let defaults = store.read(cx).state.shortcut_defaults.clone();
            div().grid().grid_cols(2).gap(px(16.)).children(fields_list.iter().filter(|(k, _, _)| keys.iter().any(|(kk, _)| kk == k)).map(|(key, label, input)| {
                let fallback = defaults.get(*key).cloned().unwrap_or_default();
                let changed = input.read(cx).value().as_ref() != fallback;
                let input2 = input.clone();
                kit::text_field(input).label(*label).when(changed, |field| {
                    field.trailing(kit::icon_button(SharedString::from(format!("reset-{key}")), kit::icons::RESET, "Reset").size(24., 16.).on_click(move |_, window, cx| {
                        let fallback = fallback.clone();
                        input2.update(cx, |i, cx| i.set_value(fallback, window, cx));
                    }))
                })
            }))
        };
        let custom = model == "__custom__";
        let marked = |section: Section, card: Div| div().relative().child(probe(section.probe())).child(card);
        div()
            .max_w(t::SETTINGS)
            .mx_auto()
            .child(
                kit::settings_card()
                    .child(kit::settings_heading(
                        "Stealth mode",
                        Some("Hide the app from the taskbar, Alt+Tab, and the system tray. The floating overlay lets clicks pass through to your meeting, without taking focus. Use keyboard shortcuts to show, hide, move, scroll, and adjust it."),
                    ))
                    .child(div().mb(px(16.)).child(kit::banner(
                        Tone::Warn,
                        "Screen-share protection is best effort. On Windows, full-screen sharing in Meet, Slack, or Teams may still show the overlay. Share a specific app window and verify the viewer’s screen before relying on it.",
                    )))
                    .child(kit::help(stealth_hint).mb(px(16.)))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(16.))
                            .child(
                                kit::switch("screen-share-protection", state.screen_share_protection)
                                    .label("Screen-share protection")
                                    .disabled(state.stealth)
                                    .on_change(self.change(Action::ToggleScreenShareProtection)),
                            )
                            .child(div().flex_1())
                            .child(kit::button("enter-stealth", "Enter stealth mode").raised().shortcut(state.setting("STEALTH_HOTKEY")).disabled(!state.stealth_available).on_click(self.act(Action::ToggleStealth))),
                    ),
            )
            .child(
                kit::settings_card()
                    .child(kit::settings_heading("AI agent", Some("The service that generates your answers and meeting notes.")))
                    .child(
                        div()
                            .grid()
                            .grid_cols(2)
                            .gap(px(16.))
                            .child(kit::select(&f.provider).label("Provider"))
                            .child(kit::select(&f.model).label("Model").help(model_hint(&provider, &model))),
                    )
                    .when(custom, |d| d.child(div().mt(px(16.)).child(kit::text_field(&f.custom_model).label("Provider model ID"))))
                    .child(
                        div().mt(px(16.)).child(kit::text_field(&f.agent_key).label("API key").help(if state.has_agent_key {
                            "A key is configured. Leave blank to keep it, or enter a replacement. Keys are saved in Windows Credential Manager on this PC."
                        } else {
                            "Keys are saved in Windows Credential Manager on this PC."
                        })),
                    ),
            )
            .child(
                kit::settings_card()
                    .child(kit::settings_heading("Transcription", Some("Choose on-device transcription or a cloud service that receives audio in short segments.")))
                    .child(div().mb(px(16.)).child(kit::select(&f.stt_provider).label("Speech provider")))
                    .child(
                        div()
                            .grid()
                            .grid_cols(2)
                            .gap(px(16.))
                            .child(kit::select(&f.audio_source).label("Audio source"))
                            .child(kit::select(&f.auto_answer).label("Auto-answer interview prompts"))
                            .child(kit::select(&f.meeting_language).label("Meeting audio language"))
                            .child(kit::select(&f.output_language).label("AI output language")),
                    )
                    .child(
                        div()
                            .mt(px(16.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(kit::button("check-permissions", "Check Windows permissions").raised().on_click(self.act(Action::CheckPermissions)))
                            .when(state.microphone_denied, |d| d.child(kit::button("allow-microphone", "Allow microphone").link().on_click(self.act(Action::OpenMicrophoneSettings)))),
                    )
                    .when_some(state.permission_status.clone(), |d, text| d.child(kit::help(text).mt(px(8.))))
                    .when(stt != "macos", |d| {
                        d.child(
                            div().mt(px(16.)).child(kit::text_field(&f.stt_key).label("Transcription API key").help(if state.has_stt_key {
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
                    .child(kit::text_field(&f.opacity).label("Default opacity (%)").help(
                        "30% is more transparent; 100% is fully opaque. Applies when saved, on startup, and when resetting the overlay. Keyboard shortcuts can still adjust it temporarily.",
                    )),
            )
            .child(
                kit::settings_card()
                    .child(kit::settings_heading("Desktop", None))
                    .child(div().grid().grid_cols(2).gap(px(16.)).child(kit::select(&f.display).label("Overlay display")).child(kit::select(&f.auto_launch).label("Open at login"))),
            )
            .child(projects::settings_section(&f.workbench, cx))
            .child(marked(Section::Github, github::settings_section(self, state)))
            .child(marked(Section::People, people::settings_section(self, state, &cx.entity(), cx)))
    }

    /// What saving does now, or why it waits, and the button.
    pub(super) fn save_bar(&self, state: &AppState) -> Div {
        let blocked = state.busy || state.listening || state.session_started_at.is_some() || self.settings.saving;
        let hint = if state.listening {
            "Stop listening before saving settings."
        } else if state.session_started_at.is_some() {
            "End the session before saving settings."
        } else if state.busy {
            "Wait for the current action to finish."
        } else {
            "Changes apply immediately after saving."
        };
        let view = self.view.clone();
        kit::composer()
            .child(div().flex_1().min_w_0().cut().type_label().text_color(t::help()).child(hint))
            .child(kit::button("save-settings", "Save settings").save().disabled(blocked).probe("saveSettings").on_click(move |_, _, cx| {
                if let Some(view) = view.upgrade() {
                    view.update(cx, |v, cx| v.save_settings(cx));
                }
            }))
    }
}
