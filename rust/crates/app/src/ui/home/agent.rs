//! "Send an agent to a meeting": the dialog, and the line that says where the agent is.
use commit_bird_ai::meeting_agent::{AgentStatus, MeetingLink, Venue};
use commit_bird_core::workbench::agent_runs::AgentService;
use commit_bird_core::workbench::keys::Secret;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::act;
use crate::agents::{self, AgentAction};
use crate::controller::{Action, Store};
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, one_line};

const SEND: &str = "Send an agent to a meeting";
const NO_PROJECT: &str = "";
const PEOPLE_KNOW: &str = "The people in this meeting know that it is being transcribed";

fn action(action: AgentAction) -> Action {
    Action::Workbench(WorkbenchAction::Agent(action))
}

/// What is typed into the dialog. The link stays here and goes when the dialog does.
pub struct AgentFields {
    link: Entity<InputState>,
    name: Entity<InputState>,
    project: SelectBox,
    consent: bool,
}

impl AgentFields {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            link: fields::new_input("", "https://meet.google.com/abc-defg-hij", false, window, cx),
            name: fields::new_input("", "Notes · Commit Bird", false, window, cx),
            project: fields::new_select(vec![], "", window, cx),
            consent: false,
        }
    }
}

/// Starts with an empty link and no tick every time: people are told for each meeting.
pub(in crate::ui) fn open(view: &Entity<WorkspaceView>, window: &mut Window, cx: &mut App) {
    if !agents::CAN_SEND_AGENT { return; }
    view.update(cx, |v, cx| {
        if v.audio.testing() { v.audio.stop(); }
        v.audio.panel = crate::ui::audio::Panel::Closed;
        let w = &v.store.read(cx).state.workbench;
        let name = agents::default_name(&w.settings.agent.clone().unwrap_or_default(), agents::person(commit_bird_core::config::env_os("COMMIT_BIRD_DATA_DIR").is_some() || crate::shots::active()).as_deref());
        let mut projects = vec![Opt::new(NO_PROJECT, "No tickets")];
        projects.extend(w.projects_in(&w.active().id).into_iter().map(|p| Opt::new(p.id.clone(), one_line(&p.name))));
        let chosen = w.auto_project().map(|p| p.id.clone()).unwrap_or_default();
        let form = &mut v.page_state.agent;
        form.consent = false;
        form.link.update(cx, |i, cx| i.set_value("", window, cx));
        form.name.update(cx, |i, cx| i.set_value(name, window, cx));
        fields::set_select(&form.project, Some(projects), &chosen, window, cx);
        Store::dispatch(&v.store, action(AgentAction::OpenForm), cx);
    });
}

/// The way to the dialog on the start page. Not while an agent is in a meeting: its line is there.
pub(super) fn start(state: &AppState, cx: &mut Context<WorkspaceView>) -> Option<Div> {
    if !agents::CAN_SEND_AGENT { return None; }
    let entity = cx.entity();
    let button = kit::button("send-agent", "Send a meeting agent").quiet().icon(icons::AGENT).probe("sendAgent").on_click(move |_, window, cx| open(&entity, window, cx));
    (!state.session_open() && state.workbench.agent.active().is_none()).then(|| div().mt(px(15.)).pt(px(10.))
        .border_t_1().border_color(t::divider()).flex().items_center().gap(px(5.)).justify_center()
        .child(kit::help("Can’t attend?")).child(button))
}

/// The same in the header, when there are messages on the page.
pub(super) fn tool(state: &AppState, cx: &mut Context<WorkspaceView>) -> Option<kit::IconButton> {
    if !agents::CAN_SEND_AGENT { return None; }
    let entity = cx.entity();
    let button = kit::icon_button("send-agent", icons::AGENT, SEND).probe("sendAgent").on_click(move |_, window, cx| open(&entity, window, cx));
    state.workbench.agent.active().is_none().then_some(button)
}

/// Where the agent is, or what is left of one of before. On top of Meeting and of Transcript.
pub(super) fn line(view: &WorkspaceView, state: &AppState) -> Option<Div> {
    let agent = &state.workbench.agent;
    let press = |id: &'static str, label: &'static str, probe: &'static str, what: AgentAction| kit::button(id, label).raised().probe(probe).on_click(act(&view.store, action(what)));
    if let Some(run) = &agent.run {
        let place = run.place.map_or_else(|| "Meeting agent".to_string(), |place| format!("Agent in {place}"));
        let (tone, sign) = match &run.status {
            Some(AgentStatus::Failed(_)) => (Some(Tone::Warn), icons::WARNING),
            _ => (None, icons::AGENT),
        };
        let words = match &run.trouble {
            Some(trouble) if !run.over => format!("{} {trouble} It tries again by itself.", run.words()),
            _ => run.words(),
        };
        let button = if run.over { press("agent-dismiss", "Dismiss", "agentDismiss", AgentAction::Dismiss) } else { press("agent-back", "Call it back", "agentBack", AgentAction::CallBack).disabled(run.called_back) };
        return Some(kit::header_line(sign, tone, place, words).child(button).child(crate::ui::probe::probe("agentLine")));
    }
    let left = agent.left.first()?;
    let service = left.service.label();
    let (title, words, button) = if left.meeting_id.is_some() {
        (format!("{service} still has a copy"), "The meeting of the agent is saved here, and its copy at the service is not deleted yet.", press("agent-delete", "Delete there", "agentDelete", AgentAction::DeleteThere(left.id.clone())))
    } else {
        ("An agent was in a meeting".to_string(), "The app did not see how it ended. Its transcript is still at the service.", press("agent-fetch", "Fetch the transcript", "agentFetch", AgentAction::Fetch(left.id.clone())))
    };
    let forget = kit::button("agent-forget", "Dismiss").quiet().probe("agentForget").on_click(act(&view.store, action(AgentAction::Forget(left.id.clone()))));
    Some(kit::header_line(icons::AGENT, None, title, words).child(button).child(forget).child(crate::ui::probe::probe("agentLeft")))
}

