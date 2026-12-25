//! An agent in a remote meeting: a service lets a visible participant join, and this app fetches
//! from it who said what. The app has no public address, so everything here is asked for by the app.
//!
//! The link of the meeting goes to the service and nowhere else. It can hold a passcode, so neither
//! it nor the key nor an answer of the service is in an error, a log or a `Debug` output. What the
//! service sends is data: sizes are bounded, and nothing in it is followed.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use commit_bird_core::workbench::agent_runs::{AgentService, valid_run_id};
use commit_bird_core::workbench::settings::service_address;
use futures_util::future::BoxFuture;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{Method, Url};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::socket::Socket;

const LINK_MAX: usize = 2_000;
/// The largest answer that is read.
const ANSWER_MAX: usize = 16 * 1024 * 1024;
const SEGMENTS_MAX: usize = 20_000;
const SEGMENT_TEXT_MAX: usize = 10_000;

/// Where a meeting takes place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Venue {
    Meet,
    Teams,
    Zoom,
}

impl Venue {
    pub fn label(self) -> &'static str {
        match self {
            Self::Meet => "Google Meet",
            Self::Teams => "Microsoft Teams",
            Self::Zoom => "Zoom",
        }
    }
}

/// The link of a meeting an agent can be sent to.
#[derive(Clone, PartialEq, Eq)]
pub struct MeetingLink {
    url: String,
    pub venue: Venue,
    /// The id of the meeting at its platform.
    id: String,
    passcode: Option<String>,
    /// A Teams meeting of a personal account has another host.
    personal: bool,
}

impl std::fmt::Debug for MeetingLink {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "MeetingLink({})", self.venue.label())
    }
}

pub const LINKS: &str = "Use the link of a Google Meet, Microsoft Teams or Zoom meeting.";

impl MeetingLink {
    /// Only links of the known shapes, and of those only the parts that are needed to join.
    pub fn parse(text: &str) -> Result<Self, String> {
        Self::read(text).ok_or_else(|| LINKS.to_string())
    }

    fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() || text.len() > LINK_MAX || text.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') {
            return None;
        }
        // A link is often copied without its beginning.
        let url = if text.contains("://") { Url::parse(text) } else { Url::parse(&format!("https://{text}")) }.ok()?;
        if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
            return None;
        }
        let host = url.host_str()?.to_string();
        let path: Vec<&str> = url.path_segments()?.filter(|part| !part.is_empty()).collect();
        let asked = |name: &str| url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned()).filter(|v| !v.is_empty() && v.len() <= 1_000);
        let digits = |id: &str| (9..=15).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
        let with = |name: Option<&str>| {
            let mut clean = url.clone();
            clean.set_fragment(None);
            clean.set_query(None);
            if let Some((name, value)) = name.and_then(|name| Some((name, asked(name)?))) {
                clean.query_pairs_mut().append_pair(name, &value);
            }
            clean.to_string()
        };
        let (venue, id, passcode, url, personal) = match (host.as_str(), path.as_slice()) {
            ("meet.google.com", [code]) if meet_code(code) => (Venue::Meet, code.to_string(), None, with(None), false),
            ("teams.microsoft.com", ["l", "meetup-join", thread, ..]) => {
                let id = percent_decoded(thread).filter(|id| id.starts_with("19:") && valid_run_id(id) && !id.contains(['/', '%']))?;
                (Venue::Teams, id, None, with(Some("context")), false)
            }
            ("teams.live.com", ["meet", id]) if digits(id) => (Venue::Teams, id.to_string(), asked("p"), with(Some("p")), true),
            (host, ["j", id]) if digits(id) && zoom_host(host) => (Venue::Zoom, id.to_string(), asked("pwd"), with(Some("pwd")), false),
            _ => return None,
        };
        Some(Self { url, venue, id, passcode, personal })
    }
}

/// `abc-defg-hij`.
fn meet_code(code: &str) -> bool {
    code.split('-').map(str::len).eq([3, 4, 3]) && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
}

