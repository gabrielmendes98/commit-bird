//! Transcription of a room, where everybody is a stream of sound of their own. [`crate::live`] has
//! one mixed recording and stays as it is; here every person has a [`Chunker`], so a line has the
//! name of the one who said it and nothing is guessed.
//!
//! One worker transcribes the chunks one at a time, in the order in which they began: a short "yes"
//! does not come before the long question it was said to. A person who is quiet costs nothing.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::audio::{Chunker, TARGET_RATE, wav_bytes, wav_has_audio};
use crate::js;
use crate::live::{Transcribe, prompt_tail};

/// A person who is quiet for this long has finished what they said.
const PAUSE: Duration = Duration::from_secs(1);
/// Below this peak a piece of sound is silence. Rooms take the noise out before it gets here.
const QUIET_PEAK: u16 = 200;
/// How long the last words may take when the notes end.
pub const TO_FINISH: Duration = Duration::from_secs(30);
/// A chunk that fails is tried again after these, because an hour of notes is worth more than one
/// answer of the service.
const AGAIN: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(4)];

#[derive(Clone, PartialEq, Eq)]
pub enum SpeakerEvent {
    /// One line of one person. `at_ms` is when it began, on the clock of the sound.
    Line { who: String, at_ms: u64, text: String },
    /// The transcription stopped by itself. What was heard before stays.
    Error(String),
}

private_debug!(SpeakerEvent);

enum Message {
    Sound { who: String, at_ms: u64, samples: Vec<i16> },
    Went(String),
    Finish(oneshot::Sender<()>),
}

struct Chunk {
    who: String,
    at_ms: u64,
    samples: Vec<i16>,
}

struct Voice {
    chunker: Chunker,
    /// When the first sample that waits was said.
    began: u64,
    /// When something was said last.
    spoke: Instant,
}

/// Cuts the voices, and gives the chunks out in the order in which they began.
#[derive(Default)]
struct Order {
    /// Those who speak now.
    voices: HashMap<String, Voice>,
    cut: Vec<Chunk>,
}

impl Order {
    fn hear(&mut self, who: String, at_ms: u64, samples: &[i16], now: Instant) {
        let quiet = samples.iter().all(|s| s.unsigned_abs() < QUIET_PEAK);
        if quiet && !self.voices.contains_key(&who) {
            return;
        }
        let voice = self.voices.entry(who.clone()).or_insert_with(|| Voice { chunker: Chunker::new(), began: at_ms, spoke: now });
        if !quiet {
            voice.spoke = now;
        }
        for samples in voice.chunker.push(samples) {
            let at_ms = voice.began;
            voice.began += samples.len() as u64 * 1000 / u64::from(TARGET_RATE);
            self.cut.push(Chunk { who: who.clone(), at_ms, samples });
        }
    }

    fn finish(&mut self, who: &str) {
        if let Some(mut voice) = self.voices.remove(who) {
            self.cut.push(Chunk { who: who.into(), at_ms: voice.began, samples: voice.chunker.flush() });
        }
    }

    /// Ends what is over: after a pause, or everything.
    fn finish_where(&mut self, over: impl Fn(&Voice) -> bool) {
        let who: Vec<_> = self.voices.iter().filter(|(_, v)| over(v)).map(|(who, _)| who.clone()).collect();
        who.iter().for_each(|who| self.finish(who));
    }

    /// The chunks before which nobody can have anything more to say.
    fn ready(&mut self) -> Vec<Chunk> {
        let open = self.voices.values().map(|v| v.began).min().unwrap_or(u64::MAX);
        self.cut.sort_by_key(|chunk| chunk.at_ms);
        let first = self.cut.partition_point(|chunk| chunk.at_ms <= open);
        self.cut.drain(..first).collect()
    }
}

/// The transcription of one room. It stops when the value is dropped.
pub struct SpeakerSession {
    tell: mpsc::UnboundedSender<Message>,
    cancel: CancellationToken,
}

impl SpeakerSession {
    /// Starts it inside a Tokio runtime.
    pub fn start(transcriber: Arc<dyn Transcribe>) -> (Self, mpsc::UnboundedReceiver<SpeakerEvent>) {
        let (tell, told) = mpsc::unbounded_channel();
        let (events, news) = mpsc::unbounded_channel();
        let (jobs, work) = mpsc::unbounded_channel();
        let cancel = CancellationToken::new();
        tokio::spawn(cut(told, jobs, cancel.clone()));
        tokio::spawn(transcribe(work, transcriber, events, cancel.clone()));
        (Self { tell, cancel }, news)
    }

