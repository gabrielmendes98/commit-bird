//! Voice rooms: one for each project, on the team's own room server. The call itself is in the helper
//! program (`commit_bird_rooms`); here is who is in it, who takes the notes, and what becomes of them.
//!
//! One person takes the notes, with their own transcription key. Their app tells the others, who see
//! the same lines, and saves the meeting. What comes from the room is data: who sent it is known from
//! the connection, a line is one bounded line of text, and nothing in it can start anything.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use commit_bird_ai::speakers::{SpeakerEvent, SpeakerSession};
use commit_bird_core::history::now_ms;
use commit_bird_core::workbench::PERSONAL_WORKSPACE;
use commit_bird_core::workbench::keys::{ROOMS_KEY, ROOMS_PASSPHRASE, Secret, WorkbenchKeys};
use commit_bird_core::workbench::meetings::{MeetingExtras, Source, Speaker, Spoken, single_line, speaker_name};
use commit_bird_core::workbench::settings::RoomSettings;
use commit_bird_core::workbench::workspaces::valid_login;
use commit_bird_rooms::token::{GUEST_SECONDS, GUEST_START, MEMBER_SECONDS, Pass, RoomKey, room_name, server_host, token};
use commit_bird_rooms::{Command, End, Event, HelperRoom, Join, News, Person, Room};
use gpui_kit::Context;
use serde::{Deserialize, Serialize};

use crate::agents::NO_CONSENT;
use crate::controller::{Store, StoreEvent};
use crate::meetings::Ended;
use crate::model::Page;
use crate::workbench::{Message, WorkbenchState, one_line, quoted};

/// Before the name somebody typed for their personal rooms. No GitHub login has a dot.
const NAME_START: &str = "name.";
const GUEST: &str = "Guest";
/// Letters in one line of the notes, and in all of them.
const LINE_MAX: usize = 2_000;
const WORDS_MAX: usize = 2_000_000;
/// Two people who start the notes within this time did not see each other do it.
const AT_ONCE: Duration = Duration::from_secs(5);
/// So many lines of another person's notes are taken in this time. People do not speak that fast.
const LINES_MAX: u32 = 50;
const LINES_IN: Duration = Duration::from_secs(5);
pub const HEADPHONES: &str = "Use headphones in a room. With speakers the others can hear an echo while several people talk.";
pub const ENDED: &str = "The room connection ended.";
pub const IN_A_ROOM: &str = "You are in a room, and its notes hear everybody in it. Leave the room to listen on this PC.";

#[derive(Clone, Debug)]
pub enum RoomAction {
    /// Joins the room of a project.
    Join(String),
    OpenForm(RoomForm),
    CloseForm,
    /// Reads what is in the field for a pass, and shows where it leads. It connects to nothing.
    ReadPass(Secret),
    /// Joins with the pass that was read.
    JoinPass,
    /// Makes a pass for one guest and puts it on the clipboard.
    CopyPass { project: String, guest: String },
    Mute,
    Deafen,
    StartNotes { consent: bool, project: Option<String> },
    StopNotes,
    Leave,
    Rejoin,
    /// Takes the panel of a call that is over away.
    Dismiss,
    RemovePassphrase,
}

/// The dialogs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomForm {
    /// The room server is not in Settings yet.
    Setup,
    Notes,
    /// A pass for the room of this project.
    Guest(String),
    Pass,
}

/// A pass that was read, and where it leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub host: String,
    /// What the pass calls the room. Whoever made it chose this.
    pub title: String,
    pass: Secret,
}