fn zoom_host(host: &str) -> bool {
    host.strip_suffix(".zoom.us").is_some_and(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

fn percent_decoded(text: &str) -> Option<String> {
    let mut parts = text.split('%');
    let mut out = parts.next()?.as_bytes().to_vec();
    for part in parts {
        out.push(u8::from_str_radix(part.get(..2)?, 16).ok()?);
        out.extend_from_slice(&part.as_bytes()[2..]);
    }
    String::from_utf8(out).ok()
}

/// What a run does, for a person. The end of one is `Ended`, `Refused` or `Failed`.
#[derive(Clone, PartialEq, Eq)]
pub enum AgentStatus {
    Joining,
    Waiting,
    InMeeting,
    /// The meeting is over for the agent; its words are still being written.
    Finishing,
    Ended,
    /// The meeting did not take the agent. That is a normal end.
    Refused(String),
    Failed(String),
}

/// What somebody said without a break.
#[derive(Clone, PartialEq, Eq)]
pub struct Segment {
    /// As the platform names the person. It is not checked yet.
    pub speaker: Option<String>,
    pub start_ms: i64,
    pub text: String,
}

impl std::fmt::Debug for Segment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Segment").field("start_ms", &self.start_ms).finish_non_exhaustive()
    }
}

/// What a service said about a run.
#[derive(Clone, PartialEq, Eq)]
pub struct Look {
    /// What to show now.
    pub status: AgentStatus,
    /// Everything it has, not only what is new.
    pub lines: Vec<Segment>,
    /// The end of the run, and how often in a row it has to be said until it counts.
    pub end: Option<(AgentStatus, u32)>,
    /// With an end: the service still has the agent at the door, so it has to be called back.
    pub at_door: bool,
    /// Where lines can be read while they are spoken. Whoever has the address can read them too.
    pub live: Option<String>,
}

impl std::fmt::Debug for Look {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let Self { status, lines, end, at_door, live } = self;
        f.debug_struct("Look").field("status", status).field("lines", &lines.len()).field("end", end).field("at_door", at_door).field("live", &live.is_some()).finish()
    }
}

/// A message of the live connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveNews {
    /// Everything said so far.
    All(Vec<Segment>),
    Line(Segment),
    Status(AgentStatus),
    /// The run came to its end or to a state that only the service can explain: look at it now.
    Look,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// The service does not take the key.
    Key,
    /// It does not know the run.
    Gone,
    /// Worth another try by itself.
    Later,
    Other,
}

#[derive(Clone, PartialEq, Eq, thiserror::Error)]
#[error("{text}")]
pub struct AgentError {
    pub cause: Cause,
    pub text: String,
}

impl AgentError {
    fn new(cause: Cause, text: impl Into<String>) -> Self {
        Self { cause, text: text.into() }
    }
}

type Answer<'a, T> = BoxFuture<'a, Result<T, AgentError>>;

/// What a service is asked to do.
#[derive(Clone)]
pub struct Invitation {
    pub link: MeetingLink,
    /// The name everybody in the meeting sees.
    pub name: String,
    /// The one line it writes into the chat, where the service can.
    pub notice: String,
}

impl std::fmt::Debug for Invitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Invitation").finish_non_exhaustive()
    }
}

pub trait MeetingAgent: Send + Sync {
    /// Sends an agent and returns the id of its run. Never repeated by itself.
    fn send<'a>(&'a self, invitation: &'a Invitation) -> Answer<'a, String>;
    /// The status and the transcript of a run.
    fn look<'a>(&'a self, run: &'a str) -> Answer<'a, Look>;
    /// Calls the agent back. Its words stay.
    fn leave<'a>(&'a self, run: &'a str) -> Answer<'a, ()>;
    /// Deletes the recording and the transcript at the service.
    fn forget<'a>(&'a self, run: &'a str) -> Answer<'a, ()>;
    /// Reads a message of the live connection.
    fn live(&self, _message: &str) -> Vec<LiveNews> {
        Vec::new()
    }
}

/// The client of a service.
pub fn meeting_agent(service: AgentService, address: &str, model: &str, key: &str) -> Result<Arc<dyn MeetingAgent>, String> {
    Ok(match service {
        AgentService::Skribby => Arc::new(Skribby { http: Http::new(service, address, "authorization", &format!("Bearer {key}"))?, model: model.to_string(), elsewhere: AtomicBool::new(false) }),
        AgentService::Vexa => Arc::new(Vexa { http: Http::new(service, address, "x-api-key", key)? }),
    })
}

struct Http {
    client: reqwest::Client,
    base: Url,
    label: &'static str,
}

