//! One call: joins, carries what is said, and says why it ended.
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use commit_bird_rooms::Person;
use commit_bird_rooms::protocol::{Command, DATA_MAX, End, Event};
use commit_bird_rooms::token::is_server_address;
use futures_util::StreamExt as _;
use libwebrtc::audio_frame::AudioFrame;
use libwebrtc::audio_source::native::NativeAudioSource;
use libwebrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use libwebrtc::audio_stream::native::NativeAudioStream;
use libwebrtc::native::frame_cryptor::EncryptionState;
use livekit::e2ee::key_provider::{KeyProvider, KeyProviderOptions};
use livekit::e2ee::{E2eeOptions, EncryptionType};
use livekit::prelude::*;
use livekit::rtc_engine::EngineError;
use livekit_signaling::SignalError;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use crate::desk::{Desk, RATE, STEP};
use crate::devices::Devices;
use crate::files::Files;
use crate::out::Out;

/// What the app's own messages are sent under. Another program's are not given on.
const TOPIC: &str = "commit-bird";
const TO_JOIN: Duration = Duration::from_secs(20);
/// Less than the app waits before it ends this program.
const TO_LEAVE: Duration = Duration::from_secs(2);

/// Where the sound comes from and goes to. It stops when it is dropped.
enum Sound {
    Files { _running: crate::files::Running },
    Devices { _devices: Devices },
}

pub async fn run(address: &str, token: &str, passphrase: Option<String>, files: Option<Files>, mut commands: UnboundedReceiver<Command>, out: &Out) -> End {
    if !is_server_address(address) {
        return End::Lost;
    }
    let encrypted = passphrase.is_some();
    let mut options = RoomOptions::default();
    options.encryption = passphrase
        .map(|words| E2eeOptions { encryption_type: EncryptionType::Gcm, key_provider: KeyProvider::with_shared_key(KeyProviderOptions::default(), words.into_bytes()) });

    let connect = Room::connect(address, token, options);
    let late = sleep(TO_JOIN);
    tokio::pin!(connect, late);
    // What the app says before the room is joined counts from the first moment in it.
    let mut before = Vec::new();
    let (room, events) = loop {
        tokio::select! {
            joined = &mut connect => match joined {
                Ok(joined) => break joined,
                Err(error) => return refused(&error),
            },
            command = commands.recv() => match command {
                None | Some(Command::Leave) => return End::Left,
                Some(command) => before.push(command),
            },
            () = &mut late => return End::Lost,
        }
    };

    let me = room.local_participant();
    let (microphone, spoken) = unbounded_channel();
    let desk = Arc::new(Desk::new(me.identity().to_string(), out.clone(), microphone));
    let source = NativeAudioSource::new(AudioSourceOptions::default(), RATE, 1, 0);
    let track = LocalAudioTrack::create_audio_track("microphone", RtcAudioSource::Native(source.clone()));
    let (say, words) = unbounded_channel();

    let mut call = Call { room, desk: desk.clone(), track: track.clone(), say, out, encrypted, there: HashSet::new(), listening: HashMap::new(), unreadable: HashSet::new(), clear: HashMap::new() };
    call.joined();
    before.into_iter().for_each(|command| call.told(command));

    tokio::spawn(send_microphone(source, spoken));
    tokio::spawn(send_words(me.clone(), words));
    tokio::spawn({
        let out = out.clone();
        // Redundant packets are not encrypted the same way, so there are none in an encrypted call.
        let options = TrackPublishOptions { source: TrackSource::Microphone, red: !encrypted, ..Default::default() };
        async move {
            if me.publish_track(LocalTrack::Audio(track), options).await.is_err() {
                out.trouble("Your microphone could not be sent to the room. The others cannot hear you.");
            }
        }
    });
    let sound = match files {
        Some(files) => Sound::Files { _running: files.start(desk) },
        None => Sound::Devices { _devices: Devices::start(&desk, out) },
    };
    let why = call.until_the_end(commands, events).await;
    drop(sound);
    why
}

