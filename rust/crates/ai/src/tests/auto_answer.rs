use std::sync::Arc;
use std::time::Duration;

use commit_bird_core::types::{AudioFrame, AudioSource, CaptureDevice};
use futures_util::future::BoxFuture;
use tokio_util::sync::CancellationToken;

use crate::auto_answer::{QuietTurn, audible};
use crate::live::{LiveEvent, LiveOptions, LiveSession, Transcribe};

#[test]
fn renewed_activity_and_cancel_make_earlier_turns_stale() {
    let mut turn = QuietTurn::default();
    let first = turn.activity();
    assert!(turn.is_current(first));
    let second = turn.activity();
    assert!(!turn.is_current(first) && turn.is_current(second));
    turn.cancel();
    assert!(!turn.is_current(second));
}

#[test]
fn audible_uses_the_original_energy_threshold() {
    // Constant amplitudes around 180 / 32768; the original needs more than 180.
    let constant = |value: f32| vec![value / 32_768.0; 960];
    assert!(!audible(&constant(0.0)) && !audible(&constant(179.0)) && audible(&constant(181.0)));
    // Only every eighth sample counts.
    let mut skipped = vec![0.0; 960];
    skipped.iter_mut().enumerate().filter(|(i, _)| i % 8 != 0).for_each(|(_, s)| *s = 0.9);
    assert!(!audible(&skipped));
    assert!(!audible(&[]));
}

struct Silent;
impl Transcribe for Silent {
    fn transcribe<'a>(&'a self, _: Vec<u8>, _: &'a str, _: Option<&'a str>, _: CancellationToken) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async { Ok(String::new()) })
    }
}

async fn activity_events(source: AudioSource, device: CaptureDevice, monitor_activity: bool, amplitude: f32) -> usize {
    let (tx, rx) = std::sync::mpsc::channel();
    let options = LiveOptions { monitor_activity, ..LiveOptions::default() };
    let (session, mut events) = LiveSession::start_with(rx, source, Arc::new(Silent), options);
    for n in 0..5 {
        let frame = AudioFrame { device, sample_rate: 48_000, channels: 2, samples: vec![amplitude; 960], at: Duration::from_millis(10 * n) };
        tx.send(frame).unwrap();
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    session.stop().await;
    let mut count = 0;
    while let Ok(event) = events.try_recv() {
        count += usize::from(event == LiveEvent::Activity);
    }
    count
}

#[tokio::test]
async fn activity_is_reported_for_audible_system_audio_only_and_throttled() {
    let (system, mic) = (CaptureDevice::System, CaptureDevice::Microphone);
    // Five loud frames within 150 ms are one report.
    assert_eq!(activity_events(AudioSource::System, system, true, 0.2).await, 1);
    assert_eq!(activity_events(AudioSource::System, system, true, 0.001).await, 0);
    assert_eq!(activity_events(AudioSource::System, system, false, 0.2).await, 0);
    assert_eq!(activity_events(AudioSource::Both, system, true, 0.2).await, 0);
    assert_eq!(activity_events(AudioSource::Microphone, mic, true, 0.2).await, 0);
}