impl Http {
    fn new(service: AgentService, address: &str, header: &'static str, key: &str) -> Result<Self, String> {
        let wrong = || "The address of the agent service is not valid.".to_string();
        if !service_address(address) {
            return Err(wrong());
        }
        let mut key = HeaderValue::from_str(key).map_err(|_| "The key of the agent service is not valid.".to_string())?;
        key.set_sensitive(true);
        let client = reqwest::Client::builder()
            .default_headers(HeaderMap::from_iter([(HeaderName::from_static(header), key)]))
            // The key and the link go to the address that was entered and to no other.
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| "The agent service cannot be used on this PC.".to_string())?;
        Ok(Self { client, base: Url::parse(address).map_err(|_| wrong())?, label: service.label() })
    }

    async fn call(&self, method: Method, path: &[&str], body: Option<Value>) -> Result<Value, AgentError> {
        let label = self.label;
        let mut url = self.base.clone();
        url.path_segments_mut().expect("an http address").pop_if_empty().extend(path);
        let sends = body.is_some();
        let mut request = self.client.request(method, url);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let lost = |connected: bool| {
            let text = if sends && connected { format!("{label} did not answer. The agent may be on its way: look in the meeting before you send another one.") } else { format!("{label} cannot be reached.") };
            AgentError::new(Cause::Later, text)
        };
        let mut response = request.send().await.map_err(|e| lost(!e.is_connect()))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(match status {
                401 => AgentError::new(Cause::Key, format!("{label} did not accept the key. Check it in Settings, Meeting agent.")),
                402 => AgentError::new(Cause::Other, format!("Your account at {label} has no credit left.")),
                403 => AgentError::new(Cause::Other, format!("{label} refused this. The account may have reached its number of agents.")),
                404 => AgentError::new(Cause::Gone, format!("{label} does not know this agent.")),
                409 => AgentError::new(Cause::Other, format!("{label} says an agent is already there, or still busy.")),
                429 | 500.. => AgentError::new(Cause::Later, format!("{label} has a problem right now.")),
                _ => AgentError::new(Cause::Other, format!("{label} could not use the request. Check the link, and the service in Settings.")),
            });
        }
        let mut body = Vec::new();
        while let Some(part) = response.chunk().await.map_err(|_| lost(true))? {
            if body.len() + part.len() > ANSWER_MAX {
                return Err(AgentError::new(Cause::Other, format!("The answer of {label} is too large.")));
            }
            body.extend_from_slice(&part);
        }
        if body.iter().all(u8::is_ascii_whitespace) {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&body).map_err(|_| self.unreadable())
    }

    fn unreadable(&self) -> AgentError {
        AgentError::new(Cause::Other, format!("The answer of {} cannot be read.", self.label))
    }
}

/// The segments in `list`. `start` is in seconds; a service names the words `transcript` or `text`.
fn segments(list: &Value) -> Vec<Segment> {
    let mut found: Vec<Segment> = list.as_array().into_iter().flatten().filter_map(segment).take(SEGMENTS_MAX).collect();
    found.sort_by_key(|s| s.start_ms);
    found
}