async fn send_microphone(source: NativeAudioSource, mut spoken: UnboundedReceiver<Box<[i16; STEP]>>) {
    while let Some(step) = spoken.recv().await {
        let frame = AudioFrame { data: step[..].into(), sample_rate: RATE, num_channels: 1, samples_per_channel: STEP as u32 };
        let _ = source.capture_frame(&frame).await;
    }
}

/// One after the other, so that they arrive in the order they were said.
async fn send_words(me: LocalParticipant, mut words: UnboundedReceiver<String>) {
    while let Some(text) = words.recv().await {
        let packet = DataPacket { payload: text.into_bytes(), topic: Some(TOPIC.into()), reliable: true, ..Default::default() };
        let _ = timeout(Duration::from_secs(5), me.publish_data(packet)).await;
    }
}

struct Call<'a> {
    room: Room,
    desk: Arc<Desk>,
    track: LocalAudioTrack,
    say: tokio::sync::mpsc::UnboundedSender<String>,
    out: &'a Out,
    encrypted: bool,
    there: HashSet<String>,
    listening: HashMap<String, JoinHandle<()>>,
    unreadable: HashSet<String>,
    /// Whether what arrives of a person is decrypted. In a call without encryption nothing has to be.
    clear: HashMap<String, Arc<AtomicBool>>,
}

fn person(identity: ParticipantIdentity, name: String) -> Person {
    Person { identity: identity.to_string(), name }
}