    /// Sound of one person, one channel at [`TARGET_RATE`].
    pub fn hear(&self, who: &str, at_ms: u64, samples: Vec<i16>) {
        let _ = self.tell.send(Message::Sound { who: who.into(), at_ms, samples });
    }

    /// The last words of somebody who left.
    pub fn went(&self, who: &str) {
        let _ = self.tell.send(Message::Went(who.into()));
    }

    /// Transcribes what was heard until now. After it there are no more lines.
    pub fn finish(&self) -> impl Future<Output = ()> + Send + 'static {
        let (done, finished) = oneshot::channel();
        let _ = self.tell.send(Message::Finish(done));
        let cancel = self.cancel.clone();
        async move {
            let _ = tokio::time::timeout(TO_FINISH, finished).await;
            cancel.cancel();
        }
    }
}

impl Drop for SpeakerSession {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

enum Work {
    Chunk(Chunk),
    Finish(oneshot::Sender<()>),
}

async fn cut(mut told: mpsc::UnboundedReceiver<Message>, jobs: mpsc::UnboundedSender<Work>, cancel: CancellationToken) {
    let mut order = Order::default();
    let mut look = tokio::time::interval(Duration::from_millis(100));
    loop {
        let message = tokio::select! {
            () = cancel.cancelled() => return,
            message = told.recv() => message,
            _ = look.tick() => {
                // Somebody who is muted sends nothing at all, so this does not wait for their sound.
                order.finish_where(|voice| voice.spoke.elapsed() >= PAUSE);
                order.ready().into_iter().for_each(|chunk| drop(jobs.send(Work::Chunk(chunk))));
                continue;
            }
        };
        let mut finish = None;
        match message {
            Some(Message::Sound { who, at_ms, samples }) => order.hear(who, at_ms, &samples, Instant::now()),
            Some(Message::Went(who)) => order.finish(&who),
            Some(Message::Finish(done)) => {
                order.finish_where(|_| true);
                finish = Some(done);
            }
            None => return,
        }
        order.ready().into_iter().for_each(|chunk| drop(jobs.send(Work::Chunk(chunk))));
        if let Some(done) = finish {
            let _ = jobs.send(Work::Finish(done));
            return;
        }
    }
}

async fn transcribe(mut work: mpsc::UnboundedReceiver<Work>, transcriber: Arc<dyn Transcribe>, events: mpsc::UnboundedSender<SpeakerEvent>, cancel: CancellationToken) {
    let ready = tokio::select! {
        biased;
        () = cancel.cancelled() => return,
        ready = transcriber.prepare(cancel.child_token()) => ready,
    };
    if let Err(error) = ready {
        let _ = events.send(SpeakerEvent::Error(error));
        return;
    }
    // The end of what was said, by whomever: it helps the next chunk with names and words.
    let mut before = String::new();
    let mut index = 0;
    while let Some(work) = work.recv().await {
        let chunk = match work {
            Work::Chunk(chunk) => chunk,
            Work::Finish(done) => {
                let _ = done.send(());
                return;
            }
        };
        let wav = wav_bytes(&chunk.samples, TARGET_RATE, 1);
        if !wav_has_audio(&wav) {
            continue;
        }
        index += 1;
        let (name, prompt) = (format!("{index:04}.wav"), prompt_tail(&before));
        let mut waits = AGAIN.into_iter();
        let text = loop {
            let answer = tokio::select! {
                biased;
                () = cancel.cancelled() => return,
                answer = transcriber.transcribe(wav.clone(), &name, prompt.as_deref(), cancel.child_token()) => answer,
            };
            match (answer, waits.next()) {
                (Ok(text), _) => break text,
                (Err(_), Some(wait)) => tokio::select! {
                    () = cancel.cancelled() => return,
                    () = tokio::time::sleep(wait) => {}
                },
                (Err(error), None) => {
                    let _ = events.send(SpeakerEvent::Error(error));
                    return;
                }
            }
        };
        let text = js::trim(&text);
        if !text.is_empty() {
            before = prompt_tail(&format!("{before} {text}")).unwrap_or_default();
            let _ = events.send(SpeakerEvent::Line { who: chunk.who, at_ms: chunk.at_ms, text: text.into() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::future::BoxFuture;
    use std::sync::Mutex;

    const MS: usize = TARGET_RATE as usize / 1000;

    /// Says how loud the chunk is, which is how the tests tell the voices apart.
    #[derive(Default)]
    struct Loudness {
        asked: Mutex<Vec<(usize, Option<String>)>>,
        fails: Mutex<usize>,
    }

    impl Transcribe for Loudness {
        fn transcribe<'a>(&'a self, wav: Vec<u8>, _: &'a str, prompt: Option<&'a str>, _: CancellationToken) -> BoxFuture<'a, Result<String, String>> {
            let peak = wav[44..].as_chunks().0.iter().map(|b| i16::from_le_bytes(*b)).max().unwrap_or(0);
            self.asked.lock().unwrap().push(((wav.len() - 44) / 2 / MS, prompt.map(str::to_string)));
            let mut fails = self.fails.lock().unwrap();
            let answer = if *fails > 0 { Err("busy".to_string()) } else { Ok(format!(" said {peak} ")) };
            *fails = fails.saturating_sub(1);
            Box::pin(std::future::ready(answer))
        }
    }

    fn tell(order: &mut Order, who: &str, from: u64, to: u64, level: i16) {
        (from..to).step_by(100).for_each(|at| order.hear(who.into(), at, &vec![level; 100 * MS], Instant::now()));
    }

    #[test]
    fn chunks_come_in_the_order_in_which_they_began() {
        let mut order = Order::default();
        tell(&mut order, "ana", 0, 2_000, 0);
        assert!(order.voices.is_empty(), "silence is nobody's turn");
        tell(&mut order, "ana", 2_000, 5_000, 1_000);
        tell(&mut order, "ben", 3_000, 4_000, 2_000);
        order.finish("ben");
        assert!(order.ready().is_empty(), "ana began before ben and is not done");
        tell(&mut order, "caro", 4_500, 5_000, 3_000);
        order.finish("ana");
        let ready: Vec<_> = order.ready().into_iter().map(|c| (c.who, c.at_ms, c.samples.len() / MS)).collect();
        assert_eq!(ready, [("ana".into(), 2_000, 3_000), ("ben".into(), 3_000, 1_000)]);
        order.finish_where(|_| true);
        assert_eq!(order.ready().iter().map(|c| c.at_ms).collect::<Vec<_>>(), [4_500]);
        // A long speech is cut on the way, and every part knows when it began.
        tell(&mut order, "ana", 10_000, 35_000, 1_000);
        order.finish("ana");
        let parts = order.ready();
        assert!(parts.len() >= 3);
        assert!(parts.windows(2).all(|p| p[1].at_ms == p[0].at_ms + (p[0].samples.len() / MS) as u64));
    }

    #[tokio::test(start_paused = true)]
    async fn every_line_has_its_speaker_and_silence_is_not_sent() {
        let service = Arc::new(Loudness::default());
        let (session, mut news) = SpeakerSession::start(service.clone());
        for at in (0..2_000).step_by(100) {
            session.hear("ana", at, vec![1_000; 100 * MS]);
            session.hear("ben", at, vec![if at >= 1_000 { 2_000 } else { 0 }; 100 * MS]);
            session.hear("caro", at, vec![0; 100 * MS]);
        }
        session.went("ana");
        session.finish().await;
        let line = |who: &str, at_ms, text: &str| SpeakerEvent::Line { who: who.into(), at_ms, text: text.into() };
        assert_eq!(news.recv().await, Some(line("ana", 0, "said 1000")));
        assert_eq!(news.recv().await, Some(line("ben", 1_000, "said 2000")));
        assert_eq!(news.recv().await, None);
        assert_eq!(*service.asked.lock().unwrap(), [(2_000, None), (1_000, Some("said 1000".into()))]);
    }

    #[tokio::test(start_paused = true)]
    async fn one_bad_answer_does_not_end_the_notes_but_a_dead_service_does() {
        let service = Arc::new(Loudness { fails: Mutex::new(2), ..Loudness::default() });
        let (session, mut news) = SpeakerSession::start(service.clone());
        session.hear("ana", 0, vec![1_000; 1_000 * MS]);
        session.went("ana");
        assert!(matches!(news.recv().await, Some(SpeakerEvent::Line { .. })));
        *service.fails.lock().unwrap() = 99;
        session.hear("ana", 2_000, vec![1_000; 1_000 * MS]);
        session.went("ana");
        assert_eq!(news.recv().await, Some(SpeakerEvent::Error("busy".into())));
        assert_eq!(news.recv().await, None);
        session.finish().await;
    }
}
