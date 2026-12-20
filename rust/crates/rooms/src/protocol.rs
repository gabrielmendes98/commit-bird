//! What the app and the helper say to each other, on the helper's stdin and stdout.
//!
//! A frame is the letter `R`, a kind, the length as four bytes (little end first) and the content:
//! JSON for commands and events, or sound. The address, the token and the passphrase travel only in
//! [`Command::Join`], so they are in no argument, no variable of the environment and no file.
use std::io::{self, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Samples in a second of [`Sound`]: one channel, as the transcription wants it.
pub const SOUND_RATE: u32 = 16_000;
/// The largest content of a data message that is sent or given on.
pub const DATA_MAX: usize = 12_000;
const FRAME_MAX: usize = 1 << 20;
const MARK: u8 = b'R';
const WORDS: u8 = 1;
const SOUND: u8 = 2;

/// From the app to the helper.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    /// The first one, and only once.
    Join { address: String, token: String, passphrase: Option<String> },
    Mute { on: bool },
    /// Stops the voices of the others. What they say still reaches the notes.
    Deafen { on: bool },
    /// Whether the helper sends [`Sound`]: only while this PC takes the notes.
    Hear { on: bool },
    /// A data message for everybody in the room.
    Say { text: String },
    Leave,
}

/// Nothing of a command is in a debug output, because one of them has the secrets.
impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Self::Join { .. } => "Join",
            Self::Mute { on: true } => "Mute",
            Self::Mute { on: false } => "Unmute",
            Self::Deafen { on: true } => "Deafen",
            Self::Deafen { on: false } => "Undeafen",
            Self::Hear { on: true } => "Hear",
            Self::Hear { on: false } => "StopHearing",
            Self::Say { .. } => "Say",
            Self::Leave => "Leave",
        })
    }
}

/// Somebody in the room. The identity is from the token; the name is what they call themselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub identity: String,
    pub name: String,
}

/// Why the connection ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum End {
    /// This app left.
    Left,
    /// The token was not taken: made with another key, for another room, or too old.
    NotAllowed,
    /// The same identity joined somewhere else.
    JoinedElsewhere,
    /// The server closed the room or put this person out.
    Closed,
    /// The server cannot be reached, or not any more.
    Lost,
    /// No microphone or no speakers that work.
    NoDevice,
}

/// From the helper to the app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "camelCase")]
pub enum Event {
    /// In the room, with those who were there before.
    Joined { me: Person, others: Vec<Person>, encrypted: bool },
    Came { who: Person },
    Went { identity: String },
    /// Everybody who speaks now.
    Speaking { identities: Vec<String> },
    Muted { identity: String, on: bool },
    /// A data message. `from` is from the connection, never from the text.
    Said { from: String, text: String },
    /// This person can not be heard, because their passphrase is another one or they have none.
    Unreadable { identity: String },
    /// The connection is lost and tried again, or is back.
    Reconnecting { on: bool },
    /// Sound could not be opened or stopped working. The call goes on without it.
    Trouble { text: String },
    /// The last one.
    Ended { why: End },
}

/// What one person said: [`SOUND_RATE`] samples a second, one channel.
#[derive(Clone, PartialEq, Eq)]
pub struct Sound {
    pub identity: String,
    /// When the first sample was there, in milliseconds since this PC joined.
    pub at_ms: u64,
    pub samples: Vec<i16>,
}

impl std::fmt::Debug for Sound {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Sound({}, {} ms, {} samples)", self.identity, self.at_ms, self.samples.len())
    }
}

/// What the app reads from the helper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FromHelper {
    Event(Event),
    Sound(Sound),
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

fn write_frame(out: &mut impl Write, kind: u8, content: &[u8]) -> io::Result<()> {
    if content.len() > FRAME_MAX {
        return Err(invalid("a message is too large"));
    }
    let mut frame = Vec::with_capacity(content.len() + 6);
    frame.extend([MARK, kind]);
    frame.extend((content.len() as u32).to_le_bytes());
    frame.extend(content);
    out.write_all(&frame)?;
    out.flush()
}

