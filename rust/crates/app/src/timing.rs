//! A stopwatch for `e2e/hidden_desktop_speed.py`. It runs only in an automated run
//! (`COMMIT_BIRD_AUTOMATION`) and measures what a person in a meeting waits for, inside the app,
//! because the state file of the automation is written only every 100 ms.
//!
//! - `time overlay`: from an action to the overlay painted with its result;
//! - `time answer <question>`: from the question to the overlay painted with the first text;
//! - `time segment`: from the last sample of a spoken segment to its words in the transcript;
//! - `time stops on` to `time stops off`: how long the window did not get to anything new.
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use commit_bird_core::{AudioFrame, CaptureDevice};
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::Status;

#[derive(Clone, Copy, PartialEq)]
enum Until {
    /// The next time the overlay is painted.
    Painted,
    /// The overlay has text of an answer; then the next time it is painted.
    Answer,
    /// The transcript is longer than it was.
    Transcript(usize),
}

struct Watch {
    name: &'static str,
    from: Instant,
    until: Until,
}

struct Timing {
    /// Looks every few milliseconds if the main thread still answers.
    stops: bool,
    watch: Option<Watch>,
    /// Milliseconds, in the order they were measured.
    times: BTreeMap<&'static str, Vec<f64>>,
    /// The way into the meeting that is listening, with the time its audio started.
    audio: Option<(Sender<AudioFrame>, Instant)>,
    /// How much of that time already has sound of ours.
    spoken: Duration,
}

static TIMING: Mutex<Timing> = Mutex::new(Timing { stops: false, watch: None, times: BTreeMap::new(), audio: None, spoken: Duration::ZERO });

const RATE: u32 = 16_000;
/// The length at which the live transcription cuts (`Chunker::MAX_SECONDS`).
const SEGMENT: Duration = Duration::from_secs(10);

pub fn start(store: &Entity<Store>, cx: &mut App) {
    cx.observe(store, |store, cx| {
        let state = &store.read(cx).state;
        let Ok(mut timing) = TIMING.lock() else { return };
        match timing.watch.as_mut().map(|watch| watch.until) {
            Some(Until::Answer) if state.overlay.status == Status::Answer && !state.overlay.text.is_empty() => {
                if let Some(watch) = timing.watch.as_mut() {
                    watch.until = Until::Painted;
                }
            }
            Some(Until::Transcript(length)) if state.transcript.len() > length => timing.stop(),
            _ => {}
        }
    })
    .detach();
}

impl Timing {
    fn stop(&mut self) {
        if let Some(watch) = self.watch.take() {
            self.times.entry(watch.name).or_default().push(watch.from.elapsed().as_secs_f64() * 1000.);
        }
    }
}

/// The overlay was painted.
pub fn overlay_painted() {
    if let Ok(mut timing) = TIMING.lock()
        && timing.watch.as_ref().is_some_and(|watch| watch.until == Until::Painted)
    {
        timing.stop();
    }
}

/// A meeting starts to listen. An automated run keeps a way to speak into it.
pub fn listening(audio: &Sender<AudioFrame>) {
    if std::env::var_os("COMMIT_BIRD_AUTOMATION").is_some()
        && let Ok(mut timing) = TIMING.lock()
    {
        timing.audio = Some((audio.clone(), Instant::now()));
        timing.spoken = Duration::ZERO;
    }
}

pub fn command(what: &str, store: &Entity<Store>, cx: &mut App) {
    let (what, text) = what.split_once(' ').unwrap_or((what, ""));
    let begin = |name, until| {
        if let Ok(mut timing) = TIMING.lock() {
            timing.watch = Some(Watch { name, from: Instant::now(), until });
        }
    };
    match what {
        "overlay" => {
            let on = !store.read(cx).state.use_screen_context;
            begin("overlay", Until::Painted);
            Store::dispatch(store, Action::SetScreenContext(on), cx);
        }
        "answer" => {
            begin("answer", Until::Answer);
            Store::dispatch(store, Action::Chat { question: text.into(), screen: false, smart: false }, cx);
        }
        "segment" | "phrase" => {
            if !store.read(cx).state.listening { return; }
            let length = store.read(cx).state.transcript.len();
            let Ok(mut timing) = TIMING.lock() else { return };
            let Some((audio, since)) = timing.audio.clone() else { return };
            let at = since.elapsed().max(timing.spoken);
            // Leave room on both sides of the chunk boundary when testing
            // faults. A full segment can also produce a short trailing request.
            let duration = if what == "phrase" { Duration::from_secs(1) } else { SEGMENT };
            timing.spoken = at + duration;
            let _ = audio.send(AudioFrame { device: CaptureDevice::System, sample_rate: RATE, channels: 1, samples: tone(duration), at });
            timing.watch = Some(Watch { name: "segment", from: Instant::now(), until: Until::Transcript(length) });
        }
        "stops" => {
            let on = text == "on";
            let Ok(mut timing) = TIMING.lock() else { return };
            if !std::mem::replace(&mut timing.stops, on) && on {
                cx.spawn(async |cx| {
                    let mut last = Instant::now();
                    loop {
                        cx.background_executor().timer(Duration::from_millis(1)).await;
                        let Ok(mut timing) = TIMING.lock() else { return };
                        let gap = last.elapsed().as_secs_f64() * 1000.;
                        timing.times.entry("stops").or_default().push(gap);
                        if !timing.stops {
                            return;
                        }
                        last = Instant::now();
                    }
                })
                .detach();
            }
        }
        "clear" => {
            if let Ok(mut timing) = TIMING.lock() {
                timing.watch = None;
                timing.times.clear();
            }
        }
        _ => {}
    }
}

/// Ten seconds of sound that end in a short silence, where the transcription cuts.
fn tone(duration: Duration) -> Vec<f32> {
    let all = duration.as_secs() as usize * RATE as usize;
    let silence = RATE as usize / 20;
    (0..all).map(|n| if n + silence < all { 0.3 * (n as f32 * 0.173).sin() } else { 0. }).collect()
}

/// The measurements, and whether one is still running.
pub fn state() -> serde_json::Value {
    TIMING.lock().map(|timing| serde_json::json!({ "running": timing.watch.is_some(), "ms": timing.times })).unwrap_or_default()
}
