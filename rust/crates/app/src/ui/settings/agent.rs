//! "AI agent": the service that answers, its model and its key.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::model::AppState;
use crate::ui::fields::{self, Opt};
use crate::ui::kit;
use crate::ui::workspace::WorkspaceView;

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

pub(super) fn section(view: &WorkspaceView, state: &AppState, cx: &App) -> Div {
    let f = &view.settings;
    let provider = fields::select_value(&f.provider, cx);
    let model = fields::select_value(&f.model, cx);
    super::fields()
        .child(kit::select(&f.provider).label("Provider"))
        .child(kit::select(&f.model).label("Model").help(model_hint(&provider, &model)))
        .when(model == "__custom__", |d| d.child(kit::text_field(&f.custom_model).label("Provider model ID")))
        .child(kit::text_field(&f.agent_key).label("API key").help(if state.has_agent_key {
            "A key is configured. Leave blank to keep it, or enter a replacement. Keys are saved in Windows Credential Manager on this PC."
        } else {
            "Keys are saved in Windows Credential Manager on this PC."
        }))
}
