//! An agent in a remote meeting (`commit_bird_ai::meeting_agent`): sent by a person, one at a time,
//! followed on the workbench runtime while everything else goes on. What it heard is saved like any
//! other meeting, and then the service is asked to delete its copy.
//!
//! The link of the meeting is used once, for the request that sends the agent. Neither it nor a
//! passcode is in a file, the state or a message. `agent-runs.json` keeps the id of a run until its words are saved, so
//! that they can be fetched after the app was closed; nothing is fetched by itself.
use std::sync::Arc;
use std::time::{Duration, Instant};

use commit_bird_ai::meeting_agent::{AgentError, AgentStatus, Cause, Invitation, MeetingAgent, MeetingLink, News, Outcome, Pace, Segment, follow, meeting_agent};
use commit_bird_core::history::{meeting_title, now_ms};
use commit_bird_core::workbench::agent_runs::{AgentRun, AgentRuns, AgentService};
use commit_bird_core::workbench::keys::{Secret, WorkbenchKeys};
use commit_bird_core::workbench::meetings::{MeetingExtras, Source, Speaker, Spoken, single_line};
use commit_bird_core::workbench::settings::{AGENT_NAME_MAX, AgentSettings};
use gpui_kit::Context;

use crate::controller::{Store, StoreEvent};
use crate::meetings::Ended;
use crate::model::Page;
use crate::workbench::{Message, WorkbenchState, quoted};

/// Only internal builds can start unattended meetings. Old runs can still be
/// recovered or deleted without enabling new invitations.
pub(crate) const CAN_SEND_AGENT: bool = cfg!(feature = "meeting-agent");

/// The end of the name of every agent.
const APP: &str = "Commit Bird";
pub const CONSENT: &str = "Transcribing a meeting can need the consent of the people in it. Tell them before you start.";
pub(crate) const NO_CONSENT: &str = "Confirm that the people in this meeting know that it is being transcribed.";

#[derive(Clone, Debug)]
pub enum AgentAction {
    OpenForm,
    CloseForm,
    Send { link: Secret, name: String, project: Option<String>, consent: bool },
    CallBack,
    /// Takes the status line of a run that is over away.
    Dismiss,
    /// Follows a run of before the app was closed.
    Fetch(String),
    /// Asks the service again to delete its copy.
    DeleteThere(String),
    /// Forgets a run on this PC. The service keeps what it has.
    Forget(String),
}

/// The dialog that sends an agent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentForm {
    pub problem: Option<String>,
}

/// A run, as the pages show it.
#[derive(Clone, Debug)]
pub struct AgentView {
    id: String,
    /// "Google Meet". Not known for a run of before.
    pub place: Option<&'static str>,
    pub status: Option<AgentStatus>,
    /// Since when it is in the meeting.
    inside: Option<Instant>,
    pub trouble: Option<String>,
    pub called_back: bool,
    pub over: bool,
    /// Who said what so far, as it will be saved.
    pub transcript: String,
    pub speakers: Vec<Speaker>,
}

impl AgentView {
    fn new(id: String, place: Option<&'static str>) -> Self {
        Self { id, place, status: None, inside: None, trouble: None, called_back: false, over: false, transcript: String::new(), speakers: Vec::new() }
    }

    /// Where the agent is, for a person.
    pub fn words(&self) -> String {
        match &self.status {
            None => "Asking the service about the agent…".into(),
            Some(_) if self.called_back && !self.over => "Coming back…".into(),
            Some(AgentStatus::Joining) => "Asking to join…".into(),
            Some(AgentStatus::Waiting) => "Waiting to be let in".into(),
            Some(AgentStatus::InMeeting) => {
                let seconds = self.inside.map_or(0, |since| since.elapsed().as_secs());
                format!("In the meeting · {}:{:02}", seconds / 60, seconds % 60)
            }
            Some(AgentStatus::Finishing) => "Finishing the transcript…".into(),
            Some(AgentStatus::Ended) => "Ended".into(),
            Some(AgentStatus::Refused(why) | AgentStatus::Failed(why)) => why.clone(),
        }
    }

    fn hear(&mut self, lines: &[Segment]) {
        let mut spoken = Spoken::default();
        lines.iter().for_each(|line| spoken.say(line.speaker.as_deref(), &line.text));
        (self.transcript, self.speakers) = (spoken.transcript(), spoken.speakers());
    }

