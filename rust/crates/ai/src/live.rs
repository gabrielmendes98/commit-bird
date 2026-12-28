//! Live transcription (`RotatingLiveSession` in `src/live-session.ts`, the cloud path).
//!
//! An audio thread receives [`AudioFrame`]s from the capture, mixes them
//! ([`Mixer`]) and cuts chunks ([`Chunker`]); a worker task transcribes the chunks one
//! at a time in recording order. Text accumulates joined with single spaces, and each
//! request passes the end of the transcript so far as the `prompt`.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use commit_bird_core::review::Turn;
use commit_bird_core::types::{AudioFrame, AudioSource};
use futures_util::future::BoxFuture;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::audio::{Chunker, Mixer, TARGET_RATE, wav_bytes, wav_has_audio};
use crate::auto_answer::{ACTIVITY_INTERVAL, audible};
use crate::js;

pub const NOT_LISTENING_MESSAGE: &str = "Not listening.";
pub const STOPPED_MESSAGE: &str = "Stopped.";
pub const FLUSH_TIMEOUT_MESSAGE: &str = "Timed out waiting for audio capture to flush.";
/// Reported when the frame sender goes away while the session is listening (the
/// original's "audio-capture exited").
pub const CAPTURE_ENDED_MESSAGE: &str = "Audio capture stopped unexpectedly.";

/// Characters of transcript sent as the `prompt` of the next request.
const PROMPT_CHARS: usize = 200;

/// Transcribes one chunk. `cancel` is cancelled when the session stops.
pub trait Transcribe: Send + Sync {
    /// Prepare local assets and permissions before transcribing the first chunk.
    fn prepare(&self, _cancel: CancellationToken) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    fn transcribe<'a>(
        &'a self,
        wav: Vec<u8>,
        file_name: &'a str,
        prompt: Option<&'a str>,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<String, String>>;
}

/// Something the application should show.
#[derive(Clone, PartialEq, Eq)]
pub enum LiveEvent {
    /// The whole transcript so far (`onTranscript`).
    Transcript(String),
    /// Someone is speaking (`onActivity`), at most every 150 ms.
    Activity,
    /// The session stopped on its own (`onUnexpectedExit`): a chunk failed to transcribe
    /// or the capture ended.
    Error(String),
}

impl std::fmt::Debug for LiveEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Transcript(_) => "Transcript(..)",
            Self::Activity => "Activity",
            Self::Error(_) => "Error(..)",
        })
    }
}

/// Tuning for tests and callers; [`Default`] is the original behaviour.
#[derive(Clone, Debug)]
pub struct LiveOptions {
    /// How long a flush may wait for the audio thread to cut (`src/live-session.ts:96`).
    pub flush_timeout: Duration,
    /// How often the audio thread checks for commands while no frames arrive.
    pub poll_interval: Duration,
    /// After this long without frames, buffered audio is cut and transcribed. Loopback
    /// delivers nothing while nothing plays, so without it the end of a System-only
    /// utterance would wait for the next sound (the original rotated on a timer).
    pub idle_cut: Duration,
    /// Report [`LiveEvent::Activity`] while the system audio is audible (`AUTO_ANSWER=on`).
    pub monitor_activity: bool,
    /// Test hook: the audio thread ignores flush requests.
    #[cfg(test)]
    pub(crate) stall_flush: bool,
}

impl Default for LiveOptions {
    fn default() -> Self {
        Self {
            flush_timeout: Duration::from_secs(5),
            poll_interval: Duration::from_millis(20),
            idle_cut: Duration::from_secs(1),
            monitor_activity: false,
            #[cfg(test)]
            stall_flush: false,
        }
    }
}

/// The last ~200 characters of the transcript, starting at a word boundary (unless the
/// tail has no whitespace at all, as in unspaced scripts); `None` when empty.
pub fn prompt_tail(transcript: &str) -> Option<String> {
    let text = js::trim(transcript);
    if text.is_empty() {
        return None;
    }
    let count = text.chars().count();
    if count <= PROMPT_CHARS {
        return Some(text.to_string());
    }
    let (start, _) = text.char_indices().nth(count - PROMPT_CHARS).unwrap_or((0, ' '));
    let tail = &text[start..];
    if text[..start].ends_with(char::is_whitespace) {
        return Some(tail.trim_start().to_string());
    }
    let words = tail.find(char::is_whitespace).map(|at| tail[at..].trim_start()).unwrap_or("");
    Some(if words.is_empty() { tail } else { words }.to_string())
}

enum Command {
    Source(AudioSource, bool),
    Flush { flushed: oneshot::Sender<()>, done: oneshot::Sender<Result<(), String>> },
}