impl Call<'_> {
    fn joined(&mut self) {
        let me = self.room.local_participant();
        let others: Vec<_> = self.room.remote_participants().into_values().map(|p| person(p.identity(), p.name())).collect();
        self.there.extend(others.iter().map(|p| p.identity.clone()));
        self.out.event(Event::Joined { me: person(me.identity(), me.name()), others, encrypted: self.encrypted });
    }

    fn told(&mut self, command: Command) {
        match command {
            Command::Mute { on } => {
                self.desk.mute(on);
                if on { self.track.mute() } else { self.track.unmute() }
            }
            Command::Deafen { on } => self.desk.deafen(on),
            Command::Hear { on } => self.desk.hear(on),
            Command::Say { text } if text.len() <= DATA_MAX => {
                let _ = self.say.send(text);
            }
            // The app joins once, leaves in the loop, and does not say what is too long.
            Command::Join { .. } | Command::Leave | Command::Say { .. } => {}
        }
    }

    async fn until_the_end(&mut self, mut commands: UnboundedReceiver<Command>, mut events: UnboundedReceiver<RoomEvent>) -> End {
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    None | Some(Command::Leave) => {
                        let _ = timeout(TO_LEAVE, self.room.close()).await;
                        return End::Left;
                    }
                    Some(command) => self.told(command),
                },
                event = events.recv() => match event {
                    None => return End::Lost,
                    Some(RoomEvent::Disconnected { reason }) => return ended(reason),
                    Some(event) => self.happened(event),
                },
            }
        }
    }

    fn happened(&mut self, event: RoomEvent) {
        match event {
            RoomEvent::ParticipantConnected(who) | RoomEvent::ParticipantActive(who) => {
                let who = person(who.identity(), who.name());
                if self.there.insert(who.identity.clone()) {
                    self.out.event(Event::Came { who });
                }
            }
            RoomEvent::ParticipantDisconnected(who) => {
                let identity = who.identity().to_string();
                self.silent(&identity);
                self.unreadable.remove(&identity);
                self.clear.remove(&identity);
                if self.there.remove(&identity) {
                    self.out.event(Event::Went { identity });
                }
            }
            RoomEvent::TrackSubscribed { track: RemoteTrack::Audio(track), publication, participant } => {
                let identity = participant.identity().to_string();
                // The library would play somebody who is not encrypted in an encrypted call, and give
                // the noise of somebody who is to a call without a passphrase. Neither is heard here.
                if (publication.encryption_type() != EncryptionType::None) != self.encrypted {
                    publication.set_subscribed(false);
                    self.cannot_read(identity);
                    return;
                }
                if publication.is_muted() {
                    self.out.event(Event::Muted { identity: identity.clone(), on: true });
                }
                self.silent(&identity);
                let mut stream = NativeAudioStream::new(track.rtc_track(), RATE as i32, 1);
                // The first packets can be here before the library decrypts them. They are noise.
                let (desk, name, clear) = (self.desk.clone(), identity.clone(), self.clear(&identity));
                let listening = tokio::spawn(async move {
                    while let Some(frame) = stream.next().await {
                        if clear.load(Ordering::Relaxed) {
                            desk.said(&name, &frame.data);
                        }
                    }
                });
                self.listening.insert(identity, listening);
            }
            RoomEvent::TrackUnsubscribed { participant, .. } => {
                let identity = participant.identity();
                self.silent(identity.as_str());
                self.clear.remove(identity.as_str());
            }
            RoomEvent::TrackMuted { participant, .. } => self.out.event(Event::Muted { identity: participant.identity().to_string(), on: true }),
            RoomEvent::TrackUnmuted { participant, .. } => self.out.event(Event::Muted { identity: participant.identity().to_string(), on: false }),
            RoomEvent::ActiveSpeakersChanged { speakers } => {
                self.out.event(Event::Speaking { identities: speakers.iter().map(|p| p.identity().to_string()).collect() });
            }
            // Who sent it is what the server says of the connection. A message of the server itself, of
            // another program, or without encryption in an encrypted call is nobody's.
            RoomEvent::DataReceived { payload, topic, participant: Some(from), .. } if topic.as_deref() == Some(TOPIC) && payload.len() <= DATA_MAX => {
                if self.encrypted && !from.is_encrypted() {
                    self.cannot_read(from.identity().to_string());
                } else if let Ok(text) = std::str::from_utf8(&payload) {
                    self.out.event(Event::Said { from: from.identity().to_string(), text: text.into() });
                }
            }
            RoomEvent::E2eeStateChanged { participant: Participant::Remote(who), state } => match state {
                EncryptionState::DecryptionFailed | EncryptionState::MissingKey | EncryptionState::InternalError => {
                    let identity = who.identity().to_string();
                    self.clear(&identity).store(false, Ordering::Relaxed);
                    self.cannot_read(identity);
                }
                EncryptionState::Ok => {
                    self.clear(who.identity().as_str()).store(true, Ordering::Relaxed);
                    self.unreadable.remove(who.identity().as_str());
                }
                _ => {}
            },
            RoomEvent::Reconnecting => self.out.event(Event::Reconnecting { on: true }),
            RoomEvent::Reconnected => self.out.event(Event::Reconnecting { on: false }),
            _ => {}
        }
    }

    fn clear(&mut self, identity: &str) -> Arc<AtomicBool> {
        self.clear.entry(identity.to_string()).or_insert_with(|| Arc::new(AtomicBool::new(!self.encrypted))).clone()
    }

    fn silent(&mut self, identity: &str) {
        if let Some(listening) = self.listening.remove(identity) {
            listening.abort();
        }
        self.desk.went(identity);
    }

    /// Told once, not for every packet.
    fn cannot_read(&mut self, identity: String) {
        if self.unreadable.insert(identity.clone()) {
            self.out.event(Event::Unreadable { identity });
        }
    }
}

/// Why the room could not be joined. The text of the error can hold the address with the token, so it
/// is not given on.
fn refused(error: &RoomError) -> End {
    match error {
        RoomError::Engine(EngineError::Signal(SignalError::Client(status, _))) if matches!(status.as_u16(), 401 | 403) => End::NotAllowed,
        _ => End::Lost,
    }
}

/// The reason as the server says it, which is another type than the one of a person who went.
fn ended(reason: livekit::DisconnectReason) -> End {
    use livekit::DisconnectReason;

    match reason {
        DisconnectReason::ClientInitiated => End::Left,
        DisconnectReason::DuplicateIdentity => End::JoinedElsewhere,
        DisconnectReason::ParticipantRemoved | DisconnectReason::RoomDeleted | DisconnectReason::RoomClosed | DisconnectReason::ServerShutdown => End::Closed,
        DisconnectReason::JoinFailure => End::NotAllowed,
        _ => End::Lost,
    }
}