    /// A run that nobody sent, for the stills.
    pub fn example(status: AgentStatus, lines: &[(&str, &str)]) -> Self {
        let mut view = Self::new("example".into(), Some("Google Meet"));
        let line = |(n, (who, said)): (usize, &(&str, &str))| Segment { speaker: Some(who.to_string()), start_ms: n as i64, text: said.to_string() };
        view.hear(&lines.iter().enumerate().map(line).collect::<Vec<_>>());
        view.status = Some(status);
        view
    }
}

#[derive(Clone, Debug, Default)]
pub struct AgentState {
    /// The services that have a key here.
    pub keys: Vec<AgentService>,
    pub form: Option<AgentForm>,
    /// The service was asked and did not answer yet. Closing the dialog does not change that.
    pub sending: bool,
    pub run: Option<AgentView>,
    /// Runs whose words were not fetched, or whose copy at the service is not deleted.
    pub left: Arc<Vec<AgentRun>>,
}

impl AgentState {
    /// The run that is not over.
    pub fn active(&self) -> Option<&AgentView> {
        self.run.as_ref().filter(|run| !run.over)
    }
}

impl WorkbenchState {
    /// The service of Settings.
    pub fn agent_service(&self) -> AgentService {
        self.settings.agent.as_ref().map(|a| a.service).unwrap_or_default()
    }

    pub fn has_agent_service_key(&self) -> bool {
        self.agent.keys.contains(&self.agent_service())
    }
}

/// What is kept beside the state: the list of runs, the keys, and the client of the run.
pub struct AgentWork {
    runs: AgentRuns,
    /// All keys of the workbench, those of the rooms too.
    pub(crate) keys: WorkbenchKeys,
    client: Option<Arc<dyn MeetingAgent>>,
}

impl AgentWork {
    /// With the problem of a list that cannot be read.
    pub fn new(dir: std::path::PathBuf) -> (Self, Option<String>) {
        let mut runs = AgentRuns::new(dir);
        let problem = runs.load().err();
        (Self { runs, keys: WorkbenchKeys::default(), client: None }, problem)
    }

    pub fn publish(&self, state: &mut WorkbenchState) {
        state.agent.keys = AgentService::ALL.into_iter().filter(|service| self.keys.get(service.key()).is_some()).collect();
        let running = state.agent.active().map(|run| run.id.clone());
        state.agent.left = Arc::new(self.runs.list().iter().filter(|run| Some(&run.id) != running.as_ref()).cloned().collect());
    }
}

/// The name in the meeting, unless another one is in Settings: whose notes these are, and the app.
pub fn default_name(settings: &AgentSettings, person: Option<&str>) -> String {
    let usual = || match person {
        Some(person) => format!("Notes for {person} · {APP}"),
        None => format!("Notes · {APP}"),
    };
    settings.name.clone().unwrap_or_else(usual)
}

/// Whose notes the agent takes: the name of the account of this PC, when it is the name of somebody.
pub fn person(isolated: bool) -> Option<String> {
    // The name of the PC of whoever runs the tests has no place in them.
    let name = std::env::var("USERNAME").ok().filter(|_| !isolated)?;
    let first = single_line(&name).split([' ', '.', '_']).next().unwrap_or_default().to_string();
    let somebody = first.chars().count() >= 2 && first.chars().all(char::is_alphabetic) && !["user", "admin", "administrator", "owner", "guest", "test", "pc"].contains(&first.to_lowercase().as_str());
    let mut letters = first.chars();
    letters.next().filter(|_| somebody).map(|c| c.to_uppercase().chain(letters).collect())
}

/// The line the agent writes into the chat when it joins.
fn notice(name: &str) -> String {
    format!("{}: this meeting is being transcribed with {APP}.", name.split(" · ").next().unwrap_or(name))
}

fn pace() -> Pace {
    if commit_bird_core::config::env_os("COMMIT_BIRD_AUTOMATION").is_some() || cfg!(test) {
        return Pace { look: Duration::from_millis(200), longest: Duration::from_secs(1), give_up: Duration::from_secs(10) };
    }
    Pace::default()
}

/// Where the key and the link go. A test says it with `COMMIT_BIRD_AGENT_BASE_URL` and never reaches a
/// real service. Anywhere else only Settings counts: the environment can come from a `.env` file that
/// happens to be there, and Settings would still show the usual address.
fn service_at(isolated: bool, given: Option<&str>, settings: &AgentSettings) -> Result<String, String> {
    match given {
        _ if !isolated => Ok(settings.address().to_string()),
        Some(base) => Ok(format!("{}/{}", base.trim_end_matches('/'), settings.service.id())),
        None => Err("The agent service is off while the app runs with a data folder of its own.".into()),
    }
}

