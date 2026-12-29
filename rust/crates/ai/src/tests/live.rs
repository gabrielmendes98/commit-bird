//! The live session: ordering, prompts, flush, failures and stop (the rotating path of
//! `src/live-session.ts`, and the live parts of `tests/transcription.test.cjs`).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use commit_bird_core::types::{AudioFrame, AudioSource, CaptureDevice};
use futures_util::future::BoxFuture;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_util::sync::CancellationToken;

use crate::live::*;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Call {
    file_name: String,
    samples: usize,
    prompt: Option<String>,
}

#[derive(Clone)]
enum Step {
    Text(&'static str, u64),
    EchoPrompt,
    Fail(&'static str),
    Hang,
}

struct FakeStt {
    script: Vec<Step>,
    calls: Mutex<Vec<Call>>,
    in_flight: AtomicUsize,
    max_in_flight: AtomicUsize,
}

impl FakeStt {
    fn new(script: Vec<Step>) -> Arc<Self> {
        Arc::new(Self { script, calls: Mutex::new(Vec::new()), in_flight: AtomicUsize::new(0), max_in_flight: AtomicUsize::new(0) })
    }
    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

impl Transcribe for FakeStt {
    fn transcribe<'a>(
        &'a self,
        wav: Vec<u8>,
        file_name: &'a str,
        prompt: Option<&'a str>,
        _cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let index = {
                let mut calls = self.calls.lock().unwrap();
                calls.push(Call { file_name: file_name.into(), samples: (wav.len() - 44) / 2, prompt: prompt.map(str::to_string) });
                calls.len() - 1
            };
            let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_in_flight.fetch_max(now, Ordering::SeqCst);
            let step = self.script.get(index).cloned().unwrap_or(Step::Text("more", 0));
            let result = match step {
                Step::Text(text, delay) => {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    Ok(text.to_string())
                }
                Step::EchoPrompt => Ok(prompt.unwrap_or_default().to_string()),
                Step::Fail(error) => Err(error.to_string()),
                Step::Hang => std::future::pending().await,
            };
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            result
        })
    }
}

const RATE: usize = 16_000;

/// 10 ms loopback blocks (48 kHz stereo) of a 220 Hz tone, or of silence.
fn send(frames: &Sender<AudioFrame>, from_ms: u64, to_ms: u64, amplitude: f64) {
    for at in (from_ms..to_ms).step_by(10) {
        let samples = (0..480)
            .flat_map(|i| {
                let t = at as f64 / 1000.0 + f64::from(i) / 48_000.0;
                let value = (amplitude * (2.0 * std::f64::consts::PI * 220.0 * t).sin()) as f32;
                [value, value]
            })
            .collect();
        let frame = AudioFrame {
            device: CaptureDevice::System,
            sample_rate: 48_000,
            channels: 2,
            samples,
            at: Duration::from_millis(at),
        };
        frames.send(frame).unwrap();
    }
}

fn options() -> LiveOptions {
    LiveOptions { poll_interval: Duration::from_millis(5), ..LiveOptions::default() }
}

fn start(stt: &Arc<FakeStt>, options: LiveOptions) -> (LiveSession, UnboundedReceiver<LiveEvent>, Sender<AudioFrame>) {
    let (frames, receiver) = std::sync::mpsc::channel();
    let (session, events) = LiveSession::start_with(receiver, AudioSource::System, stt.clone(), options);
    (session, events, frames)
}

fn drain(events: &mut UnboundedReceiver<LiveEvent>) -> Vec<LiveEvent> {
    let mut out = Vec::new();
    while let Ok(event) = events.try_recv() {
        out.push(event);
    }
    out
}