/// The next frame, or none when the other side ended between two of them.
fn read_frame(from: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0; 6];
    let mut there = 0;
    while there < head.len() {
        match from.read(&mut head[there..]) {
            Ok(0) if there == 0 => return Ok(None),
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => there += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    let length = u32::from_le_bytes([head[2], head[3], head[4], head[5]]) as usize;
    if head[0] != MARK || length > FRAME_MAX {
        return Err(invalid("this is no message"));
    }
    let mut content = vec![0; length];
    from.read_exact(&mut content)?;
    Ok(Some((head[1], content)))
}

fn words<T: DeserializeOwned>(content: &[u8]) -> io::Result<T> {
    // The text of the problem could quote a secret.
    serde_json::from_slice(content).map_err(|_| invalid("this message cannot be read"))
}

pub fn write_command(out: &mut impl Write, command: &Command) -> io::Result<()> {
    write_frame(out, WORDS, &serde_json::to_vec(command)?)
}

pub fn read_command(from: &mut impl Read) -> io::Result<Option<Command>> {
    match read_frame(from)? {
        None => Ok(None),
        Some((WORDS, content)) => words(&content).map(Some),
        Some(_) => Err(invalid("a command was expected")),
    }
}

pub fn write_event(out: &mut impl Write, event: &Event) -> io::Result<()> {
    write_frame(out, WORDS, &serde_json::to_vec(event)?)
}

pub fn write_sound(out: &mut impl Write, sound: &Sound) -> io::Result<()> {
    let name = sound.identity.as_bytes();
    let length = u16::try_from(name.len()).map_err(|_| invalid("this identity is too long"))?;
    let mut content = Vec::with_capacity(10 + name.len() + sound.samples.len() * 2);
    content.extend(length.to_le_bytes());
    content.extend(name);
    content.extend(sound.at_ms.to_le_bytes());
    content.extend(sound.samples.iter().flat_map(|s| s.to_le_bytes()));
    write_frame(out, SOUND, &content)
}

fn sound(content: &[u8]) -> Option<Sound> {
    let (length, rest) = content.split_at_checked(2)?;
    let (name, rest) = rest.split_at_checked(u16::from_le_bytes(length.try_into().ok()?).into())?;
    let (at, samples) = rest.split_at_checked(8)?;
    Some(Sound {
        identity: String::from_utf8(name.to_vec()).ok()?,
        at_ms: u64::from_le_bytes(at.try_into().ok()?),
        samples: samples.as_chunks().0.iter().map(|b| i16::from_le_bytes(*b)).collect(),
    })
}

pub fn read_from_helper(from: &mut impl Read) -> io::Result<Option<FromHelper>> {
    match read_frame(from)? {
        None => Ok(None),
        Some((WORDS, content)) => words(&content).map(|event| Some(FromHelper::Event(event))),
        Some((SOUND, content)) => sound(&content).map(|sound| Some(FromHelper::Sound(sound))).ok_or_else(|| invalid("this sound cannot be read")),
        Some(_) => Err(invalid("a message of an unknown kind")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_arrives_as_it_was_sent() {
        let commands = [
            Command::Join { address: "wss://rooms.example".into(), token: "t".into(), passphrase: Some("p".into()) },
            Command::Mute { on: true },
            Command::Say { text: "Olá\n\"there\"".into() },
            Command::Leave,
        ];
        let mut pipe = Vec::new();
        commands.iter().for_each(|c| write_command(&mut pipe, c).unwrap());
        let mut from = pipe.as_slice();
        let read: Vec<_> = std::iter::from_fn(|| read_command(&mut from).unwrap()).collect();
        assert_eq!(read, commands);

        let me = Person { identity: "octo".into(), name: "Octo".into() };
        let sound = Sound { identity: "priya-ü".into(), at_ms: 1 << 40, samples: vec![0, -1, i16::MAX, i16::MIN] };
        let event = Event::Joined { me, others: vec![], encrypted: true };
        let mut pipe = Vec::new();
        write_event(&mut pipe, &event).unwrap();
        write_sound(&mut pipe, &sound).unwrap();
        write_event(&mut pipe, &Event::Ended { why: End::JoinedElsewhere }).unwrap();
        let mut from = pipe.as_slice();
        let read: Vec<_> = std::iter::from_fn(|| read_from_helper(&mut from).unwrap()).collect();
        assert_eq!(read, [FromHelper::Event(event), FromHelper::Sound(sound), FromHelper::Event(Event::Ended { why: End::JoinedElsewhere })]);
    }

    #[test]
    fn a_broken_stream_is_an_error_and_never_a_large_buffer() {
        let cut = |bytes: &[u8]| read_from_helper(&mut &*bytes).unwrap_err().kind();
        assert_eq!(read_from_helper(&mut [].as_slice()).unwrap(), None);
        assert_eq!(cut(b"R\x01"), io::ErrorKind::UnexpectedEof);
        assert_eq!(cut(b"R\x01\x05\0\0\0{"), io::ErrorKind::UnexpectedEof);
        // Something else wrote to the same pipe.
        assert_eq!(cut(b"warning: the sky is falling"), io::ErrorKind::InvalidData);
        assert_eq!(cut(b"R\x01\xff\xff\xff\xff"), io::ErrorKind::InvalidData);
        assert_eq!(cut(b"R\x07\0\0\0\0"), io::ErrorKind::InvalidData);
        assert_eq!(cut(b"R\x02\x03\0\0\0\xff\xffa"), io::ErrorKind::InvalidData);
        assert!(write_command(&mut Vec::new(), &Command::Say { text: "a".repeat(FRAME_MAX) }).is_err());
    }

    #[test]
    fn no_secret_is_in_a_debug_output_or_an_error() {
        let join = Command::Join { address: "wss://rooms.example".into(), token: "tok3n".into(), passphrase: Some("s3cret".into()) };
        assert_eq!(format!("{join:?}"), "Join");
        let mut pipe = Vec::new();
        write_frame(&mut pipe, WORDS, br#"{"do":"join","address":"a","token":7,"passphrase":"s3cret"}"#).unwrap();
        assert!(!format!("{:?}", read_command(&mut pipe.as_slice()).unwrap_err()).contains("s3cret"));
    }
}