struct Job {
    passage: Turn,
    index: usize,
    samples: Vec<i16>,
    done: Option<oneshot::Sender<Result<(), String>>>,
}

#[derive(Default)]
struct State {
    turns:Vec<Turn>,
    request: Option<Instant>,
    transcript: String,
    stopping: bool,
    failure: Option<String>,
}

/// Normalize mixed RMS from a quiet noise floor (-54 dBFS) to loud speech (-12 dBFS).
fn volume(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.;
    }
    let energy = samples.iter().map(|&s| f32::from(s).powi(2)).sum::<f32>();
    let power = energy / samples.len() as f32 / 32768_f32.powi(2);
    ((10. * power.log10() + 54.) / 42.).clamp(0., 1.)
}

/// A display tap on the mixed PCM. It holds no audio, and producers never
/// block capture waiting for a display frame. Loopback can go silent without
/// sending a final zero, so a reading has a short lifetime.
#[derive(Default)]
pub struct AudioMeter(Mutex<Option<(Instant, f32)>>);

impl AudioMeter {
    pub fn feed(&self, samples: &[i16]) -> f32 {
        let level = volume(samples);
        if !samples.is_empty() && let Ok(mut meter) = self.0.try_lock() {
            *meter = Some((Instant::now(), level));
        }
        level
    }

    pub fn level(&self) -> f32 {
        let sample = *self.0.lock().unwrap_or_else(|e| e.into_inner());
        sample.filter(|(at, _)| at.elapsed() < Duration::from_millis(100))
            .map_or(0., |(_, level)| level)
    }
}

struct Shared {
    meter: AudioMeter,
    state: Mutex<State>,
    cancel: CancellationToken,
    events: mpsc::UnboundedSender<LiveEvent>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Why the session no longer accepts work, if it doesn't.
    fn halted(&self) -> Option<String> {
        let state = self.state();
        state.stopping.then(|| state.failure.clone().unwrap_or_else(|| STOPPED_MESSAGE.into()))
    }

    fn halt_message(&self) -> String {
        self.halted().unwrap_or_else(|| STOPPED_MESSAGE.into())
    }

    /// `fail()`: report and stop, unless already stopping.
    fn fail(&self, error: String) {
        {
            let mut state = self.state();
            if state.stopping {
                return;
            }
            state.stopping = true;
            state.failure = Some(error.clone());
        }
        self.cancel.cancel();
        let _ = self.events.send(LiveEvent::Error(error));
    }

    async fn process(&self, job: &Job, transcriber: &dyn Transcribe) -> Result<(), String> {
        if let Some(reason) = self.halted() {
            return Err(reason);
        }
        let wav = wav_bytes(&job.samples, TARGET_RATE, 1);
        if !wav_has_audio(&wav) {
            return Ok(());
        }
        let prompt = prompt_tail(&self.state().transcript);
        let name = format!("{:04}.wav", job.index);
        self.state().request = Some(Instant::now());
        let result = tokio::select! {
            biased;
            _ = self.cancel.cancelled() => Err(self.halt_message()),
            result = transcriber.transcribe(wav, &name, prompt.as_deref(), self.cancel.child_token()) => result,
        };
        self.state().request = None;
        match result {
            Ok(text) => {
                let text = js::trim(&text);
                let mut state = self.state();
                if state.stopping {
                    return Err(state.failure.clone().unwrap_or_else(|| STOPPED_MESSAGE.into()));
                }
                if !text.is_empty() {
                    if !state.transcript.is_empty() {
                        state.transcript.push(' ');
                    }
                    let mut turn=job.passage.clone();
                    turn.text=text.to_string();
                    state.turns.push(turn);
                    state.transcript.push_str(text);
                    let _ = self.events.send(LiveEvent::Transcript(state.transcript.clone()));
                }
                Ok(())
            }
            Err(error) => {
                if let Some(reason) = self.halted() {
                    return Err(reason);
                }
                self.fail(error.clone());
                Err(error)
            }
        }
    }
}