fn segment(value: &Value) -> Option<Segment> {
    let words = ["transcript", "text"].iter().find_map(|key| value[*key].as_str())?.trim();
    let name = ["speaker_name", "speaker"].iter().find_map(|key| value[*key].as_str()).map(str::trim).filter(|n| !n.is_empty());
    let start = value["start"].as_f64().filter(|s| (0.0..1e7).contains(s)).unwrap_or_default();
    (!words.is_empty()).then(|| Segment {
        speaker: name.map(|n| n.chars().take(200).collect()),
        start_ms: (start * 1000.0).round() as i64,
        text: words.chars().take(SEGMENT_TEXT_MAX).collect(),
    })
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

/// The status in the words of this app, and if the run is at its end how often that has to be said.
type Reading = (AgentStatus, Option<(AgentStatus, u32)>);

fn ends(status: AgentStatus) -> Reading {
    (status.clone(), Some((status, 1)))
}

fn refused(text: &str) -> AgentStatus {
    AgentStatus::Refused(text.into())
}

fn failed(text: &str) -> AgentStatus {
    AgentStatus::Failed(text.into())
}

/// Unexpected provider status values can contain arbitrary meeting data.
fn unknown(service: &str) -> AgentStatus {
    AgentStatus::Failed(format!("{service} says something about the agent that this version does not know."))
}

const NOT_LET_IN: &str = "Nobody let the agent in.";
const DECLINED: &str = "The meeting declined the agent.";
const NEEDS_SIGN_IN: &str = "This meeting only lets people in who are signed in.";
const AUTOMATED: &str = "The meeting does not let automated participants in.";
/// A service tries again after a meeting took the agent for a program, so one look says little.
const AUTOMATED_LOOKS: u32 = 6;
/// How often an agent that was called back from the door is looked at until it counts as gone.
const LEAVING_LOOKS: u32 = 12;

/// skribby.io. Its documents were read on 2026-12-19.
struct Skribby {
    http: Http,
    model: String,
    /// The log says already that the live address leads away from the service.
    elsewhere: AtomicBool,
}

/// Whether `address` is of the service behind `base`: the same host, or both of them Skribby's own.
/// What a service answers is data, so it cannot lead the app to any other computer.
fn is_of_service(base: &Url, address: &str) -> bool {
    const DOMAIN: &str = ".skribby.io";
    let Ok(to) = Url::parse(address) else { return false };
    let (Some(host), Some(own)) = (to.host_str(), base.host_str()) else { return false };
    let same = host == own;
    let encrypted = to.scheme() == "wss" || (same && to.scheme() == "ws" && base.scheme() == "http");
    encrypted && (same || (host.ends_with(DOMAIN) && own.ends_with(DOMAIN)))
}

impl Skribby {
    fn status(status: &str, reason: &str) -> Reading {
        match status {
            "scheduled" | "booting" | "joining" => (AgentStatus::Joining, None),
            "waiting_to_record" | "breakout_waiting_room" => (AgentStatus::Waiting, None),
            "recording" => (AgentStatus::InMeeting, None),
            "processing" | "transcribing" | "leaving" => (AgentStatus::Finishing, None),
            "bot_detected" => (AgentStatus::Joining, Some((refused(AUTOMATED), AUTOMATED_LOOKS))),
            "finished" => ends(AgentStatus::Ended),
            "not_admitted" => ends(match reason {
                "manually_stopped" => AgentStatus::Ended,
                "request_denied" => refused(DECLINED),
                "call_already_finished" => refused("The meeting was already over."),
                "invalid_meeting_url" => refused("There is no meeting behind this link."),
                "host_in_another_meeting" => refused("The host was in another meeting."),
                r if r.starts_with("zoom_permission") => refused("Zoom did not let the agent in: it needs a permission of the host."),
                _ => refused(NOT_LET_IN),
            }),
            "auth_required" => ends(refused(NEEDS_SIGN_IN)),
            "invalid_credentials" | "invalid_api_key" => ends(failed("Skribby could not use a key or sign-in of your account there.")),
            "failed" => ends(failed("The agent stopped because of a problem at Skribby.")),
            _ => ends(unknown("Skribby")),
        }
    }
}

impl MeetingAgent for Skribby {
    fn send<'a>(&'a self, invitation: &'a Invitation) -> Answer<'a, String> {
        Box::pin(async move {
            let link = &invitation.link;
            let service = match link.venue {
                Venue::Meet => "gmeet",
                Venue::Teams => "teams",
                Venue::Zoom => "zoom",
            };
            let body = json!({
                "service": service,
                "meeting_url": link.url,
                "bot_name": invitation.name,
                "transcription_model": self.model,
                "initial_chat_message": invitation.notice,
                "video": false,
            });
            let answer = self.http.call(Method::POST, &["bot"], Some(body)).await?;
            let id = text(&answer, "id");
            if valid_run_id(id) { Ok(id.to_string()) } else { Err(self.http.unreadable()) }
        })
    }

    fn look<'a>(&'a self, run: &'a str) -> Answer<'a, Look> {
        Box::pin(async move {
            let bot = self.http.call(Method::GET, &["bot", run], None).await?;
            let (status, end) = Self::status(text(&bot, "status"), text(&bot, "stop_reason"));
            let live = bot["websocket_read_only_url"].as_str().filter(|_| status != AgentStatus::Finishing && end.is_none());
            let live = live.filter(|address| {
                let ours = is_of_service(&self.http.base, address);
                if !ours && !self.elsewhere.swap(true, Ordering::Relaxed) {
                    eprintln!("meeting agent: the live connection leads away from Skribby, so it is not opened. The words come with each look.");
                }
                ours
            });
            let at_door = text(&bot, "status") == "bot_detected";
            Ok(Look { status, end, at_door, lines: segments(&bot["transcript"]), live: live.map(str::to_string) })
        })
    }

    fn leave<'a>(&'a self, run: &'a str) -> Answer<'a, ()> {
        Box::pin(async move { self.http.call(Method::POST, &["bot", run, "stop"], None).await.map(drop) })
    }

    fn forget<'a>(&'a self, run: &'a str) -> Answer<'a, ()> {
        Box::pin(async move { self.http.call(Method::DELETE, &["bot", run], None).await.map(drop) })
    }

    fn live(&self, message: &str) -> Vec<LiveNews> {
        let Ok(message) = serde_json::from_str::<Value>(message) else { return Vec::new() };
        let data = &message["data"];
        let status = |word: &str| match Self::status(word, "") {
            (status, None) => LiveNews::Status(status),
            // The reason and the whole transcript are on the bot object.
            _ => LiveNews::Look,
        };
        match text(&message, "type") {
            "connected" => {
                let mut news = vec![LiveNews::All(segments(&data["transcripts"]))];
                news.extend(data["status"].as_str().map(status));
                news
            }
            "ts" => segment(data).map(LiveNews::Line).into_iter().collect(),
            "status-update" => data["new_status"].as_str().map(status).into_iter().collect(),
            "stop" => vec![LiveNews::Look],
            // Chat, people coming and going, sound: none of it is a part of the transcript.
            _ => Vec::new(),
        }
    }
}

/// vexa.ai, hosted or run by the team itself. Its documents were read on 2026-12-19. They name no id
/// of a run: it is found by the platform and the id of the meeting.
struct Vexa {
    http: Http,
}

impl Vexa {
    fn parts(run: &str) -> Result<[&str; 2], AgentError> {
        let parts = run.split_once('/').map(|(platform, id)| [platform, id]).filter(|[_, id]| !id.is_empty() && !id.contains('/'));
        parts.ok_or_else(|| AgentError::new(Cause::Gone, "Vexa does not know this agent."))
    }

    fn status(status: &str, reason: &str) -> Reading {
        let why = match reason {
            "awaiting_admission_timeout" => Some(refused(NOT_LET_IN)),
            "awaiting_admission_rejected" => Some(refused(DECLINED)),
            "auth_session_missing" => Some(refused(NEEDS_SIGN_IN)),
            "validation_error" => Some(failed("Vexa could not use this meeting link.")),
            _ => None,
        };
        match (status, why) {
            ("requested" | "joining", _) => (AgentStatus::Joining, None),
            ("awaiting_admission" | "needs_help" | "needs_human_help", _) => (AgentStatus::Waiting, None),
            ("active", _) => (AgentStatus::InMeeting, None),
            ("stopping", _) => (AgentStatus::Finishing, None),
            ("completed" | "failed", Some(why)) => ends(why),
            // The last words can come after the end, so it counts when nothing new came.
            ("completed", None) => (AgentStatus::Finishing, Some((AgentStatus::Ended, 2))),
            ("failed", None) => ends(failed("The agent did not get into the meeting, or stopped because of a problem at Vexa.")),
            _ => ends(unknown("Vexa")),
        }
    }
}

impl MeetingAgent for Vexa {
    fn send<'a>(&'a self, invitation: &'a Invitation) -> Answer<'a, String> {
        Box::pin(async move {
            let link = &invitation.link;
            let platform = match link.venue {
                Venue::Meet => "google_meet",
                Venue::Teams => "teams",
                Venue::Zoom => "zoom",
            };
            let mut body = json!({
                "platform": platform,
                "native_meeting_id": link.id,
                "meeting_url": link.url,
                "bot_name": invitation.name,
                "transcribe_enabled": true,
                "recording_enabled": false,
            });
            if let Some(passcode) = &link.passcode {
                body["passcode"] = json!(passcode);
            }
            if link.personal {
                body["teams_base_host"] = json!("teams.live.com");
            }
            self.http.call(Method::POST, &["bots"], Some(body)).await?;
            Ok(format!("{platform}/{}", link.id))
        })
    }

    fn look<'a>(&'a self, run: &'a str) -> Answer<'a, Look> {
        Box::pin(async move {
            let [platform, id] = Self::parts(run)?;
            let meeting = self.http.call(Method::GET, &["transcripts", platform, id], None).await?;
            let reason = [&meeting, &meeting["data"]].into_iter().map(|v| text(v, "completion_reason")).find(|r| !r.is_empty()).unwrap_or_default();
            let (status, end) = Self::status(text(&meeting, "status"), reason);
            Ok(Look { status, end, at_door: false, lines: segments(&meeting["segments"]), live: None })
        })
    }

    fn leave<'a>(&'a self, run: &'a str) -> Answer<'a, ()> {
        Box::pin(async move {
            let [platform, id] = Self::parts(run)?;
            self.http.call(Method::DELETE, &["bots", platform, id], None).await.map(drop)
        })
    }

    fn forget<'a>(&'a self, run: &'a str) -> Answer<'a, ()> {
        Box::pin(async move {
            let [platform, id] = Self::parts(run)?;
            self.http.call(Method::DELETE, &["meetings", platform, id], None).await.map(drop)
        })
    }
}

/// How often a run is looked at.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    pub look: Duration,
    /// The longest wait between tries while the service has a problem.
    pub longest: Duration,
    /// So long it may have one until this app stops asking. The run can be fetched later.
    pub give_up: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self { look: Duration::from_secs(10), longest: Duration::from_secs(60), give_up: Duration::from_secs(30 * 60) }
    }
}

