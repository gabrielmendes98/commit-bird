//! What is told to the app. One thread writes, so nothing else waits for the pipe.
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use commit_bird_rooms::protocol::{End, Event, Sound, write_event, write_sound};

/// Sound that may wait for an app that does not read: ten seconds of three people. What comes after
/// is lost. An event never is.
const SOUNDS_MAX: usize = 300;

enum Message {
    Event(Event),
    Sound(Sound),
    /// The last one, and whom to tell that it is written.
    End(End, Sender<()>),
}

#[derive(Clone)]
pub struct Out {
    messages: Sender<Message>,
    sounds: Arc<AtomicUsize>,
}

impl Out {
    pub fn start() -> Self {
        let (messages, waiting) = channel();
        let sounds = Arc::new(AtomicUsize::new(0));
        std::thread::spawn({
            let sounds = sounds.clone();
            move || {
                let mut stdout = std::io::stdout().lock();
                for message in waiting {
                    let written = match message {
                        Message::Event(event) => write_event(&mut stdout, &event),
                        Message::Sound(sound) => {
                            sounds.fetch_sub(1, Ordering::Relaxed);
                            write_sound(&mut stdout, &sound)
                        }
                        Message::End(why, done) => {
                            let written = write_event(&mut stdout, &Event::Ended { why });
                            let _ = done.send(());
                            written
                        }
                    };
                    if written.is_err() {
                        // Nobody reads any more: the app is gone.
                        std::process::exit(0);
                    }
                }
            }
        });
        Self { messages, sounds }
    }

    pub fn event(&self, event: Event) {
        let _ = self.messages.send(Message::Event(event));
    }

    pub fn trouble(&self, text: impl Into<String>) {
        self.event(Event::Trouble { text: text.into() });
    }

    pub fn sound(&self, sound: Sound) {
        if self.sounds.fetch_add(1, Ordering::Relaxed) < SOUNDS_MAX {
            let _ = self.messages.send(Message::Sound(sound));
        } else {
            self.sounds.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// Writes the last word and waits until it is written.
    pub fn end(&self, why: End) {
        let (done, written) = channel();
        let _ = self.messages.send(Message::End(why, done));
        let _ = written.recv_timeout(Duration::from_secs(1));
    }
}