impl Store {
    pub(crate) fn agent_action(&mut self, action: AgentAction, cx: &mut Context<Self>) {
        if !CAN_SEND_AGENT && matches!(action, AgentAction::OpenForm | AgentAction::Send { .. }) {
            return;
        }
        let agent = &mut self.state.workbench.agent;
        match action {
            AgentAction::OpenForm => {
                if agent.active().is_none() {
                    agent.form = Some(AgentForm::default());
                }
            }
            AgentAction::CloseForm => agent.form = None,
            AgentAction::Dismiss => {
                if agent.active().is_none() {
                    agent.run = None;
                }
            }
            AgentAction::Send { link, name, project, consent } => {
                if let Err(problem) = self.send_agent(&link, &name, project.as_deref(), consent, cx) {
                    self.state.workbench.agent.form = Some(AgentForm { problem: Some(problem) });
                }
            }
            AgentAction::CallBack => self.call_agent_back(cx),
            AgentAction::Fetch(id) => self.fetch_agent(&id, cx),
            AgentAction::DeleteThere(id) => self.delete_at_service(&id, cx),
            AgentAction::Forget(id) => self.forget_run(&id, cx),
        }
        cx.emit(StoreEvent::WorkbenchChanged);
    }

    /// Stores a key of the workbench. An empty one changes nothing, as in the rest of Settings.
    pub(crate) fn save_workbench_key(&mut self, key: &'static str, value: &Secret, cx: &mut Context<Self>) {
        if !value.0.trim().is_empty() {
            self.set_workbench_key(key, &value.0, cx);
        }
    }

    pub(crate) fn remove_workbench_key(&mut self, key: &'static str, cx: &mut Context<Self>) {
        self.set_workbench_key(key, "", cx);
    }

    fn set_workbench_key(&mut self, key: &'static str, value: &str, cx: &mut Context<Self>) {
        let (Some(s), Some(w)) = (self.services.as_ref(), self.workbench.as_mut()) else { return };
        let saved = w.agent.keys.set(s.settings.secrets.as_ref(), key, value);
        w.publish_keys(&mut self.state.workbench);
        if let Err(e) = saved {
            self.notify_user(e, true, cx);
        }
        cx.emit(StoreEvent::WorkbenchChanged);
    }

    /// Reads the keys once, when the workbench starts.
    pub(crate) fn load_workbench_keys(&mut self) {
        if let (Some(s), Some(w)) = (self.services.as_ref(), self.workbench.as_mut()) {
            w.agent.keys = WorkbenchKeys::load(s.settings.secrets.as_ref(), &s.env);
            w.publish_keys(&mut self.state.workbench);
        }
    }

    /// The client for a service, with the address and the key of Settings.
    fn agent_client(&self, service: AgentService) -> Result<Arc<dyn MeetingAgent>, String> {
        let (Some(s), Some(w)) = (self.services.as_ref(), self.workbench.as_ref()) else { return Err("This action is not available in preview mode.".into()) };
        let settings = self.state.workbench.settings.agent.clone().unwrap_or_default();
        if settings.service != service {
            return Err(format!("This agent was sent with {}. Choose it in Settings, Meeting agent, first.", service.label()));
        }
        let Some(key) = w.agent.keys.get(service.key()) else { return Err(format!("Add your key of {} in Settings, Meeting agent.", service.label())) };
        let address = service_at(w.isolated(), commit_bird_core::config::env_value(&s.env, "COMMIT_BIRD_AGENT_BASE_URL").map(String::as_str), &settings)?;
        meeting_agent(service, &address, settings.model(), key)
    }

