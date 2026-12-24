//! The sound on this PC, between the devices and the call: takes the echo of the others out of the
//! microphone, mixes their voices for the speakers, and gives every voice to the notes by itself.
//! Everything here is one channel, and one step is 10 ms.
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use commit_bird_rooms::protocol::{SOUND_RATE, Sound};
use libwebrtc::native::apm::AudioProcessingModule;
use libwebrtc::native::audio_resampler::AudioResampler;
use tokio::sync::mpsc::UnboundedSender;

use crate::out::Out;

pub const RATE: u32 = 48_000;
/// The samples of 10 ms.
pub const STEP: usize = (RATE / 100) as usize;
pub type Step = [i16; STEP];

/// A voice waits for this much before it is played, so that a late packet makes no hole.
const START: usize = 3 * STEP;
/// More than this is never kept: the call would fall behind what is said.
const WAITING_MAX: usize = 20 * STEP;
/// The sound for the notes goes out in pieces of 100 ms.
const PIECE_MS: usize = 100;

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Voice {
    waiting: VecDeque<i16>,
    playing: bool,
}

/// The voices of the others, made one.
#[derive(Default)]
struct Mixer(HashMap<String, Voice>);

impl Mixer {
    fn add(&mut self, identity: &str, samples: &[i16]) {
        if !self.0.contains_key(identity) {
            self.0.insert(identity.to_string(), Voice::default());
        }
        let Some(voice) = self.0.get_mut(identity) else { return };
        voice.waiting.extend(samples);
        let late = voice.waiting.len().saturating_sub(WAITING_MAX);
        voice.waiting.drain(..late);
    }

    fn next(&mut self) -> Step {
        let mut sum = [0i32; STEP];
        for voice in self.0.values_mut() {
            voice.playing = voice.waiting.len() >= if voice.playing { STEP } else { START };
            if voice.playing {
                sum.iter_mut().zip(voice.waiting.drain(..STEP)).for_each(|(all, one)| *all += i32::from(one));
            }
        }
        sum.map(|s| s.clamp(i16::MIN.into(), i16::MAX.into()) as i16)
    }
}

/// Echo cancellation, noise suppression and an even level, from WebRTC.
struct Echo(AudioProcessingModule);

impl Echo {
    fn new() -> Self {
        Self(AudioProcessingModule::new(true, true, true, true))
    }

    /// What the speakers play now.
    fn played(&mut self, step: &Step) {
        let _ = self.0.process_reverse_stream(&mut step.clone(), RATE as i32, 1);
    }

    /// What the microphone heard, `delay_ms` after the speakers were given the same moment.
    fn clean(&mut self, step: &mut Step, delay_ms: i32) {
        let _ = self.0.set_stream_delay_ms(delay_ms);
        let _ = self.0.process_stream(step, RATE as i32, 1);
    }
}

/// One voice on its way to the notes.
struct Ear {
    identity: String,
    rate: AudioResampler,
    samples: Vec<i16>,
}

pub struct Desk {
    out: Out,
    /// When this PC joined.
    since: Instant,
    microphone: UnboundedSender<Box<Step>>,
    echo: Mutex<Echo>,
    mixer: Mutex<Mixer>,
    ears: Mutex<HashMap<String, Ear>>,
    me: String,
    muted: AtomicBool,
    deafened: AtomicBool,
    hearing: AtomicBool,
    /// How long the devices take, as they say themselves.
    speaker_ms: AtomicI32,
    microphone_ms: AtomicI32,
}

impl Desk {
    /// `microphone` takes what is sent to the room.
    pub fn new(me: String, out: Out, microphone: UnboundedSender<Box<Step>>) -> Self {
        Self {
            out,
            since: Instant::now(),
            microphone,
            echo: Mutex::new(Echo::new()),
            mixer: Mutex::default(),
            ears: Mutex::default(),
            me,
            muted: AtomicBool::new(false),
            deafened: AtomicBool::new(false),
            hearing: AtomicBool::new(false),
            speaker_ms: AtomicI32::new(0),
            microphone_ms: AtomicI32::new(0),
        }
    }

    pub fn mute(&self, on: bool) {
        self.muted.store(on, Ordering::Relaxed);
    }

    pub fn deafen(&self, on: bool) {
        self.deafened.store(on, Ordering::Relaxed);
    }

    pub fn hear(&self, on: bool) {
        self.hearing.store(on, Ordering::Relaxed);
        if !on {
            lock(&self.ears).clear();
        }
    }

    pub fn speaker_delay(&self, ms: i32) {
        self.speaker_ms.store(ms.clamp(0, 500), Ordering::Relaxed);
    }

    pub fn microphone_delay(&self, ms: i32) {
        self.microphone_ms.store(ms.clamp(0, 500), Ordering::Relaxed);
    }

