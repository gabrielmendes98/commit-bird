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
            ("composer-2.5", "Composer 2.5 (Default)", Some("Uses Composer through your Cursor account.")),
            ("auto", "Automatic", Some("Cursor chooses a model for each request.")),
        ],
        _ => vec![
            ("gpt-6.2-sol", "GPT-6.2 Sol · Recommended", Some("Good for meeting help, follow-ups and technical questions.")),
            ("gpt-6.2-sol-fast", "GPT-6.2 Sol · Fast", Some("The same model on the Fast tier, at a higher price.")),
            ("gpt-6.2-sol-ultrafast", "GPT-6.2 Sol · Ultrafast", Some("The same model on the Ultrafast tier. Costs more and needs API project access.")),
            ("gpt-6.1-terra", "GPT-6.1 Terra · Screenshots & visual reasoning", Some("Understands screenshots and diagrams well.")),
            ("gpt-6-luna", "GPT-6 Luna · Lower cost", Some("For focused questions and short summaries.")),
            ("gpt-6.2-astra", "GPT-6.2 Astra · Complex questions", Some("The strongest for hard reasoning and system design. Slower, at a higher price.")),
            ("gpt-5.4-mini", "GPT-5.4 mini · Efficient coding & vision", Some("Quick answers about code and screenshots.")),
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
    let hint = hint.unwrap_or(if custom { "Enter a model ID of your provider." } else { "An older model." });
    format!("{hint} Availability depends on your API account.")
}

pub(super) fn section(view: &WorkspaceView, state: &AppState, cx: &App) -> Div {
    let f = &view.settings;
    let provider = fields::select_value(&f.provider, cx);
    let model = fields::select_value(&f.model, cx);
    super::fields()
        .child(kit::select(&f.provider).label("Provider"))
        .child(super::field(kit::select(&f.model).label("Model").probe("modelSelect"), model_hint(&provider, &model)))
        .when(model == "__custom__", |d| d.child(kit::text_field(&f.custom_model).label("Provider model ID")))
        .child(super::field(super::key::key_field(&f.agent_key, "API key", state.has_agent_key, "agentKey"), super::key_help(state.has_agent_key)))
}