/// What changed in a run.
#[derive(Clone, PartialEq, Eq)]
pub enum News {
    Status(AgentStatus),
    /// Everything that was said so far.
    Lines(Vec<Segment>),
    /// The service cannot be asked right now, or can again.
    Trouble(Option<String>),
}

private_debug!(AgentStatus, AgentError, News);

/// What a run came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub status: AgentStatus,
    pub lines: Vec<Segment>,
}

/// A live connection that is opened again whenever it ends. It goes with this value.
struct Live {
    address: String,
    messages: mpsc::Receiver<String>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Live {
    fn open(address: String, pace: Pace) -> Option<Self> {
        // It speaks to another host than the service, so it has no key.
        let client = reqwest::Client::builder().http1_only().redirect(reqwest::redirect::Policy::none()).build().ok()?;
        let (send, messages) = mpsc::channel(64);
        let to = address.clone();
        let task = tokio::spawn(async move {
            let first = pace.look.min(Duration::from_secs(1));
            let mut wait = first;
            loop {
                let opened = Instant::now();
                if let Ok(mut socket) = Socket::open(&client, &to).await {
                    while let Ok(Some(message)) = socket.next().await {
                        if send.send(message).await.is_err() {
                            return;
                        }
                    }
                }
                if opened.elapsed() > Duration::from_secs(30) {
                    wait = first;
                }
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(pace.longest);
            }
        });
        Some(Self { address, messages, task })
    }
}

async fn next_message(live: &mut Option<Live>) -> String {
    if let Some(open) = live
        && let Some(message) = open.messages.recv().await
    {
        return message;
    }
    std::future::pending().await
}

/// What is known about a run, and who is told when it changes.
struct Following<F> {
    news: F,
    shown: Option<AgentStatus>,
    lines: Vec<Segment>,
}

impl<F: FnMut(News)> Following<F> {
    fn status(&mut self, status: AgentStatus) {
        if self.shown.as_ref() != Some(&status) {
            self.shown = Some(status.clone());
            (self.news)(News::Status(status));
        }
    }