/// Stands for the state of the app: call it in every frame of the page.
pub fn dialog(state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let entity = cx.entity();
    kit::dialog_when(agents::CAN_SEND_AGENT && state.workbench.agent.form.is_some(), "send-agent", window, cx, move |_, cx| build(&entity, cx));
}

fn build(entity: &Entity<WorkspaceView>, cx: &mut App) -> kit::Dialog {
    let view = entity.read(cx);
    let w = &view.store.read(cx).state.workbench;
    let (fields, form) = (&view.page_state.agent, w.agent.form.clone().unwrap_or_default());
    let (service, has_key, sending) = (w.agent_service(), w.has_agent_service_key(), w.agent.sending);
    let typed = fields::input_value(&fields.link, cx);
    let venue = MeetingLink::parse(&typed).ok().map(|link| link.venue);
    let store = view.store.clone();
    let listening = view.store.read(cx).state.session_open();

    let body = if has_key {
        let consent = entity.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .when_some(form.problem.clone(), |d, problem| d.child(kit::banner(Tone::Bad, problem)))
            .child(kit::text_field(&fields.link).label("Link of the meeting").probe("agentLink"))
            .child(kit::text_field(&fields.name).label("Name in the meeting").help("Everybody in the meeting sees it.").probe("agentName"))
            .when(fields.project.read(cx).options.len() > 1, |d| d.child(kit::select(&fields.project).label("When the meeting ends, create tickets for").probe("agentProject")))
            .child(notes(service, venue, listening))
            .child(div().flex().flex_col().gap(px(8.)).child(kit::help(agents::CONSENT)).child(kit::checkbox("agent-consent", fields.consent, PEOPLE_KNOW).probe("agentConsent").on_change(move |on, _, cx| {
                consent.update(cx, |v, cx| {
                    v.page_state.agent.consent = on;
                    cx.notify();
                })
            })))
            .into_any_element()
    } else {
        kit::banner(Tone::Info, format!("An agent is sent by a service with your own account there, now {}. Choose the service and add its key first.", service.label())).into_any_element()
    };

    let close = store.clone();
    let dialog = kit::dialog(SEND).sentence("For meetings you can’t attend. A visible bot requests to join now.")
        .body(body).focus_first(fields.link.read(cx).focus_handle(cx)).on_close(move |_, cx| Store::dispatch(&close, action(AgentAction::CloseForm), cx));
    if !has_key {
        let open = entity.clone();
        return dialog.action(kit::button("agent-settings", "Open settings").primary().probe("agentSettings").on_click(move |_, _, cx| {
            open.update(cx, |v, cx| {
                Store::dispatch(&v.store, action(AgentAction::CloseForm), cx);
                Store::dispatch(&v.store, Action::OpenPage(crate::model::Page::Settings), cx);
                v.show_section(crate::ui::settings::Section::MeetingAgent, cx);
            })
        }));
    }
    let (send, ready) = (entity.clone(), fields.consent && !typed.trim().is_empty() && !sending);
    dialog.action(kit::button("agent-send", if sending { "Sending…" } else { "Send the agent" }).primary().disabled(!ready).probe("agentSend").on_click(move |_, _, cx| {
        send.update(cx, |v, cx| {
            let form = &v.page_state.agent;
            let project = Some(fields::select_value(&form.project, cx)).filter(|id| id != NO_PROJECT);
            let what = AgentAction::Send { link: Secret(fields::input_value(&form.link, cx)), name: fields::input_value(&form.name, cx), project, consent: form.consent };
            Store::dispatch(&v.store, action(what), cx);
        })
    }))
}

/// What leaves this PC, and what is special about the service and the meeting.
fn notes(service: AgentService, venue: Option<Venue>, listening: bool) -> Div {
    let name = service.label();
    let mut notes = vec![format!("{name} gets this link and the sound of the meeting. It charges your own account there.")];
    notes.push(if service.writes_in_chat() { "The agent writes one line into the chat that says what it does.".into() } else { format!("{name} cannot write into the chat of the meeting, so tell the people yourself.") });
    if venue == Some(Venue::Zoom) {
        notes.push("Zoom is experimental: it asks agents that join from outside an account to be authorized, so this one may not get in.".into());
    }
    if listening {
        notes.push("This PC is listening too. If it is the same meeting, you get it twice.".into());
    }
    let row = |text: String| div().flex().gap(px(8.)).child(kit::icon(icons::INFO, 16.).flex_none().mt(px(1.)).text_color(t::muted())).child(div().flex_1().min_w_0().type_small().text_color(t::help()).child(text));
    div().flex().flex_col().gap(px(6.)).children(notes.into_iter().map(row))
}
