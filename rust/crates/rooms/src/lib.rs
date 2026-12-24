//! Voice rooms, as the app sees them. The calls themselves run in a program of their own,
//! `commit-bird-room` (`rust/room-helper`): its library is large, is linked another way, and can end
//! the process it runs in. This crate has no WebRTC in it. It has what both sides share:
//!
//! - [`protocol`]: what they say to each other
//! - [`token`]: who may join which room, and guest passes
//! - [`client`]: starts the helper and outlives it
//! - [`wav`]: the sound of the tests
pub mod client;
pub mod protocol;
pub mod token;
pub mod wav;

pub use client::HelperRoom;
pub use protocol::{Command, End, Event, Person, SOUND_RATE, Sound};

/// Where to join, and with what. All of it is secret or close to it.
#[derive(Clone)]
pub struct Join {
    pub address: String,
    pub token: String,
    pub passphrase: Option<String>,
}

impl std::fmt::Debug for Join {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Join")
    }
}

/// What happens in a room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Event(Event),
    /// What one person said, while [`Command::Hear`] is on.
    Sound(Sound),
}

/// A room that was joined. It is left with [`Command::Leave`] or when the value is dropped.
pub trait Room: Send {
    fn send(&self, command: Command);
}

/// A room of the tests: it keeps what it was told, and the test says what happens in it.
#[derive(Clone, Debug, Default)]
pub struct FakeRoom(std::sync::Arc<std::sync::Mutex<Vec<Command>>>);

impl FakeRoom {
    /// What it was told since the last time.
    pub fn told(&self) -> Vec<Command> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }
}

impl Room for FakeRoom {
    fn send(&self, command: Command) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(command);
    }
}