#[tokio::test]
async fn mixed_volume_tracks_sound_and_expires_without_frames() {
    let (session, _events, frames) = start(&FakeStt::new(vec![]), options());
    assert_eq!(session.audio_level(), 0.);
    send(&frames, 0, 100, 0.02);
    let quiet = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let level = session.audio_level();
            if level > 0. { break level; }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }).await.unwrap();
    send(&frames, 100, 200, 0.6);
    tokio::time::timeout(Duration::from_secs(2), async {
        while session.audio_level() <= quiet + 0.2 {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(session.audio_level(), 0.);
    session.stop().await;
}

#[tokio::test]
async fn transcribes_chunks_one_at_a_time_in_recording_order() {
    // The first chunk is slow, so a concurrent implementation would finish out of order.
    let stt = FakeStt::new(vec![Step::Text("chunk 1", 200), Step::Text("chunk 2", 0), Step::Text(" chunk 3 ", 50)]);
    let (session, mut events, frames) = start(&stt, options());
    send(&frames, 0, 25_000, 0.3);
    assert_eq!(session.flush_and_transcript().await.unwrap(), "chunk 1 chunk 2 chunk 3");
    let calls = stt.calls();
    assert_eq!(calls.iter().map(|c| c.file_name.as_str()).collect::<Vec<_>>(), ["0001.wav", "0002.wav", "0003.wav"]);
    assert_eq!(calls.iter().map(|c| c.samples).collect::<Vec<_>>(), [10 * RATE, 10 * RATE, 5 * RATE]);
    assert!(calls.iter().all(|call| call.prompt.is_none()));
    assert_eq!(stt.max_in_flight.load(Ordering::SeqCst), 1);
    assert_eq!(
        drain(&mut events),
        [
            LiveEvent::Transcript("chunk 1".into()),
            LiveEvent::Transcript("chunk 1 chunk 2".into()),
            LiveEvent::Transcript("chunk 1 chunk 2 chunk 3".into()),
        ]
    );
    assert_eq!(session.transcript(), "chunk 1 chunk 2 chunk 3");
    session.stop().await;
    assert!(!session.active());
}

#[tokio::test]
async fn flush_cuts_now_and_waits_for_that_chunks_text() {
    let stt = FakeStt::new(vec![Step::Text("Hello there", 150), Step::Text("again", 0)]);
    let (session, _events, frames) = start(&stt, options());
    send(&frames, 0, 3_000, 0.3);
    assert_eq!(session.flush_and_transcript().await.unwrap(), "Hello there");
    assert_eq!(stt.calls()[0].samples, 3 * RATE, "everything received before the flush is in the chunk");
    send(&frames, 3_000, 4_000, 0.3);
    assert_eq!(session.flush_and_transcript().await.unwrap(), "Hello there again");
    assert_eq!(stt.calls()[1].samples, RATE);
    assert_eq!(stt.calls()[1].prompt, None);
    session.stop().await;
}

#[tokio::test]
async fn a_pause_in_loopback_audio_cuts_without_a_flush() {
    let stt = FakeStt::new(vec![Step::Text("before the pause", 0), Step::Text("after", 0)]);
    let options = LiveOptions { idle_cut: Duration::from_millis(200), ..options() };
    let (session, mut events, frames) = start(&stt, options);
    // Loopback delivers nothing while nothing plays.
    send(&frames, 0, 3_000, 0.3);
    let event = tokio::time::timeout(Duration::from_secs(3), events.recv()).await.unwrap();
    assert_eq!(event, Some(LiveEvent::Transcript("before the pause".into())));
    assert_eq!(stt.calls()[0].samples, 3 * RATE);
    // Audio resumes at 10 s: the 7 s gap is zero-filled once, on the timeline.
    send(&frames, 10_000, 11_000, 0.3);
    assert_eq!(session.flush_and_transcript().await.unwrap(), "before the pause after");
    assert_eq!(stt.calls()[1].samples, 8 * RATE);
    assert_eq!(stt.calls()[1].prompt, None);
    session.stop().await;
}

#[tokio::test]
async fn silent_chunks_and_empty_flushes_are_skipped() {
    let stt = FakeStt::new(Vec::new());
    let (session, mut events, frames) = start(&stt, options());
    assert_eq!(session.flush_and_transcript().await.unwrap(), "", "nothing buffered still resolves");
    send(&frames, 0, 12_000, 0.0);
    assert_eq!(session.flush_and_transcript().await.unwrap(), "");
    // 0.1 s of speech is shorter than 0.12 s and is skipped too.
    send(&frames, 12_000, 12_100, 0.3);
    assert_eq!(session.flush_and_transcript().await.unwrap(), "");
    assert!(stt.calls().is_empty());
    assert!(drain(&mut events).is_empty());
    session.stop().await;
}

#[tokio::test]
async fn a_failed_chunk_stops_the_session_and_reports_the_error() {
    let stt = FakeStt::new(vec![Step::Fail("STT failed (500): boom")]);
    let (session, mut events, frames) = start(&stt, options());
    send(&frames, 0, 2_000, 0.3);
    assert_eq!(session.flush_and_transcript().await.unwrap_err(), "STT failed (500): boom");
    assert!(!session.active());
    assert_eq!(drain(&mut events), [LiveEvent::Error("STT failed (500): boom".into())]);
    assert_eq!(session.flush_and_transcript().await.unwrap_err(), NOT_LISTENING_MESSAGE);
}

#[tokio::test]
async fn a_failed_earlier_chunk_fails_the_pending_flush() {
    let stt = FakeStt::new(vec![Step::Fail("STT failed (429): slow down"), Step::Text("never", 0)]);
    let (session, mut events, frames) = start(&stt, options());
    send(&frames, 0, 13_000, 0.3);
    assert_eq!(session.flush_and_transcript().await.unwrap_err(), "STT failed (429): slow down");
    assert_eq!(stt.calls().len(), 1, "later chunks are not transcribed");
    assert_eq!(drain(&mut events), [LiveEvent::Error("STT failed (429): slow down".into())]);
}

#[tokio::test]
async fn flush_timeout_stops_the_session() {
    let stt = FakeStt::new(Vec::new());
    let options = LiveOptions { flush_timeout: Duration::from_millis(200), stall_flush: true, ..options() };
    let (session, _events, frames) = start(&stt, options);
    send(&frames, 0, 1_000, 0.3);
    assert_eq!(session.flush_and_transcript().await.unwrap_err(), FLUSH_TIMEOUT_MESSAGE);
    assert!(!session.active());
    assert_eq!(session.flush_and_transcript().await.unwrap_err(), NOT_LISTENING_MESSAGE);
}

#[tokio::test]
async fn stop_cancels_the_transcription_in_flight() {
    let stt = FakeStt::new(vec![Step::Hang]);
    let (session, mut events, frames) = start(&stt, options());
    let session = Arc::new(session);
    send(&frames, 0, 2_000, 0.3);
    let flushing = {
        let session = session.clone();
        tokio::spawn(async move { session.flush_and_transcript().await })
    };
    while stt.calls().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::timeout(Duration::from_secs(2), session.stop()).await.expect("stop resolves promptly");
    assert_eq!(flushing.await.unwrap().unwrap_err(), STOPPED_MESSAGE);
    assert_eq!(session.flush_and_transcript().await.unwrap_err(), NOT_LISTENING_MESSAGE);
    assert!(drain(&mut events).is_empty(), "a requested stop is not an error");
    session.stop().await;
}

#[tokio::test]
async fn capture_ending_while_listening_is_reported() {
    let stt = FakeStt::new(Vec::new());
    let (session, mut events, frames) = start(&stt, options());
    drop(frames);
    let event = tokio::time::timeout(Duration::from_secs(2), events.recv()).await.unwrap();
    assert_eq!(event, Some(LiveEvent::Error(CAPTURE_ENDED_MESSAGE.into())));
    assert!(!session.active());
}

#[tokio::test]
async fn a_new_session_starts_with_an_empty_transcript() {
    let stt = FakeStt::new(vec![Step::Text("First session", 0), Step::Text("Second session", 0)]);
    let (first, _events, frames) = start(&stt, options());
    send(&frames, 0, 1_000, 0.3);
    assert_eq!(first.flush_and_transcript().await.unwrap(), "First session");
    first.stop().await;
    assert_eq!(first.transcript(), "First session", "the transcript survives stop");
    let (second, mut events, frames) = start(&stt, options());
    assert_eq!(second.transcript(), "");
    send(&frames, 0, 1_000, 0.3);
    assert_eq!(second.flush_and_transcript().await.unwrap(), "Second session");
    assert_eq!(stt.calls()[1].prompt, None);
    assert_eq!(drain(&mut events), [LiveEvent::Transcript("Second session".into())]);
    second.stop().await;
}

#[tokio::test]
async fn quiet_clips_cannot_echo_prior_speech_and_spoken_repetitions_survive() {
    // Some providers return the prompt verbatim for background noise.
    let stt = FakeStt::new(vec![
        Step::Text("Tudo bem?", 0),
        Step::Text("Está transcrevendo em tempo real?", 0),
        Step::EchoPrompt,
        Step::EchoPrompt,
        Step::EchoPrompt,
        Step::Text("Sim.", 0),
        Step::Text("Sim.", 0),
    ]);
    let (session, mut events, frames) = start(&stt, options());
    for i in 0..7 {
        send(&frames, i * 1_000, (i + 1) * 1_000, 0.3);
        session.flush_and_transcript().await.unwrap();
    }
    assert_eq!(stt.calls().len(), 7);
    let turns = session.passages(0);
    assert_eq!(
        turns.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(),
        ["Tudo bem?", "Está transcrevendo em tempo real?", "Sim.", "Sim."],
    );
    assert_eq!(turns[2].time, Some((5_000, 6_000)));
    assert_ne!(turns[2].id, turns[3].id);
    assert_eq!(session.transcript(), "Tudo bem? Está transcrevendo em tempo real? Sim. Sim.");
    assert_eq!(drain(&mut events).len(), turns.len());
    session.stop().await;
}

#[tokio::test]
async fn pending_age_is_limited_to_voiced_provider_work() {
    let stt = FakeStt::new(vec![Step::Text("final", 200)]);
    let (session, mut events, frames) = start(&stt, options());
    send(&frames, 0, 1_000, 0.);
    session.flush_and_transcript().await.unwrap();
    assert!(session.request_age().is_none());
    send(&frames, 1_000, 2_000, 0.4);
    let observe = async {
        tokio::time::timeout(Duration::from_secs(2), async {
            while session.request_age().is_none() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }).await.unwrap();
    };
    let (result, _) = tokio::join!(session.flush_and_transcript(), observe);
    assert_eq!(result.unwrap(), "final");
    assert!(session.request_age().is_none());
    assert_eq!(stt.calls().len(), 1);
    assert_eq!(drain(&mut events), [LiveEvent::Transcript("final".into())]);
    session.stop().await;
}

#[tokio::test]
async fn capture_offsets_do_not_include_response_delay_or_guess_at_speakers() {
    use commit_bird_core::review::Source;
    let stt = FakeStt::new(vec![Step::Text("echo", 90), Step::Text("echo", 1)]);
    let (session, _events, frames) = start(&stt, options());
    send(&frames, 0, 1000, 0.4);
    assert_eq!(session.flush_and_transcript().await.unwrap(), "echo");
    session.set_source(AudioSource::Both, false);
    // Frames and commands travel on different channels. Wait for the FIFO
    // command following Source before supplying frames for the new route.
    assert_eq!(session.flush_and_transcript().await.unwrap(), "echo");
    assert_eq!(stt.calls().len(), 1, "an empty cut must not transcribe anything");
    send(&frames, 1000, 2000, 0.4);
    assert_eq!(session.flush_and_transcript().await.unwrap(), "echo echo");
    let turns = session.passages(0);
    assert_eq!(turns.len(), 2);
    assert_ne!(turns[0].id, turns[1].id);
    assert_eq!(turns[0].source, Source::System);
    assert_eq!(turns[1].source, Source::Mixed);
    assert!(turns.iter().all(|t| t.voice.is_none() && t.person.is_none()));
    for (i, turn) in turns.iter().enumerate() {
        let (start, end) = turn.time.unwrap();
        assert!(start.abs_diff(i as u64 * 1000) <= 1 && end.abs_diff(i as u64 * 1000 + 1000) <= 1);
    }
    session.stop().await;
}