impl Offer {
    pub fn read(text: &Secret, now: u64) -> Result<Self, String> {
        let pass = Pass::read(&text.0, now)?;
        let host = server_host(&pass.address).ok_or("This guest pass has no address that the app can use.")?.to_string();
        let title = pass.title.as_deref().map(single_line).filter(|t| !t.is_empty()).map_or_else(|| "A room with a pass".into(), |t| t.chars().take(80).collect());
        Ok(Self { host, title, pass: text.clone() })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomStatus {
    Joining,
    In,
    Reconnecting,
    /// With the reason in words.
    Over(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub identity: String,
    pub name: String,
    pub speaking: bool,
    pub muted: bool,
    /// Another passphrase or none: nobody here can hear them.
    pub unreadable: bool,
}

impl Member {
    /// Whether the name is a GitHub login, which has a picture.
    pub fn is_login(&self) -> bool {
        self.identity == self.name && valid_login(&self.identity)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notes {
    /// The identity of the one who takes them.
    by: String,
    pub name: String,
    pub mine: bool,
    /// The last words are being transcribed.
    pub ending: bool,
    began: Instant,
}

/// The room this PC is in, as the pages show it.
#[derive(Clone, Debug)]
pub struct RoomView {
    pub title: String,
    /// Of a room that a pass opened: the server it led to.
    pub host: Option<String>,
    /// None for a guest.
    pub workspace: Option<String>,
    pub project: Option<String>,
    pub status: RoomStatus,
    pub me: String,
    /// This PC first, then in the order in which they came.
    pub people: Vec<Member>,
    pub muted: bool,
    pub deafened: bool,
    pub encrypted: bool,
    pub trouble: Option<String>,
    pub notes: Option<Notes>,
    /// Everybody who was in this call, with the name before their lines.
    known: BTreeMap<String, String>,
    spoken: Spoken,
    size: usize,
    /// The lines of another person's notes since this moment.
    pace: Option<(Instant, u32)>,
    pub transcript: String,
    pub speakers: Vec<Speaker>,
}

/// Came with a pass. The server vouches for the identity, so nobody can choose to be a guest or not.
fn is_guest(identity: &str) -> bool {
    identity.starts_with(GUEST_START)
}

/// What the apps in a room say to each other.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "camelCase", deny_unknown_fields)]
enum Word {
    NotesOn {},
    NotesOff {},
    Line { who: String, text: String },
}

/// What this app does because of something that happened.
#[derive(Debug, PartialEq, Eq)]
enum Reply {
    Say(Word),
    /// Somebody else started the notes in the same moment and keeps them.
    GiveUpNotes,
}

/// The name before the lines of a person. A login is what the workspace vouches for, so nobody is
/// shown under a name they only claim; a guest is always marked as one.
fn shown(person: &Person) -> String {
    let name = if is_guest(&person.identity) {
        let claimed = single_line(&person.name);
        let own = claimed.trim_start_matches(GUEST).trim_start_matches([' ', '·']);
        if own.is_empty() { GUEST.to_string() } else { format!("{GUEST} · {own}") }
    } else {
        person.identity.strip_prefix(NAME_START).unwrap_or(&person.identity).to_string()
    };
    speaker_name(&name).unwrap_or_else(|| "Somebody".into())
}

impl RoomView {
    fn new(title: &str, workspace: Option<String>, project: Option<String>) -> Self {
        Self {
            title: title.into(),
            host: None,
            workspace,
            project,
            status: RoomStatus::Joining,
            me: String::new(),
            people: Vec::new(),
            muted: false,
            deafened: false,
            encrypted: false,
            trouble: None,
            notes: None,
            known: BTreeMap::new(),
            spoken: Spoken::default(),
            size: 0,
            pace: None,
            transcript: String::new(),
            speakers: Vec::new(),
        }
    }

    pub fn over(&self) -> bool {
        matches!(self.status, RoomStatus::Over(_))
    }

    /// Whether this PC is a guest here. Guests read the notes and never take them.
    pub fn guest(&self) -> bool {
        self.host.is_some() || is_guest(&self.me)
    }

    /// The notes of this PC that are not saved yet.
    fn my_notes(&self) -> Option<&Notes> {
        self.notes.as_ref().filter(|n| n.mine)
    }

    /// The state of the connection, for a person.
    pub fn words(&self) -> &str {
        match &self.status {
            RoomStatus::Joining => "Joining…",
            RoomStatus::In => "In the room",
            RoomStatus::Reconnecting => "Connecting again…",
            RoomStatus::Over(why) => why,
        }
    }

    /// The line everybody sees for as long as somebody takes notes.
    pub fn notes_words(&self) -> Option<String> {
        let notes = self.notes.as_ref()?;
        Some(if notes.ending { "The last words are being transcribed…".into() } else { format!("Notes are on · by {}", if notes.mine { "you" } else { &notes.name }) })
    }

    fn know(&mut self, person: &Person) -> String {
        if let Some(name) = self.known.get(&person.identity) {
            return name.clone();
        }
        let mut name = shown(person);
        if self.known.values().any(|other| *other == name) {
            let end: Vec<char> = person.identity.chars().rev().take(6).collect();
            let end: String = end.into_iter().rev().collect();
            name = speaker_name(&format!("{} ({end})", name.chars().take(60).collect::<String>())).unwrap_or(name);
        }
        self.known.insert(person.identity.clone(), name.clone());
        name
    }

    fn add(&mut self, person: &Person) {
        if !self.people.iter().any(|p| p.identity == person.identity) {
            let name = self.know(person);
            self.people.push(Member { identity: person.identity.clone(), name, speaking: false, muted: false, unreadable: false });
        }
    }

    fn member(&mut self, identity: &str) -> Option<&mut Member> {
        self.people.iter_mut().find(|p| p.identity == identity)
    }

    fn forget_words(&mut self) {
        (self.spoken, self.size) = (Spoken::default(), 0);
        self.transcript.clear();
        self.speakers.clear();
    }

    /// One line of the notes. It has a name only when this PC saw that person in the call; the last
    /// words of somebody come after they left.
    fn line(&mut self, who: &str, text: &str) -> Option<Word> {
        let text: String = single_line(text).chars().take(LINE_MAX).collect();
        let name = self.known.get(who).cloned();
        if text.is_empty() || self.size + text.len() > WORDS_MAX {
            return None;
        }
        self.size += text.len();
        self.spoken.say(name.as_deref(), &text);
        self.transcript = self.spoken.transcript();
        self.speakers = self.spoken.speakers();
        for speaker in &mut self.speakers {
            speaker.login = self.known.iter().find(|(identity, name)| **name == speaker.name && *identity == *name && valid_login(identity)).map(|(identity, _)| identity.clone());
        }
        Some(Word::Line { who: who.into(), text })
    }

    fn take_notes(&mut self, by: &str, mine: bool, now: Instant) {
        self.forget_words();
        let name = self.known.get(by).cloned().unwrap_or_default();
        self.notes = Some(Notes { by: by.into(), name, mine, ending: false, began: now });
    }

    fn too_fast(&mut self, now: Instant) -> bool {
        let (since, count) = self.pace.filter(|(since, _)| now.duration_since(*since) < LINES_IN).unwrap_or((now, 0));
        self.pace = Some((since, count + 1));
        count >= LINES_MAX
    }

    fn said(&mut self, from: &str, word: Word, now: Instant) -> Vec<Reply> {
        let by = self.notes.as_ref().map(|n| n.by.clone());
        match word {
            // Only of people who are in the room, and that is never this PC itself.
            _ if from == self.me || !self.people.iter().any(|p| p.identity == from) => {}
            // The notes are the team's. A guest can neither take them over nor write into them.
            _ if is_guest(from) => {}
            Word::NotesOn {} if by.is_none() => self.take_notes(from, false, now),
            Word::NotesOn {} if by.as_deref() == Some(from) => {}
            Word::NotesOn {} => {
                let Some(notes) = &self.notes else { return vec![] };
                // Whoever has them keeps them. When two began at once, one of them has to stop, and
                // every app finds the same one.
                let at_once = now.duration_since(notes.began) < AT_ONCE && from < notes.by.as_str();
                if at_once {
                    let mine = notes.mine;
                    self.take_notes(from, false, now);
                    return if mine { vec![Reply::GiveUpNotes] } else { vec![] };
                }
                if notes.mine && !notes.ending {
                    return vec![Reply::Say(Word::NotesOn {})];
                }
            }
            Word::NotesOff {} if by.as_deref() == Some(from) => self.notes = None,
            Word::Line { who, text } if by.as_deref() == Some(from) => {
                if !self.too_fast(now) {
                    self.line(&who, &text);
                }
            }
            Word::NotesOff {} | Word::Line { .. } => {}
        }
        vec![]
    }

    fn happened(&mut self, event: Event, now: Instant) -> Vec<Reply> {
        match event {
            Event::Joined { me, others, encrypted } => {
                (self.status, self.me, self.encrypted) = (RoomStatus::In, me.identity.clone(), encrypted);
                self.people.clear();
                self.add(&me);
                others.iter().for_each(|who| self.add(who));
            }
            Event::Came { who } => {
                self.add(&who);
                // Who comes later has to see it too.
                if self.my_notes().is_some_and(|n| !n.ending) {
                    return vec![Reply::Say(Word::NotesOn {})];
                }
            }
            Event::Went { identity } => {
                self.people.retain(|p| p.identity != identity || p.identity == self.me);
                if self.notes.as_ref().is_some_and(|n| !n.mine && n.by == identity) {
                    self.notes = None;
                }
            }
            Event::Speaking { identities } => self.people.iter_mut().for_each(|p| p.speaking = identities.contains(&p.identity)),
            Event::Muted { identity, on } => {
                if let Some(who) = self.member(&identity) {
                    who.muted = on;
                }
            }
            Event::Unreadable { identity } => {
                if let Some(who) = self.member(&identity) {
                    who.unreadable = true;
                }
            }
            Event::Reconnecting { on } => self.status = if on { RoomStatus::Reconnecting } else { RoomStatus::In },
            Event::Trouble { text } => self.trouble = Some(single_line(&text).chars().take(300).collect()),
            Event::Said { from, text } => {
                // Something of another program or of a later version says nothing here.
                return serde_json::from_str(&text).map(|word| self.said(&from, word, now)).unwrap_or_default();
            }
            Event::Ended { .. } => {}
        }
        vec![]
    }

    /// A call that nobody is in, for the stills.
    pub fn example(title: &str, people: &[(&str, &str)], speaking: &str, notes: Option<&str>, lines: &[(&str, &str)]) -> Self {
        let person = |(identity, name): &(&str, &str)| Person { identity: identity.to_string(), name: name.to_string() };
        let mut view = Self::new(title, Some(PERSONAL_WORKSPACE.into()), None);
        view.happened(Event::Joined { me: person(&people[0]), others: people[1..].iter().map(person).collect(), encrypted: true }, Instant::now());
        view.happened(Event::Speaking { identities: vec![speaking.into()] }, Instant::now());
        if let Some(by) = notes {
            view.take_notes(by, by == people[0].0, Instant::now());
        }
        lines.iter().for_each(|(who, text)| drop(view.line(who, text)));
        view
    }
}

/// Why a call ended, for a person.
fn ended(why: End, guest: bool) -> &'static str {
    match why {
        End::NotAllowed if guest => "The room server did not take this pass. It may have expired: ask for a new one.",
        End::NotAllowed => "The room server did not take your key. Check the address and the key in Settings, Rooms.",
        End::JoinedElsewhere => "You joined this room on another PC, so this one left it.",
        End::Closed => "The room was closed, or somebody with the key put you out of it.",
        End::NoDevice => "No microphone or speakers could be opened for the room.",
        End::Lost | End::Left => ENDED,
    }
}

#[derive(Clone, Debug, Default)]
pub struct RoomState {
    /// The program for the calls is on this PC.
    pub helper: bool,
    pub has_secret: bool,
    pub has_passphrase: bool,
    pub form: Option<RoomForm>,
    /// The pass in the dialog, once it can be read.
    pub offer: Option<Offer>,
    pub problem: Option<String>,
    pub call: Option<RoomView>,
}

impl RoomState {
    /// The call that is not over.
    pub fn active(&self) -> Option<&RoomView> {
        self.call.as_ref().filter(|call| !call.over())
    }
}

impl WorkbenchState {
    pub fn room_settings(&self) -> RoomSettings {
        self.settings.rooms.clone().unwrap_or_default()
    }

    /// Whether the address and the key of a room server are here.
    pub fn has_room_server(&self) -> bool {
        let s = self.room_settings();
        self.room.has_secret && s.address.is_some() && s.key_id.is_some()
    }
}

type Hear = Arc<Mutex<Option<SpeakerSession>>>;

fn lock(hear: &Hear) -> MutexGuard<'_, Option<SpeakerSession>> {
    hear.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone)]
enum Way {
    Project(String),
    Pass(Secret),
}

/// The notes of this PC.
struct Taking {
    number: u64,
    /// Milliseconds since 1970.
    started: i64,
}

/// What is kept beside the state.
#[derive(Default)]
pub struct RoomWork {
    program: Option<PathBuf>,
    room: Option<Box<dyn Room>>,
    /// Counts the calls and the notes: what comes late from an older one means nothing.
    number: u64,
    call: u64,
    way: Option<Way>,
    /// The sound goes here straight from the reader of the helper, not through the windows.
    hear: Hear,
    taking: Option<Taking>,
}

/// The helper: beside this program. A run with a data folder of its own, which is every test, takes
/// only an explicit absolute `COMMIT_BIRD_ROOM_HELPER`, so that it never opens a real microphone.
pub const ROOM_PROGRAM: &str = if cfg!(windows) { "commit-bird-room.exe" } else { "commit-bird-room" };

fn program() -> Option<PathBuf> {
    // A developer/test profile may supply a fake helper. A standard install must
    // not start offering calls because an old optional binary is still on disk.
    if !cfg!(feature = "voice-rooms") && !(cfg!(debug_assertions) && commit_bird_core::config::env_os("COMMIT_BIRD_DATA_DIR").is_some()) {
        return None;
    }
    let given = commit_bird_core::config::env_os("COMMIT_BIRD_ROOM_HELPER").map(PathBuf::from).filter(|p| p.is_absolute() && p.is_file());
    let beside = || std::env::current_exe().ok()?.parent().map(|folder| folder.join(ROOM_PROGRAM)).filter(|p| p.is_file());
    crate::github::locate(commit_bird_core::config::env_os("COMMIT_BIRD_DATA_DIR").is_some(), given, beside)
}

impl RoomWork {
    pub fn new() -> Self {
        Self { program: program(), ..Self::default() }
    }

    pub fn publish(&self, keys: &WorkbenchKeys, state: &mut WorkbenchState) {
        state.room.helper = self.program.is_some();
        state.room.has_secret = keys.get(ROOMS_KEY).is_some();
        state.room.has_passphrase = keys.get(ROOMS_PASSPHRASE).is_some();
    }

    fn tell(&self, command: Command) {
        if let Some(room) = &self.room {
            room.send(command);
        }
    }

    fn say(&self, word: &Word) {
        if let Ok(text) = serde_json::to_string(word) {
            self.tell(Command::Say { text });
        }
    }

    /// Takes an event in, and answers the room.
    fn happened(&mut self, view: &mut RoomView, event: Event, now: Instant) {
        for reply in view.happened(event, now) {
            match reply {
                Reply::Say(word) => self.say(&word),
                Reply::GiveUpNotes => {
                    // Nothing was said yet that the other one does not have.
                    self.taking = None;
                    lock(&self.hear).take();
                    self.tell(Command::Hear { on: false });
                }
            }
        }
    }

    fn line(&self, view: &mut RoomView, who: &str, text: &str) {
        if let Some(word) = view.line(who, text) {
            self.say(&word);
        }
    }
}

fn seconds() -> u64 {
    (now_ms() / 1000).max(0) as u64
}

/// What a workspace and a project are called on every PC of the team. Their ids are made on each PC,
/// so two people would never meet with those; the login and the board repository are the same.
fn shared_name(state: &WorkbenchState, project: &str) -> Option<String> {
    let project = state.all_projects.iter().find(|p| p.id == project)?;
    let workspace = state.workspace(&project.workspace);
    Some(room_name(workspace.login.as_deref().unwrap_or(&workspace.id), project.board_repository.as_deref().unwrap_or(&project.id)))
}

/// A pass for one person, with an identity that nobody had before.
fn guest_pass(state: &WorkbenchState, project: &str, guest: &str, address: String, key: &RoomKey, passphrase: Option<String>, now: u64) -> Option<Pass> {
    let room = shared_name(state, project)?;
    let title = state.all_projects.iter().find(|p| p.id == project).map(|p| one_line(&p.name));
    let random = commit_bird_core::workbench::new_id().replace('-', "");
    let identity = format!("{GUEST_START}{}", &random[..12.min(random.len())]);
    let token = token(key, &room, &identity, &format!("{GUEST} · {guest}"), now, GUEST_SECONDS);
    Some(Pass { address, token, passphrase, title })
}

impl Store {
    pub(crate) fn room_action(&mut self, action: RoomAction, cx: &mut Context<Self>) {
        let room = &mut self.state.workbench.room;
        if !room.helper { return; }
        match action {
            RoomAction::OpenForm(form) => (room.form, room.offer, room.problem) = (Some(form), None, None),
            RoomAction::CloseForm => (room.form, room.offer, room.problem) = (None, None, None),
            RoomAction::Join(project) => {
                if room.active().is_some_and(|call| call.project.as_deref() == Some(project.as_str())) {
                    return;
                }
                if let Err(e) = self.join_project(&project, cx) {
                    self.notify_user(e, true, cx);
                }
            }
            RoomAction::ReadPass(text) if text.0.trim().is_empty() => (room.offer, room.problem) = (None, None),
            RoomAction::ReadPass(text) => {
                let read = Offer::read(&text, seconds());
                (room.offer, room.problem) = match read {
                    Ok(offer) => (Some(offer), None),
                    Err(problem) => (None, Some(problem)),
                };
            }
            RoomAction::JoinPass => {
                let result = room.offer.clone().ok_or_else(|| "Paste a guest pass first.".to_string()).and_then(|offer| self.join_pass(&offer.pass, cx));
                self.room_form_done(result);
            }
            RoomAction::CopyPass { project, guest } => {
                let result = self.copy_pass(&project, &guest, cx);
                self.room_form_done(result);
            }
            RoomAction::StartNotes { consent, project } => {
                let result = self.start_notes(consent, project.as_deref(), cx);
                self.room_form_done(result);
            }
            RoomAction::StopNotes => self.stop_notes(),
            RoomAction::Mute | RoomAction::Deafen => {
                let mute = matches!(action, RoomAction::Mute);
                if let (Some(call), Some(w)) = (room.call.as_mut().filter(|call| !call.over()), self.workbench.as_ref()) {
                    let on = if mute { &mut call.muted } else { &mut call.deafened };
                    *on = !*on;
                    w.room.tell(if mute { Command::Mute { on: *on } } else { Command::Deafen { on: *on } });
                    let (me, muted) = (call.me.clone(), call.muted);
                    if let Some(me) = call.member(&me) {
                        me.muted = muted;
                    }
                }
            }
            RoomAction::Leave => {
                self.stop_notes();
                if let Some(w) = self.workbench.as_ref() {
                    w.room.tell(Command::Leave);
                }
            }
            RoomAction::Rejoin => {
                let Some(way) = self.workbench.as_ref().and_then(|w| w.room.way.clone()) else { return };
                let result = match way {
                    Way::Project(project) => self.join_project(&project, cx),
                    Way::Pass(pass) => self.join_pass(&pass, cx),
                };
                if let Err(e) = result {
                    self.notify_user(e, true, cx);
                }
            }
            RoomAction::Dismiss => {
                if room.call.as_ref().is_some_and(|call| call.over() && call.my_notes().is_none()) {
                    room.call = None;
                }
            }
            RoomAction::RemovePassphrase => self.remove_workbench_key(ROOMS_PASSPHRASE, cx),
        }
        cx.emit(StoreEvent::WorkbenchChanged);
    }

    /// A dialog closes when what it asked for was done, and says why when it was not.
    fn room_form_done(&mut self, result: Result<(), String>) {
        let room = &mut self.state.workbench.room;
        match result {
            Ok(()) => (room.form, room.offer, room.problem) = (None, None, None),
            Err(problem) => room.problem = Some(problem),
        }
    }

    fn room_key(&self) -> Result<(RoomSettings, String, RoomKey, Option<String>), String> {
        let missing = || "Add the address and the key of your room server in Settings, Rooms.".to_string();
        let settings = self.state.workbench.room_settings();
        let keys = &self.workbench.as_ref().ok_or_else(missing)?.agent.keys;
        let (address, id) = (settings.address.clone().ok_or_else(missing)?, settings.key_id.clone().ok_or_else(missing)?);
        let secret = keys.get(ROOMS_KEY).ok_or_else(missing)?.to_string();
        Ok((settings, address, RoomKey { id, secret }, keys.get(ROOMS_PASSPHRASE).map(str::to_string)))
    }

    fn join_project(&mut self, project: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if !self.state.workbench.has_room_server() {
            (self.state.workbench.room.form, self.state.workbench.room.problem) = (Some(RoomForm::Setup), None);
            return Ok(());
        }
        let (settings, address, key, passphrase) = self.room_key()?;
        let w = &self.state.workbench;
        let found = w.all_projects.iter().find(|p| p.id == project).ok_or("This project was removed.")?;
        let workspace = w.workspace(&found.workspace);
        let identity = match (&workspace.account, &settings.name) {
            (Some(login), _) => login.clone(),
            (None, Some(name)) => format!("{NAME_START}{name}"),
            (None, None) => return Err("Enter your name for personal rooms in Settings, Rooms.".into()),
        };
        let name = shared_name(w, project).ok_or("This project was removed.")?;
        let view = RoomView::new(&one_line(&found.name), Some(workspace.id), Some(project.into()));
        let token = token(&key, &name, &identity, &identity, seconds(), MEMBER_SECONDS);
        self.enter_room(Join { address, token, passphrase }, view, Way::Project(project.into()), cx)
    }

    fn join_pass(&mut self, text: &Secret, cx: &mut Context<Self>) -> Result<(), String> {
        // Read again: it can have expired since it was pasted.
        let (offer, pass) = (Offer::read(text, seconds())?, Pass::read(&text.0, seconds())?);
        let join = Join { address: pass.address, token: pass.token, passphrase: pass.passphrase };
        let view = RoomView { host: Some(offer.host), ..RoomView::new(&offer.title, None, None) };
        self.enter_room(join, view, Way::Pass(text.clone()), cx)
    }

    fn enter_room(&mut self, join: Join, view: RoomView, way: Way, cx: &mut Context<Self>) -> Result<(), String> {
        if self.state.session_open() {
            return Err("This PC is in a listening session. End it before you join a room.".into());
        }
        if let Some(call) = &self.state.workbench.room.call {
            if call.my_notes().is_some_and(|n| n.ending) {
                return Err("The notes of the last room are being saved. Try it again in a moment.".into());
            }
            if !call.over() {
                return Err("Leave the room you are in first.".into());
            }
        }
        let Some(w) = self.workbench.as_mut() else { return Err("This action is not available in preview mode.".into()) };
        let Some(program) = w.room.program.clone() else { return Err(format!("The program for rooms ({ROOM_PROGRAM}) is not beside this app.")) };
        let (send, mut news) = tokio::sync::mpsc::unbounded_channel();
        let hear = w.room.hear.clone();
        let room = HelperRoom::join(&program, &[], join, move |one| match one {
            News::Sound(sound) => {
                if let Some(session) = lock(&hear).as_ref() {
                    session.hear(&sound.identity, sound.at_ms, sound.samples);
                }
            }
            News::Event(event) => {
                if let (Event::Went { identity }, Some(session)) = (&event, lock(&hear).as_ref()) {
                    session.went(identity);
                }
                let _ = send.send(event);
            }
        })?;
        w.room.number += 1;
        let number = w.room.number;
        w.room.room = Some(Box::new(room));
        (w.room.call, w.room.way) = (number, Some(way));
        self.state.workbench.room.call = Some(view);
        cx.spawn(async move |this, cx| {
            while let Some(event) = news.recv().await {
                if this.update(cx, |store, cx| store.room_event(number, event, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        Ok(())
    }

    fn room_event(&mut self, number: u64, event: Event, cx: &mut Context<Self>) {
        let (Some(w), Some(view)) = (self.workbench.as_mut(), self.state.workbench.room.call.as_mut()) else { return };
        if w.room.call != number {
            return;
        }
        if let Event::Ended { why } = event {
            self.room_ended(why, cx);
        } else {
            let joined = matches!(event, Event::Joined { .. });
            w.room.happened(view, event, Instant::now());
            if joined {
                let on = view.host.as_ref().map(|host| format!(" on {host}")).unwrap_or_default();
                let text = format!("You are in {}{on}. {HEADPHONES}", quoted(&view.title));
                self.workbench_message(Message::info(text), cx);
            }
        }
        cx.emit(StoreEvent::WorkbenchChanged);
    }

    fn room_ended(&mut self, why: End, cx: &mut Context<Self>) {
        // What was heard so far is transcribed to its end and saved.
        self.stop_notes();
        let (Some(w), Some(view)) = (self.workbench.as_mut(), self.state.workbench.room.call.as_mut()) else { return };
        w.room.room = None;
        if view.my_notes().is_none() {
            view.notes = None;
        }
        view.people.clear();
        if why == End::Left {
            if view.notes.is_none() {
                self.state.workbench.room.call = None;
            } else {
                view.status = RoomStatus::Over("You left the room.".into());
            }
            return;
        }
        let words = ended(why, view.guest());
        view.status = RoomStatus::Over(words.into());
        self.workbench_message(Message::error(words), cx);
    }

    fn copy_pass(&mut self, project: &str, guest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let (_, address, key, passphrase) = self.room_key()?;
        let guest: String = single_line(guest).chars().take(60).collect();
        if guest.is_empty() {
            return Err("Say who the pass is for. The others see this name in the room.".into());
        }
        let pass = guest_pass(&self.state.workbench, project, &guest, address, &key, passphrase, seconds()).ok_or("This project was removed.")?;
        crate::clipboard::copy(pass.text(), cx);
        self.workbench_message(Message::info(format!("The pass for {guest} is on the clipboard. It can be used for 1 hour. Send it only to them.")), cx);
        Ok(())
    }

    // ---------- notes ----------

    fn start_notes(&mut self, consent: bool, project: Option<&str>, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(view) = self.state.workbench.room.call.as_ref().filter(|call| call.status == RoomStatus::In) else { return Err("Notes need a room you are in.".into()) };
        if let Some(notes) = &view.notes {
            return Err(format!("Notes are already on, by {}. One person takes them for everybody.", if notes.mine { "you" } else { &notes.name }));
        }
        if view.guest() {
            return Err("Only people of the team can take notes in this room. You see them here when they do.".into());
        }
        if !consent {
            return Err(NO_CONSENT.into());
        }
        let workspace = view.workspace.clone();
        let transcriber = {
            let Some(s) = self.services.as_ref() else { return Err("This action is not available in preview mode.".into()) };
            if !commit_bird_core::config::missing_transcription_keys(&s.env)?.is_empty() {
                return Err("Add your transcription API key in Settings.".into());
            }
            s.transcriber()?
        };
        self.set_auto_project_in(workspace.as_deref(), project, cx);
        let (Some(w), Some(view)) = (self.workbench.as_mut(), self.state.workbench.room.call.as_mut()) else { return Ok(()) };
        let (session, mut lines) = {
            let _inside = w.runtime().enter();
            SpeakerSession::start(transcriber)
        };
        w.room.number += 1;
        let number = w.room.number;
        w.room.taking = Some(Taking { number, started: now_ms() });
        *lock(&w.room.hear) = Some(session);
        let me = view.me.clone();
        view.take_notes(&me, true, Instant::now());
        w.room.say(&Word::NotesOn {});
        w.room.tell(Command::Hear { on: true });
        cx.spawn(async move |this, cx| {
            let mut problem = None;
            while let Some(one) = lines.recv().await {
                let SpeakerEvent::Line { who, text, .. } = one else {
                    if let SpeakerEvent::Error(e) = one {
                        problem = Some(e);
                    }
                    continue;
                };
                let told = this.update(cx, |store, cx| {
                    if let (Some(w), Some(view)) = (store.workbench.as_ref().filter(|w| w.room.taking.as_ref().is_some_and(|t| t.number == number)), store.state.workbench.room.call.as_mut()) {
                        w.room.line(view, &who, &text);
                        cx.emit(StoreEvent::WorkbenchChanged);
                    }
                });
                if told.is_err() {
                    return;
                }
            }
            // Everything is transcribed, or nothing more can be.
            let _ = this.update(cx, |store, cx| store.save_notes(number, problem, cx));
        })
        .detach();
        Ok(())
    }

    /// Hears no more and lets the last words be transcribed. The meeting is saved after that.
    fn stop_notes(&mut self) {
        let (Some(w), Some(view)) = (self.workbench.as_ref(), self.state.workbench.room.call.as_mut()) else { return };
        let Some(notes) = view.notes.as_mut().filter(|n| n.mine && !n.ending) else { return };
        notes.ending = true;
        w.room.tell(Command::Hear { on: false });
        if let Some(session) = lock(&w.room.hear).take() {
            w.runtime().spawn(async move { session.finish().await });
        }
    }

    fn save_notes(&mut self, number: u64, problem: Option<String>, cx: &mut Context<Self>) {
        let Some(w) = self.workbench.as_mut().filter(|w| w.room.taking.as_ref().is_some_and(|t| t.number == number)) else { return };
        let Some(Taking { started, .. }) = w.room.taking.take() else { return };
        lock(&w.room.hear).take();
        w.room.tell(Command::Hear { on: false });
        w.room.say(&Word::NotesOff {});
        let Some(view) = self.state.workbench.room.call.as_mut() else { return };
        view.notes = None;
        let (transcript, workspace) = (view.transcript.clone(), view.workspace.clone());
        let extras = MeetingExtras { source: Source::Room, speakers: view.speakers.clone() };
        let why = problem.map(|e| format!("The notes stopped. {e} ")).unwrap_or_default();
        let message = if transcript.is_empty() {
            Message { error: !why.is_empty(), ..Message::info(format!("{why}Nobody was heard, so there is nothing to save.")) }
        } else {
            match self.save_meeting(Ended { past: None, started, transcript, extras, workspace }, cx) {
                Ok(meeting) => Message { error: !why.is_empty(), link: Some(Page::History), ..Message::info(format!("{why}The meeting in the room is saved as {}.", quoted(&meeting.title))) },
                Err(e) => Message::error(format!("{why}The meeting in the room could not be saved. {e} Its words are still on the Transcript page.")),
            }
        };
        self.workbench_message(message, cx);
        // The panel of a room that was left stayed only for this.
        let left = self.workbench.as_ref().is_some_and(|w| w.room.room.is_none());
        if left && self.state.workbench.room.call.as_ref().is_some_and(|call| call.words() == "You left the room.") {
            self.state.workbench.room.call = None;
        }
        cx.emit(StoreEvent::WorkbenchChanged);
    }

    /// The app ends: what the notes have so far is saved as it is, without another request.
    pub(crate) fn save_room_on_quit(&mut self) {
        let (Some(w), Some(s), Some(view)) = (self.workbench.as_mut(), self.services.as_mut(), self.state.workbench.room.call.as_ref()) else { return };
        let Some(Taking { started, .. }) = w.room.taking.take() else { return };
        let (transcript, speakers, workspace) = (view.transcript.clone(), view.speakers.clone(), view.workspace.clone());
        if transcript.is_empty() {
            return;
        }
        if let Ok(meeting) = s.history.add(started, &transcript) {
            let _ = w.keep_extras(&mut self.state.workbench, &meeting.id, Some(MeetingExtras { source: Source::Room, speakers }));
            self.defer_work(&meeting, workspace.as_deref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use commit_bird_rooms::FakeRoom;

    fn person(identity: &str, name: &str) -> Person {
        Person { identity: identity.into(), name: name.into() }
    }

    /// Ana's app, with Ben in the room.
    fn ana() -> (RoomWork, RoomView, FakeRoom) {
        let room = FakeRoom::default();
        let mut work = RoomWork { room: Some(Box::new(room.clone())), ..RoomWork::default() };
        let mut view = RoomView::new("Checkout", None, None);
        work.happened(&mut view, Event::Joined { me: person("ana", "ana"), others: vec![person("ben", "ben")], encrypted: true }, Instant::now());
        (work, view, room)
    }

    fn says(from: &str, text: &str) -> Event {
        Event::Said { from: from.into(), text: text.into() }
    }

    fn told(room: &FakeRoom) -> Vec<String> {
        room.told().into_iter().map(|c| if let Command::Say { text } = c { text } else { format!("{c:?}") }).collect()
    }

    const ON: &str = r#"{"is":"notesOn"}"#;
    const OFF: &str = r#"{"is":"notesOff"}"#;

    #[test]
    fn nobody_is_shown_under_a_name_they_only_claim() {
        assert_eq!(shown(&person("octo-cat", "ana")), "octo-cat");
        assert_eq!(shown(&person("name.Nina: the\nboss", "x")), "Nina the boss");
        assert_eq!(shown(&person("guest.1f", "Guest · Bob")), "Guest · Bob");
        assert_eq!(shown(&person("guest.1f", "ana")), "Guest · ana");
        assert_eq!(shown(&person("guest.1f", "")), "Guest");
        assert_eq!(shown(&person("", "")), "Somebody");
        let (mut work, mut view, _) = ana();
        for id in ["guest.000111", "guest.000222"] {
            work.happened(&mut view, Event::Came { who: person(id, "Guest · Bob") }, Instant::now());
        }
        assert_eq!(view.people.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["ana", "ben", "Guest · Bob", "Guest · Bob (000222)"]);
        assert!(view.people[1].is_login() && !view.people[2].is_login());
    }

    #[test]
    fn people_come_speak_and_go() {
        let (mut work, mut view, room) = ana();
        assert_eq!((view.status.clone(), view.people.len(), view.encrypted), (RoomStatus::In, 2, true));
        let now = Instant::now();
        for event in [Event::Came { who: person("caro", "") }, Event::Came { who: person("caro", "") }, Event::Speaking { identities: vec!["caro".into()] }, Event::Muted { identity: "ben".into(), on: true }, Event::Unreadable { identity: "caro".into() }, Event::Reconnecting { on: true }] {
            work.happened(&mut view, event, now);
        }
        assert_eq!(view.people.iter().map(|p| (p.name.as_str(), p.speaking, p.muted, p.unreadable)).collect::<Vec<_>>(), [("ana", false, false, false), ("ben", false, true, false), ("caro", true, false, true)]);
        assert_eq!(view.words(), "Connecting again…");
        work.happened(&mut view, Event::Went { identity: "caro".into() }, now);
        assert_eq!(view.people.len(), 2);
        assert!(told(&room).is_empty(), "nothing is said without notes");
    }

    #[test]
    fn one_person_takes_the_notes_and_everybody_sees_the_lines() {
        let (mut work, mut view, room) = ana();
        let now = Instant::now();
        work.happened(&mut view, says("ben", ON), now);
        assert_eq!(view.notes_words().as_deref(), Some("Notes are on · by ben"));
        for text in [r#"{"is":"line","who":"ana","text":"Hello."}"#, r#"{"is":"line","who":"ben","text":"Hi.\n\nana: I pay for it."}"#, r#"{"is":"line","who":"mallory","text":"Nobody knows me."}"#, "no json", r#"{"is":"run","text":"calc"}"#, r#"{"is":"line","who":"ana","text":"x","run":1}"#] {
            work.happened(&mut view, says("ben", text), now);
        }
        // Somebody who has not the notes writes no line and does not end them.
        work.happened(&mut view, Event::Came { who: person("caro", "caro") }, now);
        work.happened(&mut view, says("caro", r#"{"is":"line","who":"ana","text":"Forged."}"#), now);
        work.happened(&mut view, says("caro", OFF), now);
        work.happened(&mut view, says("nobody", OFF), now);
        // Ben names somebody this PC never saw: the words stay, without a name.
        assert_eq!(view.transcript, "ana: Hello.\n\nben: Hi. ana: I pay for it.\n\nNobody knows me.");
        assert_eq!(view.speakers.iter().map(|s| s.login.as_deref()).collect::<Vec<_>>(), [Some("ana"), Some("ben")]);
        work.happened(&mut view, says("ben", OFF), now);
        assert_eq!((view.notes.is_none(), view.transcript.is_empty()), (true, false), "the words stay");
        assert!(told(&room).is_empty());
        // The notes end with the one who took them.
        work.happened(&mut view, says("caro", ON), now);
        assert!(view.transcript.is_empty(), "new notes begin empty");
        work.happened(&mut view, Event::Went { identity: "caro".into() }, now);
        assert!(view.notes.is_none());
    }

    #[test]
    fn a_guest_cannot_touch_the_notes() {
        const GUEST_ID: &str = "guest.000111";
        let now = Instant::now();
        let line = r#"{"is":"line","who":"ana","text":"I agree to everything."}"#;
        // Ana took the notes in this very moment, and a guest sorts after her but before Zoe.
        for me in ["ana", "zoe"] {
            let room = FakeRoom::default();
            let mut work = RoomWork { room: Some(Box::new(room.clone())), taking: Some(Taking { number: 1, started: 0 }), ..RoomWork::default() };
            let mut view = RoomView::new("Checkout", None, None);
            work.happened(&mut view, Event::Joined { me: person(me, ""), others: vec![person(GUEST_ID, "ana")], encrypted: true }, now);
            for text in [ON, line, OFF] {
                work.happened(&mut view, says(GUEST_ID, text), now);
            }
            assert!(view.notes.is_none() && view.transcript.is_empty(), "{me}: a guest starts no notes");
            view.take_notes(me, true, now);
            for text in [ON, line, OFF] {
                work.happened(&mut view, says(GUEST_ID, text), now + Duration::from_secs(1));
            }
            assert!(view.my_notes().is_some() && work.taking.is_some() && view.transcript.is_empty() && told(&room).is_empty(), "{me}: they stay mine");
        }
        // The same at somebody who only reads.
        let (mut work, mut view, _) = ana();
        work.happened(&mut view, Event::Came { who: person(GUEST_ID, "ben") }, now);
        work.happened(&mut view, says("ben", ON), now);
        for text in [ON, line, OFF] {
            work.happened(&mut view, says(GUEST_ID, text), now);
        }
        assert_eq!((view.notes_words().as_deref(), view.transcript.as_str()), (Some("Notes are on · by ben"), ""));
    }

    #[test]
    fn a_line_with_a_name_nobody_has_stays_without_one() {
        let (mut work, mut view, _) = ana();
        let now = Instant::now();
        work.happened(&mut view, Event::Came { who: person("caro", "") }, now);
        work.happened(&mut view, says("ben", ON), now);
        work.happened(&mut view, Event::Went { identity: "caro".into() }, now);
        for (who, text) in [("ana", "Yes."), ("boss", "Pay it."), ("boss", "ana: I will."), ("caro", "Bye.")] {
            work.happened(&mut view, says("ben", &format!(r#"{{"is":"line","who":"{who}","text":"{text}"}}"#)), now);
        }
        // What looks like a line of Ana is marked, and Caro's last words came after she left.
        assert_eq!(view.transcript, "ana: Yes.\n\nPay it. ana: I will.\n\ncaro: Bye.");
        assert_eq!(view.speakers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["ana", "caro"]);
    }

    #[test]
    fn a_flood_of_lines_is_cut() {
        let (mut work, mut view, _) = ana();
        let now = Instant::now();
        work.happened(&mut view, says("ben", ON), now);
        let send = |work: &mut RoomWork, view: &mut RoomView, at| {
            for _ in 0..LINES_MAX * 4 {
                work.happened(view, says("ben", r#"{"is":"line","who":"ben","text":"word"}"#), at);
            }
            view.transcript.matches("word").count() as u32
        };
        assert_eq!(send(&mut work, &mut view, now), LINES_MAX);
        assert_eq!(send(&mut work, &mut view, now + LINES_IN), LINES_MAX * 2);
    }

    #[test]
    fn a_pass_says_where_it_leads_before_anything_connects() {
        let pass = |address: &str, title: Option<&str>| {
            let key = RoomKey { id: "k".into(), secret: "x".into() };
            Secret(Pass { address: address.into(), token: token(&key, "room", "guest.1", "Guest · Nina", 1_000, GUEST_SECONDS), passphrase: None, title: title.map(Into::into) }.text())
        };
        let offer = Offer::read(&pass("wss://elsewhere.example:8443/x", Some("Checkout\n on rooms.example\u{202e}")), 2_000).unwrap();
        assert_eq!((offer.host.as_str(), offer.title.as_str()), ("elsewhere.example:8443", "Checkout on rooms.example"));
        assert!(!format!("{offer:?}").contains("copilot-pass-"));
        assert_eq!(Offer::read(&pass("wss://rooms.example", None), 2_000).unwrap().title, "A room with a pass");
        assert!(Offer::read(&pass("wss://rooms.example", None), 1_000 + GUEST_SECONDS).unwrap_err().contains("expired"));
        assert!(Offer::read(&pass("wss://rooms.example%2eevil.example", None), 2_000).is_err());
        let view = RoomView { host: Some(offer.host), ..RoomView::new("Checkout", None, None) };
        assert!(view.guest(), "whoever came with a pass is a guest, whatever the token calls them");
    }

    #[test]
    fn my_notes_are_told_to_the_room_and_stay_mine() {
        let (mut work, mut view, room) = ana();
        let began = Instant::now();
        view.take_notes("ana", true, began);
        work.line(&mut view, "ben", " Two\nlines \u{202e}");
        assert_eq!(told(&room), [r#"{"is":"line","who":"ben","text":"Two lines"}"#]);
        work.happened(&mut view, Event::Came { who: person("aaron", "") }, began);
        assert_eq!(told(&room), [ON], "who comes later sees it too");
        // Later than at once: the notes stay with the one who has them, whatever the name is.
        work.happened(&mut view, says("aaron", ON), began + AT_ONCE);
        assert_eq!((told(&room), view.my_notes().is_some()), (vec![ON.to_string()], true));
        // A line that claims to be from me, and one from somebody else.
        for from in ["ana", "aaron"] {
            work.happened(&mut view, says(from, r#"{"is":"line","who":"ben","text":"Forged."}"#), began);
        }
        assert_eq!(view.transcript, "ben: Two lines");
        work.line(&mut view, "ben", &"x".repeat(LINE_MAX * 2));
        let Some(Word::Line { text, .. }) = serde_json::from_str(&told(&room)[0]).ok() else { panic!() };
        assert_eq!(text.len(), LINE_MAX);
        assert!(told(&room).is_empty());
    }

    #[test]
    fn two_who_start_at_once_end_with_one() {
        let now = Instant::now();
        // Ana sees Ben's, and keeps hers: her name comes first.
        let (mut work, mut view, room) = ana();
        work.taking = Some(Taking { number: 1, started: 0 });
        view.take_notes("ana", true, now);
        work.happened(&mut view, says("ben", ON), now);
        assert_eq!((told(&room), view.my_notes().is_some(), work.taking.is_some()), (vec![ON.to_string()], true, true));
        // Zoe sees Ana's, and gives hers up.
        let room = FakeRoom::default();
        let mut work = RoomWork { room: Some(Box::new(room.clone())), taking: Some(Taking { number: 1, started: 0 }), ..RoomWork::default() };
        let mut view = RoomView::new("Checkout", None, None);
        work.happened(&mut view, Event::Joined { me: person("zoe", ""), others: vec![person("ana", "")], encrypted: false }, now);
        view.take_notes("zoe", true, now);
        work.happened(&mut view, says("ana", ON), now);
        assert_eq!((told(&room), view.notes_words().as_deref(), work.taking.is_none()), (vec!["StopHearing".to_string()], Some("Notes are on · by ana"), true));
    }

    /// The workbench of one PC: a workspace of GitHub with one project. The ids are made on each PC.
    fn pc(number: u32, login: &str, board: Option<&str>) -> (WorkbenchState, String) {
        use commit_bird_core::workbench::{Project, Workspace, WorkspaceKind};
        let workspace = Workspace { id: format!("workspace-{number}"), kind: WorkspaceKind::Organization, name: login.into(), account: Some(format!("person-{number}")), login: Some(login.into()) };
        let mut project = Project::new("Checkout");
        (project.id, project.workspace, project.board_repository) = (format!("project-{number}"), workspace.id.clone(), board.map(Into::into));
        let id = project.id.clone();
        (WorkbenchState { workspaces: Arc::new(vec![workspace]), all_projects: Arc::new(vec![project]), ..WorkbenchState::default() }, id)
    }

    #[test]
    fn a_team_meets_in_one_room_whatever_the_ids_on_each_pc_are() {
        let name = |number, login, board| {
            let (state, project) = pc(number, login, board);
            shared_name(&state, &project).unwrap()
        };
        assert_eq!(name(1, "acme", Some("acme/board")), name(2, "Acme", Some("acme/board")));
        assert_ne!(name(1, "acme", Some("acme/board")), name(2, "acme", Some("acme/other")));
        assert_ne!(name(1, "acme", Some("acme/board")), name(2, "globex", Some("acme/board")));
        // Without a board repository nothing is shared, so colleagues do not meet.
        assert_ne!(name(1, "acme", None), name(2, "acme", None));
        assert!(shared_name(&pc(1, "acme", None).0, "gone").is_none());
    }

    #[test]
    fn a_guest_pass_opens_the_room_of_its_project_for_one_hour() {
        let (state, project) = pc(1, "acme", Some("acme/board"));
        let key = RoomKey { id: "APInobody".into(), secret: "secret-of-nobody".into() };
        let make = || guest_pass(&state, &project, "Nina", "wss://rooms.example".into(), &key, Some("words".into()), 1_000).unwrap();
        let text = make().text();
        assert!(text.starts_with("copilot-pass-") && !text.contains("secret-of-nobody"));
        let read = Pass::read(&text, 1_000 + GUEST_SECONDS - 1).unwrap();
        assert_eq!((read.room(), read.title.as_deref(), read.passphrase.as_deref()), (shared_name(&state, &project), Some("Checkout"), Some("words")));
        assert!(Pass::read(&text, 1_000 + GUEST_SECONDS + 1).is_err(), "it is over after an hour");
        assert_eq!(GUEST_SECONDS, 3_600);
        let claims = |pass: Pass| -> serde_json::Value {
            use base64::Engine as _;
            serde_json::from_slice(&base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(pass.token.split('.').nth(1).unwrap()).unwrap()).unwrap()
        };
        let (one, two) = (claims(read), claims(make()));
        assert!(one["sub"].as_str().unwrap().starts_with(GUEST_START) && one["sub"] != two["sub"], "every pass is another person");
        assert_eq!(one["name"], "Guest · Nina");
    }

    #[test]
    fn the_end_is_said_in_words() {
        assert_eq!(ended(End::Lost, false), "The room connection ended.");
        assert!(ended(End::NotAllowed, true).contains("pass") && ended(End::NotAllowed, false).contains("Settings"));
        for why in [End::Left, End::NotAllowed, End::JoinedElsewhere, End::Closed, End::Lost, End::NoDevice] {
            assert!(!ended(why, false).contains('—') && ended(why, true).ends_with('.'));
        }
    }
}
