//! A meter belongs to one open endpoint. Observe its interleaved samples before
//! downmixing so a loud loopback (or phase cancellation) cannot hide a quiet mic.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use commit_bird_core::AudioFrame;

#[derive(Clone, Copy, Debug, Default)]
pub struct Reading {
    pub level: f32,
    pub receiving: bool,
    pub heard: bool,
    pub disconnected: bool,
    pub stalled: bool,
    pub age: Duration,
}

struct Signal {
    opened: Instant,
    last: Option<Instant>,
    last_sound: Option<Instant>,
    audible: Duration,
    level: f32,
    disconnected: bool,
}

#[derive(Clone)]
pub struct InputMeter(Arc<Mutex<Signal>>);

impl Default for InputMeter {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Signal {
            opened: Instant::now(),
            last: None,
            last_sound: None,
            audible: Duration::ZERO,
            level: 0.,
            disconnected: false,
        })))
    }
}

impl InputMeter {
    pub(super) fn observe(&self, frame: &AudioFrame) {
        if frame.samples.is_empty() || frame.channels == 0 || frame.sample_rate == 0 {
            return;
        }
        let len = frame.samples.len();
        let energy = frame.samples.iter().map(|x| if x.is_finite() { x * x } else { 0. }).sum::<f32>();
        // Same -54 dBFS floor and -12 dBFS ceiling as the mixed Commit Bird.
        let level = ((10. * (energy / len as f32).log10() + 54.) / 42.).clamp(0., 1.);
        // A display reader must never stall the device callback.
        if let Ok(mut s) = self.0.try_lock() {
            let now = Instant::now();
            s.last = Some(now);
            s.level = level;
            if level > 0.08 {
                s.last_sound = Some(now);
                s.audible += Duration::from_secs_f64(len as f64 / frame.channels as f64 / frame.sample_rate as f64);
            }
        }
    }

    pub(super) fn disconnect(&self) {
        if let Ok(mut s) = self.0.lock() {
            s.disconnected = true;
        }
    }

    pub fn read(&self) -> Reading {
        self.at(Instant::now())
    }

    fn at(&self, now: Instant) -> Reading {
        let s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let elapsed = now.saturating_duration_since(s.last.unwrap_or(s.opened));
        Reading {
            level: if !s.disconnected && elapsed < Duration::from_millis(100) { s.level } else { 0. },
            receiving: !s.disconnected && s.last_sound.is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(700)),
            heard: s.audible >= Duration::from_millis(100),
            disconnected: s.disconnected,
            stalled: elapsed >= Duration::from_secs(3),
            age: now.saturating_duration_since(s.opened),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use commit_bird_core::CaptureDevice::{Microphone, System};

    #[test]
    fn separate_endpoints_track_quiet_loud_silence_and_disconnect() {
        let mic = InputMeter::default();
        let system = InputMeter::default();
        let feed = |m: &InputMeter, device, a: f32, channels| {
            let samples = (0..4800 * channels as usize).map(|i| if i % 2 == 0 { a } else { -a }).collect();
            m.observe(&AudioFrame { samples, device, channels, sample_rate: 48000, at: Duration::ZERO });
        };
        feed(&mic, Microphone, 0., 1);
        feed(&system, System, 0.18, 2);
        assert_eq!(mic.read().level, 0.);
        assert!(!mic.read().heard && system.read().heard);
        feed(&mic, Microphone, 0.012, 1);
        assert!(mic.read().level > 0. && mic.read().level < system.read().level);
        feed(&system, System, 0., 2);
        assert!(mic.read().level > 0. && system.read().level == 0.);
        feed(&system, System, 0.05, 2);
        system.disconnect();
        assert!(system.read().disconnected && system.read().level == 0.);
        assert!(!mic.read().disconnected && mic.read().level > 0.);
        let later = Instant::now() + Duration::from_secs(4);
        assert!(mic.at(later).stalled && mic.at(later).heard && !mic.at(later).receiving);
        assert_eq!(mic.at(later).level, 0.);
    }
}