/// One listening session. Start it with [`LiveSession::start`] inside a Tokio runtime;
/// stop the session before dropping the capture, or the end of the frame stream is
/// reported as [`CAPTURE_ENDED_MESSAGE`].
pub struct LiveSession {
    shared: Arc<Shared>,
    commands: Sender<Command>,
    options: LiveOptions,
    worker: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    audio: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl LiveSession {
    /// This clock starts on a real voiced request, never on capture or silence.
    pub fn request_age(&self) -> Option<Duration> {
        self.shared.state().request.map(|at| at.elapsed())
    }

    /// Starts listening to `frames` (the receiving end of the capture's sender).
    pub fn start(
        frames: Receiver<AudioFrame>,
        source: AudioSource,
        transcriber: Arc<dyn Transcribe>,
    ) -> (Self, mpsc::UnboundedReceiver<LiveEvent>) {
        Self::start_with(frames, source, transcriber, LiveOptions::default())
    }

    pub fn start_with(
        frames: Receiver<AudioFrame>,
        source: AudioSource,
        transcriber: Arc<dyn Transcribe>,
        options: LiveOptions,
    ) -> (Self, mpsc::UnboundedReceiver<LiveEvent>) {
        let (events, event_receiver) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared { meter: AudioMeter::default(), state: Mutex::new(State::default()), cancel: CancellationToken::new(), events });
        let (commands, command_receiver) = std::sync::mpsc::channel();
        let (jobs, job_receiver) = mpsc::unbounded_channel();
        let worker = tokio::spawn(run_worker(job_receiver, shared.clone(), transcriber));
        let pump = AudioPump {
            frames,
            commands: command_receiver,
            jobs,
            shared: shared.clone(),
            mixer: Mixer::new(source),
            chunker: Chunker::new(),
            index: 0,
            cursor: 0,
            source,
            last_activity: None,
            options: options.clone(),
        };
        let audio = std::thread::Builder::new()
            .name("live-transcription-audio".into())
            .spawn(move || pump.run())
            .expect("spawn the live audio thread");
        let session = Self {
            shared,
            commands,
            options,
            worker: tokio::sync::Mutex::new(Some(worker)),
            audio: Mutex::new(Some(audio)),
        };
        (session, event_receiver)
    }

    /// Preserve transcript, pending chunks and timestamps across a source change.
    pub fn set_source(&self, source: AudioSource, monitor_activity: bool) {
        let _ = self.commands.send(Command::Source(source, monitor_activity));
    }

    /// Latest mixed level in 0..=1. Loopback devices can stop sending frames in silence.
    pub fn audio_level(&self) -> f32 {
        self.shared.meter.level()
    }

    /// Listening and not stopped.
    pub fn active(&self) -> bool {
        !self.shared.state().stopping
    }

    /// The transcript so far, trimmed.
    pub fn has_passages(&self)->bool{!self.shared.state().turns.is_empty()}
    pub fn passages(&self,from:usize)->Vec<Turn>{
        self.shared.state().turns.get(from..).unwrap_or_default().to_vec()
    }

    pub fn transcript(&self) -> String {
        js::trim(&self.shared.state().transcript).to_string()
    }

    /// Cuts the current chunk now and resolves with the whole transcript once that
    /// chunk's text is in. Fails with the chunk's error if it fails, and stops the
    /// session if the audio thread does not cut within the flush timeout.
    pub async fn flush_and_transcript(&self) -> Result<String, String> {
        if !self.active() {
            return Err(NOT_LISTENING_MESSAGE.into());
        }
        let (flushed, flushed_receiver) = oneshot::channel();
        let (done, done_receiver) = oneshot::channel();
        if self.commands.send(Command::Flush { flushed, done }).is_err() {
            return Err(self.shared.halt_message());
        }
        // Like the original, the timer covers the cut, not the transcription.
        match tokio::time::timeout(self.options.flush_timeout, flushed_receiver).await {
            Err(_) => {
                self.stop().await;
                return Err(FLUSH_TIMEOUT_MESSAGE.into());
            }
            Ok(Err(_)) => return Err(self.shared.halt_message()),
            Ok(Ok(())) => {}
        }
        match done_receiver.await {
            Ok(Ok(())) => Ok(self.transcript()),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(self.shared.halt_message()),
        }
    }

    /// Stops listening: pending flushes fail with "Stopped.", the transcription in
    /// flight is cancelled, and this resolves once the worker has finished.
    pub async fn stop(&self) {
        self.shared.state().stopping = true;
        self.shared.cancel.cancel();
        let mut worker = self.worker.lock().await;
        if let Some(handle) = worker.take() {
            let _ = handle.await;
        }
        let audio = self.audio.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
        if let Some(audio) = audio {
            let _ = tokio::task::spawn_blocking(move || audio.join()).await;
        }
    }
}

impl Drop for LiveSession {
    fn drop(&mut self) {
        self.shared.state().stopping = true;
        self.shared.cancel.cancel();
    }
}