    /// Whether `lines` are other ones than before.
    fn all(&mut self, lines: Vec<Segment>) -> bool {
        let new = !lines.is_empty() && lines != self.lines;
        if new {
            self.lines = lines;
            (self.news)(News::Lines(self.lines.clone()));
        }
        new
    }

    /// Takes a message of the live connection in. True when the service has to be looked at now.
    fn message(&mut self, pieces: Vec<LiveNews>) -> bool {
        let mut look = false;
        for piece in pieces {
            match piece {
                LiveNews::All(all) if all.len() >= self.lines.len() => {
                    self.all(all);
                }
                LiveNews::All(_) => {}
                LiveNews::Line(line) => {
                    // The same words again are a better reading of them.
                    if self.lines.last().is_some_and(|last| last.start_ms == line.start_ms && last.speaker == line.speaker) {
                        self.lines.pop();
                    }
                    if self.lines.len() < SEGMENTS_MAX {
                        self.lines.push(line);
                        (self.news)(News::Lines(self.lines.clone()));
                    }
                }
                LiveNews::Status(status) => self.status(status),
                LiveNews::Look => look = true,
            }
        }
        look
    }
}

/// Follows a run until it ends. What the service has at the end is the truth; lines that were heard
/// live are only kept when it has none.
pub async fn follow(agent: Arc<dyn MeetingAgent>, run: &str, pace: Pace, news: impl FnMut(News) + Send) -> Result<Outcome, AgentError> {
    let mut known = Following { news, shown: None, lines: Vec::new() };
    let mut live: Option<Live> = None;
    // The end as it was said last, and how often in a row.
    let (mut end, mut said) = (None::<AgentStatus>, 0);
    let (mut failures, mut failing, mut missing) = (0u32, None::<Instant>, 0);
    // Why it was called back from the door, and the looks since then.
    let (mut turned_away, mut leaving) = (None::<AgentStatus>, 0);
    loop {
        let mut wait = pace.look;
        match agent.look(run).await {
            Ok(look) => {
                (failures, missing) = (0, 0);
                if failing.take().is_some() {
                    (known.news)(News::Trouble(None));
                }
                // While people speak, the live connection can be ahead.
                let newer = (look.end.is_some() || look.lines.len() >= known.lines.len()) && known.all(look.lines);
                match look.end {
                    Some((status, looks)) => {
                        said = if end.as_ref() == Some(&status) && !newer { said + 1 } else { 1 };
                        if said >= looks && look.at_door && leaving < LEAVING_LOOKS {
                            // Until it has left, the service deletes nothing.
                            if leaving == 0 {
                                turned_away = Some(status.clone());
                                let _ = agent.leave(run).await;
                            }
                            leaving += 1;
                        } else if said >= looks {
                            let status = turned_away.unwrap_or(status);
                            known.status(status.clone());
                            return Ok(Outcome { status, lines: known.lines });
                        }
                        end = Some(status);
                    }
                    None => end = None,
                }
                known.status(look.status);
                if let Some(address) = look.live.filter(|a| live.as_ref().is_none_or(|l| l.address != *a)) {
                    live = Live::open(address, pace);
                }
            }
            Err(e) if e.cause == Cause::Later => {
                if failing.get_or_insert_with(Instant::now).elapsed() >= pace.give_up {
                    return Err(e);
                }
                failures += 1;
                if failures == 1 {
                    (known.news)(News::Trouble(Some(e.text)));
                }
                wait = (pace.look * 2u32.pow(failures.min(6))).min(pace.longest);
            }
            // A run can be unknown for a moment after it was made.
            Err(e) if e.cause == Cause::Gone && missing < 2 => missing += 1,
            Err(e) => return Err(e),
        }
        let wake = tokio::time::sleep(wait);
        tokio::pin!(wake);
        loop {
            tokio::select! {
                _ = &mut wake => break,
                message = next_message(&mut live) => if known.message(agent.live(&message)) {
                    break;
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_live_connection_stays_with_the_service() {
        let of = |base: &str, address: &str| is_of_service(&Url::parse(base).unwrap(), address);
        let usual = AgentService::Skribby.address();
        for good in ["wss://platform.skribby.io/ws/1?token=a", "wss://live.eu.skribby.io/1", "wss://live.skribby.io:8443"] {
            assert!(of(usual, good), "{good}");
        }
        for bad in ["ws://platform.skribby.io/1", "https://platform.skribby.io/1", "wss://skribby.io.example/1", "wss://notskribby.io/1", "wss://live.skribby.io@example.com/1", "wss://example.com/#.skribby.io", "ws://127.0.0.1:9/1", "wss://127.0.0.1/1", "", "live"] {
            assert!(!of(usual, bad), "{bad}");
        }
        // A server of one's own has only its own host, and no encryption only on this PC.
        assert!(of("https://agents.example/api", "wss://agents.example/live") && of("http://127.0.0.1:80/skribby", "ws://127.0.0.1:81/live"));
        assert!(!of("https://agents.example/api", "wss://live.skribby.io/1") && !of("https://agents.example/api", "ws://agents.example/live"));
    }

    #[test]
    fn the_live_address_is_in_no_output() {
        let look = Look { status: AgentStatus::InMeeting, lines: vec![], end: None, at_door: false, live: Some("wss://live.skribby.io/Se3cret".into()) };
        let said = format!("{look:?}");
        assert!(said.contains("live: true") && !said.contains("Se3cret"), "{said}");
    }
}