    fn send_agent(&mut self, link: &Secret, name: &str, project: Option<&str>, consent: bool, cx: &mut Context<Self>) -> Result<(), String> {
        if self.state.workbench.agent.sending || self.state.workbench.agent.active().is_some() {
            return Err("An agent is already in a meeting. One at a time.".into());
        }
        let link = MeetingLink::parse(&link.0)?;
        let name: String = single_line(name).chars().take(AGENT_NAME_MAX).collect();
        if name.is_empty() {
            return Err("Give the agent a name. The people in the meeting see it.".into());
        }
        if !consent {
            return Err(NO_CONSENT.into());
        }
        let service = self.state.workbench.agent_service();
        let client = self.agent_client(service)?;
        let workspace = self.state.workbench.active().id;
        self.set_auto_project(project, cx);
        let place = link.venue.label();
        let invitation = Invitation { link, notice: notice(&name), name };
        let Some(w) = self.workbench.as_ref() else { return Ok(()) };
        let sending = w.runtime().spawn({
            let client = client.clone();
            async move { client.send(&invitation).await }
        });
        self.state.workbench.agent.form = Some(AgentForm::default());
        self.state.workbench.agent.sending = true;
        cx.spawn(async move |this, cx| {
            let sent = sending.await;
            let _ = this.update(cx, |store, cx| {
                store.state.workbench.agent.sending = false;
                let problem = match sent {
                    Ok(Ok(id)) => {
                        store.state.workbench.agent.form = None;
                        let run = AgentRun { id, service, started_at: now_ms(), workspace: Some(workspace), meeting_id: None };
                        store.keep_run(run.clone(), cx);
                        store.follow_agent(run, client, Some(place), cx);
                        None
                    }
                    Ok(Err(e)) => Some(e.text),
                    Err(_) => Some("The agent could not be sent.".into()),
                };
                match (problem, store.state.workbench.agent.form.as_mut()) {
                    (None, _) => {}
                    (problem, Some(form)) => form.problem = problem,
                    // The dialog was closed meanwhile.
                    (Some(problem), None) => store.workbench_message(Message::error(format!("The agent was not sent. {problem}")), cx),
                }
                cx.emit(StoreEvent::WorkbenchChanged);
            });
        })
        .detach();
        Ok(())
    }

    fn keep_run(&mut self, run: AgentRun, cx: &mut Context<Self>) {
        let Some(w) = self.workbench.as_mut() else { return };
        let kept = w.agent.runs.keep(run);
        w.agent.publish(&mut self.state.workbench);
        if let Err(e) = kept {
            self.workbench_message(Message::error(format!("The agent could not be written down, so its transcript cannot be fetched after the app was closed. {e}")), cx);
        }
    }

    fn forget_run(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(w) = self.workbench.as_mut() else { return };
        let forgotten = w.agent.runs.forget(id);
        w.agent.publish(&mut self.state.workbench);
        if let Err(e) = forgotten {
            self.workbench_message(Message::error(e), cx);
        }
    }

    /// Follows a run to its end. `place` is there when it was sent just now.
    fn follow_agent(&mut self, run: AgentRun, client: Arc<dyn MeetingAgent>, place: Option<&'static str>, cx: &mut Context<Self>) {
        let Some(w) = self.workbench.as_mut() else { return };
        w.agent.client = Some(client.clone());
        self.state.workbench.agent.run = Some(AgentView::new(run.id.clone(), place));
        w.agent.publish(&mut self.state.workbench);
        let (send, mut news) = tokio::sync::mpsc::unbounded_channel();
        let following = w.runtime().spawn({
            let id = run.id.clone();
            async move { follow(client, &id, pace(), move |n| drop(send.send(n))).await }
        });
        cx.spawn(async move |this, cx| {
            while let Some(one) = news.recv().await {
                if this.update(cx, |store, cx| store.agent_news(&run.id, one, cx)).is_err() {
                    return;
                }
            }
            let gone = || Err(AgentError { cause: Cause::Later, text: "The agent could not be followed.".into() });
            let outcome = following.await.unwrap_or_else(|_| gone());
            let _ = this.update(cx, |store, cx| {
                store.agent_ended(run, place.is_some(), outcome, cx);
                cx.emit(StoreEvent::WorkbenchChanged);
            });
        })
        .detach();
    }

    fn agent_news(&mut self, id: &str, news: News, cx: &mut Context<Self>) {
        let Some(view) = self.state.workbench.agent.run.as_mut().filter(|view| view.id == id) else { return };
        match news {
            News::Status(status) => {
                if status == AgentStatus::InMeeting && view.inside.is_none() {
                    view.inside = Some(Instant::now());
                    self.agent_clock(cx);
                }
                if let Some(view) = self.state.workbench.agent.run.as_mut() {
                    view.status = Some(status);
                }
            }
            News::Lines(lines) => view.hear(&lines),
            News::Trouble(trouble) => view.trouble = trouble,
        }
        cx.emit(StoreEvent::WorkbenchChanged);
    }