async fn run_worker(mut jobs: mpsc::UnboundedReceiver<Job>, shared: Arc<Shared>, transcriber: Arc<dyn Transcribe>) {
    let ready = tokio::select! {
        biased;
        _ = shared.cancel.cancelled() => return,
        ready = transcriber.prepare(shared.cancel.child_token()) => ready,
    };
    if let Err(error) = ready {
        shared.fail(error);
        return;
    }
    while let Some(job) = jobs.recv().await {
        let result = shared.process(&job, transcriber.as_ref()).await;
        if let Some(done) = job.done {
            let _ = done.send(result);
        }
    }
}

struct AudioPump {
    frames: Receiver<AudioFrame>,
    commands: Receiver<Command>,
    jobs: mpsc::UnboundedSender<Job>,
    shared: Arc<Shared>,
    mixer: Mixer,
    chunker: Chunker,
    index: usize,
    cursor: u64,
    source: AudioSource,
    last_activity: Option<Instant>,
    options: LiveOptions,
}

impl AudioPump {
    fn run(mut self) {
        let mut last_frame = Instant::now();
        loop {
            if self.shared.cancel.is_cancelled() {
                return;
            }
            match self.commands.try_recv() {
                Ok(Command::Source(source, monitor_activity)) => {
                    // Finish the old route before labeling any new samples.
                    if source != self.source { self.cut(None); }
                    self.source = source;
                    self.mixer.set_source(source);
                    self.options.monitor_activity = monitor_activity;
                    self.last_activity = None;
                }
                Ok(Command::Flush { flushed, done }) => {
                    #[cfg(test)]
                    if self.options.stall_flush {
                        std::mem::forget((flushed, done));
                        continue;
                    }
                    self.cut(Some(done));
                    let _ = flushed.send(());
                    continue;
                }
                Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => {}
            }
            match self.frames.recv_timeout(self.options.poll_interval) {
                Ok(frame) => {
                    self.add(&frame);
                    last_frame = Instant::now();
                }
                Err(RecvTimeoutError::Timeout) => {
                    let pending = self.mixer.pending() + self.chunker.pending();
                    if pending > 0 && last_frame.elapsed() >= self.options.idle_cut {
                        self.cut(None);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.shared.fail(CAPTURE_ENDED_MESSAGE.into());
                    return;
                }
            }
        }
    }

    fn add(&mut self, frame: &AudioFrame) {
        self.report_activity(frame);
        self.mixer.push(frame);
        let ready = self.mixer.take_ready();
        self.shared.meter.feed(&ready);
        self.align(ready.len());
        for chunk in self.chunker.push(&ready) {
            self.enqueue(chunk, None);
        }
    }

    fn report_activity(&mut self, frame: &AudioFrame) {
        if !self.options.monitor_activity
            || self.source != AudioSource::System
            || frame.device != commit_bird_core::CaptureDevice::System
            || self.last_activity.is_some_and(|at| at.elapsed() < ACTIVITY_INTERVAL)
            || !audible(&frame.samples)
        {
            return;
        }
        self.last_activity = Some(Instant::now());
        let _ = self.shared.events.send(LiveEvent::Activity);
    }

    /// Cuts with everything received so far, including frames still queued. A flush
    /// (`done` set) always queues its chunk, even an empty one, so its waiter resolves.
    /// The timeline is not padded: a gap before the next frame is zero-filled then.
    fn cut(&mut self, done: Option<oneshot::Sender<Result<(), String>>>) {
        while let Ok(frame) = self.frames.try_recv() {
            self.mixer.push(&frame);
        }
        let rest = self.mixer.take_all();
        self.align(rest.len());
        for chunk in self.chunker.push(&rest) {
            self.enqueue(chunk, None);
        }
        let last = self.chunker.flush();
        if done.is_some() || !last.is_empty() {
            self.enqueue(last, done);
        }
    }

    // Never date a passage by provider response time. The mixer shortens
    // long silent gaps, so realign to the device timeline after every drain.
    fn align(&mut self,drained:usize) {
        if self.chunker.pending()==0 && drained!=0 {
            self.cursor=self.mixer.drained_position().saturating_sub(drained as u64);
        }
    }
    fn enqueue(&mut self, samples: Vec<i16>, done: Option<oneshot::Sender<Result<(), String>>>) {
        self.index += 1;
        let start=self.cursor;
        self.cursor+=samples.len() as u64;
        let millis=|n:u64| n.saturating_mul(1000)/u64::from(TARGET_RATE);
        let passage=Turn::new(commit_bird_core::workbench::new_id(),String::new(),Some((millis(start),millis(self.cursor))),self.source.into());
        let job = Job { index: self.index, samples, done,passage };
        if let Err(mpsc::error::SendError(job)) = self.jobs.send(job)
            && let Some(done) = job.done
        {
            let _ = done.send(Err(self.shared.halt_message()));
        }
    }
}