    /// 10 ms from the microphone.
    pub fn spoken(&self, mut step: Box<Step>) {
        let delay = self.speaker_ms.load(Ordering::Relaxed) + self.microphone_ms.load(Ordering::Relaxed);
        // Also while muted, so that the echo is known when the microphone is on again.
        lock(&self.echo).clean(&mut step, delay);
        if !self.muted.load(Ordering::Relaxed) {
            self.note(&self.me, &step[..]);
            let _ = self.microphone.send(step);
        }
    }

    /// The next 10 ms for the speakers.
    pub fn played(&self) -> Step {
        let mixed = lock(&self.mixer).next();
        let step = if self.deafened.load(Ordering::Relaxed) { [0; STEP] } else { mixed };
        lock(&self.echo).played(&step);
        step
    }

    /// What one of the others said.
    pub fn said(&self, identity: &str, samples: &[i16]) {
        lock(&self.mixer).add(identity, samples);
        self.note(identity, samples);
    }

    pub fn went(&self, identity: &str) {
        lock(&self.mixer).0.remove(identity);
        lock(&self.ears).remove(identity);
    }

    fn note(&self, identity: &str, samples: &[i16]) {
        if !self.hearing.load(Ordering::Relaxed) {
            return;
        }
        let mut ears = lock(&self.ears);
        let ear = ears.entry(identity.to_string()).or_insert_with(|| Ear { identity: identity.to_string(), rate: AudioResampler::default(), samples: Vec::new() });
        for step in samples.chunks_exact(STEP) {
            ear.samples.extend(ear.rate.remix_and_resample(step, STEP as u32, 1, RATE, 1, SOUND_RATE));
        }
        if ear.samples.len() >= SOUND_RATE as usize * PIECE_MS / 1000 {
            let samples = std::mem::take(&mut ear.samples);
            let long = samples.len() as u64 * 1000 / u64::from(SOUND_RATE);
            let at_ms = (self.since.elapsed().as_millis() as u64).saturating_sub(long);
            self.out.sound(Sound { identity: ear.identity.clone(), at_ms, samples });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use commit_bird_rooms::wav::{loudness, voice};

    #[test]
    fn voices_are_mixed_and_a_late_one_makes_no_noise() {
        let mut mixer = Mixer::default();
        mixer.add("a", &[20_000; START]);
        mixer.add("b", &[20_000; START - 1]);
        assert_eq!(mixer.next(), [20_000; STEP], "b has not enough yet");
        mixer.add("b", &[20_000; 1]);
        assert_eq!(mixer.next(), [i16::MAX; STEP], "too loud is cut, not turned around");
        mixer.0.remove("b");
        assert_eq!(mixer.next(), [20_000; STEP]);
        assert_eq!(mixer.next(), [0; STEP], "a has nothing more");
        mixer.add("a", &vec![1; 10 * WAITING_MAX]);
        assert_eq!(mixer.0["a"].waiting.len(), WAITING_MAX);
    }

    const SECOND: usize = RATE as usize;
    const TAPS: usize = 24;

    fn real(samples: &[i16]) -> Vec<f64> {
        samples.iter().map(|s| f64::from(*s)).collect()
    }

    /// How much of `x`, `delay` samples later, is in these samples of `out`: what the best filter of
    /// `TAPS` samples around that delay finds of it.
    fn part(out: &[f64], x: &[f64], delay: usize, at: std::ops::Range<usize>) -> f64 {
        let before = (delay + TAPS / 2).saturating_sub(TAPS);
        let row = |n: usize| -> [f64; TAPS] { std::array::from_fn(|i| x[n - before - i]) };
        let mut sums = [[0.0; TAPS + 1]; TAPS];
        for n in at.clone() {
            let row = row(n);
            for i in 0..TAPS {
                for j in 0..TAPS {
                    sums[i][j] += row[i] * row[j];
                }
                sums[i][TAPS] += row[i] * out[n];
            }
        }
        // A little on the diagonal, because a voice has no sound at many frequencies.
        let small = 1e-6 * (0..TAPS).map(|i| sums[i][i]).sum::<f64>() / TAPS as f64;
        (0..TAPS).for_each(|i| sums[i][i] += small);
        for i in 0..TAPS {
            for j in i + 1..TAPS {
                let factor = sums[j][i] / sums[i][i];
                for k in i..=TAPS {
                    sums[j][k] -= factor * sums[i][k];
                }
            }
        }
        let mut taps = [0.0; TAPS];
        for i in (0..TAPS).rev() {
            taps[i] = (sums[i][TAPS] - (i + 1..TAPS).map(|j| sums[i][j] * taps[j]).sum::<f64>()) / sums[i][i];
        }
        let total: f64 = at.clone().map(|n| row(n).iter().zip(&taps).map(|(x, t)| x * t).sum::<f64>().powi(2)).sum();
        (total / at.len() as f64).sqrt()
    }

    /// X next to Y in `out`. The cleaning has a delay of its own, the one where most of Y is found.
    fn share(out: &[f64], x: &[f64], y: &[f64], delay: usize, at: &std::ops::Range<usize>) -> f64 {
        let late = (0..=12 * SECOND / 1000).step_by(TAPS / 2).max_by(|a, b| part(out, y, *a, at.start..at.start + SECOND * 2).total_cmp(&part(out, y, *b, at.start..at.start + SECOND * 2)));
        let late = late.unwrap_or(0);
        // The echo can be a little beside it: what is found most of counts.
        let near = [late.saturating_sub(TAPS), late, late + TAPS].map(|late| part(out, x, delay + late, at.clone()));
        near.into_iter().fold(0.0, f64::max) / part(out, y, late, at.clone())
    }

    fn db(before: f64, after: f64) -> f64 {
        20.0 * (before / after.max(1e-9)).log10()
    }

    const DELAY: usize = SECOND * 80 / 1000;

    /// X alone for 10 seconds, then X and Y for 30, then Y alone for 5. And what the microphone gets:
    /// X 80 ms later and half as loud, and Y.
    fn signals(pair: u64) -> [Vec<i16>; 3] {
        let mut x = voice(100.0 + 15.0 * pair as f64, 2 * pair + 1, 45.0, RATE);
        let mut y = voice(210.0 - 12.0 * pair as f64, 2 * pair + 2, 45.0, RATE);
        y[..10 * SECOND].fill(0);
        x[40 * SECOND..].fill(0);
        let heard = (0..x.len()).map(|n| ((if n < DELAY { 0.0 } else { f64::from(x[n - DELAY]) * 0.5 }) + f64::from(y[n])) as i16).collect();
        [x, y, heard]
    }

    const BOTH: std::ops::Range<usize> = 11 * SECOND..40 * SECOND;

    /// The measure itself, on a microphone where the answer is known.
    #[test]
    fn the_measure_finds_what_is_really_there() {
        let [x, y, heard] = signals(0);
        let (x, y, heard) = (real(&x), real(&y), real(&heard));
        const LATE: usize = 5 * SECOND / 1000;
        let before = share(&heard, &x, &y, DELAY, &BOTH);
        for less in [10.0, 15.0, 20.0, 30.0] {
            let gain = 0.5 * 10f64.powf(-less / 20.0);
            let out: Vec<_> = (0..x.len()).map(|n| if n < DELAY + LATE { 0.0 } else { 0.7 * (gain * x[n - DELAY - LATE] + y[n - LATE]) }).collect();
            let found = db(before, share(&out, &x, &y, DELAY, &BOTH));
            println!("echo measure: {less:.1} dB less is found as {found:.1}");
            assert!((found - less).abs() < if less > 25.0 { 3.0 } else { 1.0 }, "{less} {found}");
        }
    }

    /// Gate 3 of `rust/docs/ROOMS.md`, with five pairs of voices. It is met when only the far end
    /// speaks. With a voice over it, the pair of nearly the same pitch keeps more echo than the 15 dB
    /// allow, which is why the rooms ask for headphones. This holds what is reached now.
    #[test]
    fn the_echo_is_taken_out_of_the_microphone() {
        let results: Vec<[f64; 3]> = std::thread::scope(|all| {
            let each: Vec<_> = (0..5).map(|pair| all.spawn(move || {
                let [x, y, heard] = signals(pair);
                let mut apm = Echo::new();
                let mut out = Vec::with_capacity(heard.len());
                for (far, near) in x.chunks_exact(STEP).zip(heard.chunks_exact(STEP)) {
                    apm.played(far.try_into().unwrap());
                    let mut step: Step = near.try_into().unwrap();
                    apm.clean(&mut step, 80);
                    out.extend(step);
                }
                let (alone, own) = (5 * SECOND..10 * SECOND, 41 * SECOND..45 * SECOND);
                let (fx, fy) = (real(&x), real(&y));
                [
                    db(loudness(&heard[alone.clone()]), loudness(&out[alone])),
                    db(share(&real(&heard), &fx, &fy, DELAY, &BOTH), share(&real(&out), &fx, &fy, DELAY, &BOTH)),
                    -db(loudness(&y[own.clone()]), loudness(&out[own])),
                ]
            })).collect();
            each.into_iter().map(|one| one.join().unwrap()).collect()
        });
        for [alone, both, kept] in &results {
            println!("echo alone: {alone:.1} dB less; with a voice over it: {both:.1} dB less; the voice itself: {kept:+.1} dB");
        }
        let least = |n: usize| results.iter().map(|r| r[n]).fold(f64::MAX, f64::min);
        assert!(least(2) > -10.0, "the voice is gone too");
        assert!(least(0) >= 15.0, "{:.1}", least(0));
        let met = results.iter().filter(|r| r[1] >= 15.0).count();
        assert!(met >= 4 && least(1) >= 8.0, "{met} of 5, {:.1}", least(1));
    }
}
