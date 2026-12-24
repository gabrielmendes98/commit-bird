//! "Meeting agent": the service that sends an agent to a remote meeting, and the key for it.
use commit_bird_core::workbench::agent_runs::AgentService;
use commit_bird_core::workbench::keys::Secret;
use commit_bird_core::workbench::settings::{AGENT_MODEL, AgentSettings};
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::agents;
use crate::controller::Action;
use crate::model::AppState;
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::kit;
use crate::ui::workspace::WorkspaceView;

pub struct AgentForm {
    pub service: SelectBox,
    pub key: Entity<InputState>,
    pub address: Entity<InputState>,
    pub name: Entity<InputState>,
    pub model: Entity<InputState>,
    pub keep: bool,
}

impl AgentForm {
    pub fn new(state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        let w = &state.workbench;
        let s = w.settings.agent.clone().unwrap_or_default();
        let services = AgentService::ALL.into_iter().map(|service| Opt::new(service.id(), service.label())).collect();
        let usual = agents::default_name(&AgentSettings::default(), agents::person(commit_bird_core::config::env_os("COMMIT_BIRD_DATA_DIR").is_some() || crate::shots::active()).as_deref());
        Self {
            service: fields::new_select(services, s.service.id(), window, cx),
            key: fields::new_input("", "Paste the key of your account there", true, window, cx),
            address: fields::new_input(s.address.as_deref().unwrap_or_default(), "The address of the service", false, window, cx),
            name: fields::new_input(s.name.as_deref().unwrap_or_default(), &usual, false, window, cx),
            model: fields::new_input(s.model.as_deref().unwrap_or_default(), AGENT_MODEL, false, window, cx),
            keep: s.keep_at_service,
        }
    }

    pub fn chosen(&self, cx: &App) -> AgentService {
        let id = fields::select_value(&self.service, cx);
        AgentService::ALL.into_iter().find(|service| service.id() == id).unwrap_or_default()
    }

    /// The settings of the form, or none when nothing changed, which keeps the stored ones.
    pub fn changed(&self, stored: Option<&AgentSettings>, cx: &App) -> Option<AgentSettings> {
        let text = |input| Some(fields::input_value(input, cx).trim().to_string()).filter(|v| !v.is_empty());
        let form = AgentSettings { service: self.chosen(cx), address: text(&self.address), name: text(&self.name), model: text(&self.model), keep_at_service: self.keep };
        (form != stored.cloned().unwrap_or_default()).then_some(form)
    }

    pub fn typed_key(&self, cx: &App) -> Secret {
        Secret(fields::input_value(&self.key, cx))
    }
}

pub(super) fn section(view: &WorkspaceView, state: &AppState, cx: &App) -> Div {
    let (f, service) = (&view.settings.agent, view.settings.agent.chosen(cx));
    let saved = state.workbench.agent.keys.contains(&service);
    let label = match service {
        AgentService::Skribby => "API key of Skribby",
        AgentService::Vexa => "API key of Vexa",
    };
    let prices = SharedString::from(service.prices());
    div()
        .child(
            super::fields()
                .child(kit::select(&f.service).label("Service").probe("agentService"))
                .child(super::field(super::key::key_field(&f.key, label, saved, "agentKey"), super::key_help(saved)))
                .child(
                    kit::labelled("Prices", kit::code_line("copy-prices", prices))
                        .help(format!("{} charges your own account there, for the time an agent is in a meeting and for the transcription. The app knows no price.", service.label())),
                ),
        )
        .child(
            super::fields()
                .child(kit::text_field(&f.name).label("Name in the meeting").help("Everybody in the meeting sees it. Say whose notes these are.").probe("agentSettingsName"))
                .when(service == AgentService::Skribby, |d| d.child(kit::text_field(&f.model).label("Speech model").help("With most models the words come when the meeting is over. A real-time model of Skribby shows them while people speak.").probe("agentModel")))
                .child(kit::text_field(&f.address).label("Address").help(format!("Empty means {}. Change it only for a service that your team runs itself.", service.address())).probe("agentAddress")),
        )
        .child(
            super::rows().child(
                kit::settings_row("Keep at the service", "Off: the service is asked to delete its recording and transcript as soon as the meeting is saved here.")
                    .control(kit::switch("agent-keep", f.keep).probe("agentKeep").on_change(view.edit(|f, on| f.agent.keep = on)))
                    .last(),
            ),
        )
        .child(kit::help(agents::CONSENT).mt(px(16.)))
        .when(state.workbench.agent.active().is_some(), |d| d.child(kit::help("An agent is in a meeting. What you change here counts for the next one.").mt(px(8.))))
}

/// The action that stores a typed key.
pub(super) fn save_key(view: &WorkspaceView, cx: &App) -> Option<Action> {
    let key = view.settings.agent.typed_key(cx);
    (!key.0.trim().is_empty()).then(|| Action::Workbench(crate::workbench::WorkbenchAction::SaveKey { key: view.settings.agent.chosen(cx).key(), value: key }))
}
