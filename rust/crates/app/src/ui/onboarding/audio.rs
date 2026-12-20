//! A short, local-only audio check. The worker owns the stream. Dropping
//! the check cancels it even when the window closes mid-test.
use super::*;
use copilot_ai::{audio::Mixer, live::AudioMeter};
use copilot_core::{AudioFrame, AudioSource};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(12);

pub(super) struct Check {
    cancel: Arc<AtomicBool>,
    pub wave: Entity<crate::ui::home::Waveform>,
}

impl Drop for Check {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

fn measure(source: AudioSource, frames: mpsc::Receiver<AudioFrame>, meter: &AudioMeter, cancel: &AtomicBool, heard: &AtomicBool) {
    let mut mixer = Mixer::new(source);
    let start = Instant::now();
    let mut audible = 0;
    while !cancel.load(Ordering::Acquire) && start.elapsed() < LIMIT {
        match frames.recv_timeout(Duration::from_millis(30)) {
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(frame) => {
                mixer.push(&frame);
                let pcm = mixer.take_ready();
                if meter.feed(&pcm) > 0.08 {
                    audible += pcm.len();
                    if audible >= copilot_ai::audio::TARGET_RATE as usize / 10 {
                        heard.store(true, Ordering::Release);
                    }
                }
            }
        }
    }
}

pub(super) fn start(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let source = v.onboarding.source;
    let cancel = Arc::new(AtomicBool::new(false));
    let heard = Arc::new(AtomicBool::new(false));
    let meter = Arc::new(AudioMeter::default());
    let wave = cx.new(|_| crate::ui::home::Waveform::for_test(v.store.clone(), meter.clone()));
    let o = &mut v.onboarding;
    o.check = Some(Check { cancel: cancel.clone(), wave });
    o.error.clear();
    o.signal = false;
    let (send, finish) = mpsc::channel();
    let signal = heard.clone();
    let stop = cancel.clone();
    let worker = std::thread::Builder::new().name("setup-audio".into()).spawn(move || {
        let (tx, rx) = mpsc::channel();
        if stop.load(Ordering::Acquire) { return; }
        let result = copilot_platform::audio::start_capture(source, tx).and_then(|mut capture| {
            measure(source, rx, &meter, &stop, &signal);
            capture.stop();
            if let Some(error) = capture.error() { return Err(error); }
            Ok(signal.load(Ordering::Acquire))
        });
        let _ = send.send(result);
    });
    if let Err(e) = worker {
        o.check = None;
        o.error = e.to_string();
        return;
    }
    cx.spawn(async move |this, cx| {
        let mut reported = false;
        let result = loop {
            cx.background_executor().timer(Duration::from_millis(80)).await;
            match finish.try_recv() {
                Ok(result) => break result,
                Err(mpsc::TryRecvError::Disconnected) => break Err("The audio check stopped unexpectedly.".to_string()),
                Err(mpsc::TryRecvError::Empty) => {}
            }
            if cancel.load(Ordering::Acquire) { return; }
            if !reported && heard.load(Ordering::Acquire) {
                reported = true;
                let _ = this.update(cx, |v, cx| {
                    v.onboarding.signal = true;
                    cx.notify();
                });
            }
        };
        if cancel.load(Ordering::Acquire) { return; }
        let _ = this.update(cx, |v, cx| {
            let o = &mut v.onboarding;
            o.check = None;
            o.signal = matches!(result, Ok(true));
            o.error = match result {
                Ok(true) => String::new(),
                Ok(false) => "No sound detected. Play audio or speak into the selected input, then try again.".into(),
                Err(error) => error,
            };
            cx.notify();
        });
    }).detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use copilot_core::CaptureDevice;
    use core::prelude::v1::test;

    #[test]
    fn local_check_tracks_actual_samples_and_ignores_silence() {
        use CaptureDevice::{Microphone, System};
        for (source, devices) in [
            (AudioSource::System, &[System][..]),
            (AudioSource::Microphone, &[Microphone][..]),
            (AudioSource::Both, &[System, Microphone][..]),
        ] {
            let meter = AudioMeter::default();
            let mut last = 0.;
            for amplitude in [0., 0.04, 0.24, 0.] {
                let (tx, rx) = mpsc::channel();
                let signal = AtomicBool::new(false);
                for n in 0..20 {
                    for &device in devices {
                        // In dual capture, test that a silent loopback still lets speech through.
                        let gain = if source == AudioSource::Both && device == System { 0. } else { amplitude };
                        let samples = (0..480).map(|i| gain * (i as f32 * 0.1).sin()).collect();
                        tx.send(AudioFrame { device, sample_rate: 48000, channels: 1, samples, at: Duration::from_millis(n * 10) }).unwrap();
                    }
                }
                drop(tx);
                measure(source, rx, &meter, &AtomicBool::new(false), &signal);
                assert_eq!(signal.load(Ordering::Acquire), amplitude > 0.);
                let level = meter.level();
                if amplitude == 0. { assert_eq!(level, 0.); } else { assert!(level > last); }
                last = level;
            }
        }
    }
}