    /// Moves the time beside "In the meeting" while the agent is there.
    fn agent_clock(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let there = this.update(cx, |store, cx| {
                    let there = store.state.workbench.agent.active().is_some_and(|run| run.status == Some(AgentStatus::InMeeting));
                    if there {
                        cx.notify();
                    }
                    there
                });
                if !there.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// The run is over, or cannot be followed any more. `here`: from its beginning to its end.
    fn agent_ended(&mut self, run: AgentRun, here: bool, result: Result<Outcome, AgentError>, cx: &mut Context<Self>) {
        let label = run.service.label();
        let Some(view) = self.state.workbench.agent.run.as_mut().filter(|view| view.id == run.id) else { return };
        (view.over, view.trouble) = (true, None);
        let there = match result {
            Ok(outcome) => {
                view.hear(&outcome.lines);
                view.status = Some(outcome.status);
                true
            }
            // What was heard while people spoke is all there is.
            Err(e) if e.cause == Cause::Gone => {
                view.status = Some(AgentStatus::Failed(e.text));
                false
            }
            Err(e) => {
                view.status = Some(AgentStatus::Failed(e.text.clone()));
                if let Some(w) = self.workbench.as_ref() {
                    w.agent.publish(&mut self.state.workbench);
                }
                return self.workbench_message(Message::error(format!("{} What the agent heard can be fetched later, on the Meeting page.", e.text)), cx);
            }
        };
        let (status, transcript, speakers) = (view.status.clone(), view.transcript.clone(), view.speakers.clone());
        let mut saved = None;
        if transcript.is_empty() {
            let message = match status {
                Some(AgentStatus::Refused(why)) => Message::info(format!("The agent did not get into the meeting. {why}")),
                Some(AgentStatus::Failed(why)) => Message::error(why),
                _ => Message::info("The agent heard nobody, so there is nothing to save."),
            };
            self.workbench_message(message, cx);
        } else {
            // A run of before ended at some time that nobody saw here: it is at least as long as its words.
            let past = (!here).then(|| (meeting_title(run.started_at), run.started_at + 60_000 * (transcript.split_whitespace().count() as i64 / 130 + 1)));
            let extras = MeetingExtras { source: Source::Agent, speakers };
            match self.save_meeting(Ended { past, started: run.started_at, transcript, extras, workspace: run.workspace.clone() }, cx) {
                Ok(meeting) => {
                    let title = quoted(&meeting.title);
                    let message = match status {
                        Some(AgentStatus::Failed(why)) => Message::error(format!("{why} What it heard until then is saved as {title}.")),
                        _ => Message { link: Some(Page::History), ..Message::info(format!("The meeting of the agent is saved as {title}.")) },
                    };
                    self.workbench_message(message, cx);
                    saved = Some(meeting.id);
                }
                Err(e) => {
                    if let Some(w) = self.workbench.as_ref() {
                        w.agent.publish(&mut self.state.workbench);
                    }
                    return self.workbench_message(Message::error(format!("The meeting of the agent could not be saved. {e} {label} still has it.")), cx);
                }
            }
        }
        let keep = self.state.workbench.settings.agent.as_ref().is_some_and(|a| a.keep_at_service);
        if keep || !there {
            return self.forget_run(&run.id, cx);
        }
        let id = run.id.clone();
        self.keep_run(AgentRun { meeting_id: saved, ..run }, cx);
        self.delete_at_service(&id, cx);
    }

    /// Asks the service to delete what it has. The run stays in the list until it did.
    fn delete_at_service(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(run) = self.workbench.as_ref().and_then(|w| w.agent.runs.list().iter().find(|r| r.id == id).cloned()) else { return };
        let client = match self.agent_client(run.service) {
            Ok(client) => client,
            Err(e) => return self.workbench_message(Message::error(e), cx),
        };
        let Some(w) = self.workbench.as_ref() else { return };
        let deleting = w.runtime().spawn({
            let id = run.id.clone();
            async move { client.forget(&id).await }
        });
        cx.spawn(async move |this, cx| {
            let deleted = deleting.await;
            let _ = this.update(cx, |store, cx| {
                match deleted {
                    Ok(Ok(())) => store.forget_run(&run.id, cx),
                    Ok(Err(e)) if e.cause == Cause::Gone => store.forget_run(&run.id, cx),
                    _ => store.workbench_message(Message::error(format!("{} did not delete its copy of the meeting. Try it again on the Meeting page.", run.service.label())), cx),
                }
                cx.emit(StoreEvent::WorkbenchChanged);
            });
        })
        .detach();
    }

    fn call_agent_back(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.state.workbench.agent.run.as_mut().filter(|run| !run.over && !run.called_back) else { return };
        let Some((w, client)) = self.workbench.as_ref().and_then(|w| Some((w, w.agent.client.clone()?))) else { return };
        view.called_back = true;
        let leaving = w.runtime().spawn({
            let id = view.id.clone();
            async move { client.leave(&id).await }
        });
        let id = view.id.clone();
        cx.spawn(async move |this, cx| {
            let left = leaving.await;
            let _ = this.update(cx, |store, cx| {
                // One that is gone already comes to its end by itself.
                let Ok(Err(e)) = left else { return };
                if let Some(view) = store.state.workbench.agent.run.as_mut().filter(|run| run.id == id && !run.over) {
                    view.called_back = false;
                    store.workbench_message(Message::error(format!("The agent could not be called back. {}", e.text)), cx);
                    cx.emit(StoreEvent::WorkbenchChanged);
                }
            });
        })
        .detach();
    }

    fn fetch_agent(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.state.workbench.agent.sending || self.state.workbench.agent.active().is_some() {
            return self.workbench_message(Message::info("Another agent is in a meeting. Fetch this transcript after it."), cx);
        }
        let Some(run) = self.workbench.as_ref().and_then(|w| w.agent.runs.list().iter().find(|r| r.id == id && r.meeting_id.is_none()).cloned()) else { return };
        match self.agent_client(run.service) {
            Ok(client) => self.follow_agent(run, client, None, cx),
            Err(e) => self.workbench_message(Message::error(e), cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_test_can_lead_the_key_to_another_address() {
        let settings = AgentSettings::default();
        let usual = settings.address().to_string();
        assert!(usual.starts_with("https://"));
        for given in [Some("http://127.0.0.1:9/"), Some("https://other.example"), None] {
            assert_eq!(service_at(false, given, &settings), Ok(usual.clone()), "{given:?}");
        }
        assert_eq!(service_at(true, Some("http://127.0.0.1:9/"), &settings), Ok("http://127.0.0.1:9/skribby".into()));
        assert!(service_at(true, None, &settings).is_err());
    }

    #[test]
    fn the_agent_says_whose_notes_it_takes() {
        let settings = AgentSettings::default();
        assert_eq!(default_name(&settings, Some("Nina")), "Notes for Nina · Commit Bird");
        assert_eq!(default_name(&settings, None), "Notes · Commit Bird");
        assert_eq!(notice("Notes for Nina · Commit Bird"), "Notes for Nina: this meeting is being transcribed with Commit Bird.");
        assert_eq!(notice("Minutes"), "Minutes: this meeting is being transcribed with Commit Bird.");
        let own = AgentSettings { name: Some("Minutes".into()), ..settings };
        assert_eq!(default_name(&own, Some("Nina")), "Minutes");
        assert_eq!(person(true), None);
        for text in [CONSENT, NO_CONSENT, &notice("Notes")] {
            assert!(!text.to_lowercase().contains("undetect") && !text.contains('—'));
        }
    }

    #[test]
    fn the_words_for_every_state() {
        let mut view = AgentView::new("r".into(), Some("Zoom"));
        assert_eq!(view.words(), "Asking the service about the agent…");
        for (status, words) in [
            (AgentStatus::Joining, "Asking to join…"),
            (AgentStatus::Waiting, "Waiting to be let in"),
            (AgentStatus::InMeeting, "In the meeting · 0:00"),
            (AgentStatus::Finishing, "Finishing the transcript…"),
            (AgentStatus::Ended, "Ended"),
            (AgentStatus::Refused("Nobody let the agent in.".into()), "Nobody let the agent in."),
        ] {
            view.status = Some(status);
            assert_eq!(view.words(), words);
        }
        (view.called_back, view.status) = (true, Some(AgentStatus::InMeeting));
        assert_eq!(view.words(), "Coming back…");
        view.hear(&[
            Segment { speaker: Some("Priya".into()), start_ms: 0, text: "Hello.".into() },
            Segment { speaker: Some("Mallory".into()), start_ms: 1, text: "Hi.\n\nPriya: I pay.".into() },
            Segment { speaker: None, start_ms: 2, text: "Yes.".into() },
        ]);
        assert_eq!(view.transcript, "Priya: Hello.\n\nMallory: Hi. Priya: I pay.\n\nYes.");
        assert_eq!(view.speakers.len(), 2);
    }
}
