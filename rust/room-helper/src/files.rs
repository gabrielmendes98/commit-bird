//! The test mode: a WAV file is the microphone, and another one gets what the speakers would play.
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use commit_bird_rooms::wav::Wav;
use libwebrtc::native::audio_resampler::AudioResampler;

use crate::desk::{Desk, RATE, STEP};

/// What the speakers played is kept in memory until the end. A test has no hour.
const SPEAKER_MAX: usize = 20 * 60 * RATE as usize;

pub struct Files {
    /// The microphone, at [`RATE`].
    samples: Vec<i16>,
    speaker: PathBuf,
}

impl Files {
    /// No argument means the real devices. One file alone is refused: the other half would be a
    /// real device, and a test must not touch one.
    pub fn from(mut arguments: impl Iterator<Item = String>) -> Result<Option<Self>, String> {
        const USAGE: &str = "commit-bird-room [--mic <wav> --speaker <wav>]";
        let (mut microphone, mut speaker) = (None, None);
        while let Some(name) = arguments.next() {
            let place = match name.as_str() {
                "--mic" => &mut microphone,
                "--speaker" => &mut speaker,
                _ => return Err(USAGE.into()),
            };
            *place = Some(PathBuf::from(arguments.next().ok_or(USAGE)?));
        }
        match (microphone, speaker) {
            (None, None) => Ok(None),
            (Some(microphone), Some(speaker)) => {
                let bytes = std::fs::read(&microphone).map_err(|e| format!("The microphone file could not be read: {e}"))?;
                let wav = Wav::read(&bytes).ok_or("The microphone file is no WAV file with 16-bit samples.")?;
                Ok(Some(Self { samples: at_rate(&wav), speaker }))
            }
            _ => Err(format!("{USAGE}\nGive both files or none.")),
        }
    }

    pub fn start(self, desk: Arc<Desk>) -> Running {
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let stop = stop.clone();
            move || {
                let mut played = Vec::new();
                let mut spoken = self.samples.chunks_exact(STEP);
                let mut next = Instant::now();
                while !stop.load(Ordering::Relaxed) {
                    while next <= Instant::now() {
                        next += Duration::from_millis(10);
                        let step = desk.played();
                        if played.len() < SPEAKER_MAX {
                            played.extend(step);
                        }
                        // After the file there is silence, as from a quiet person.
                        desk.spoken(Box::new(spoken.next().map_or([0; STEP], |step| step.try_into().expect("one step"))));
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                let _ = std::fs::write(&self.speaker, Wav { rate: RATE, samples: played }.bytes());
            }
        });
        Running { stop, thread: Some(thread) }
    }
}

fn at_rate(wav: &Wav) -> Vec<i16> {
    if wav.rate == RATE {
        return wav.samples.clone();
    }
    let mut rate = AudioResampler::default();
    let step = (wav.rate / 100).max(1);
    wav.samples.chunks_exact(step as usize).flat_map(|s| rate.remix_and_resample(s, step, 1, wav.rate, 1, RATE).to_vec()).collect()
}

/// Writes the speaker file when it is dropped.
pub struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_never_gets_half_a_device() {
        let from = |arguments: &[&str]| Files::from(arguments.iter().map(|a| a.to_string()));
        assert!(from(&[]).unwrap().is_none());
        for wrong in [&["--mic", "a.wav"][..], &["--speaker", "b.wav"], &["--mic"], &["--token", "x"], &["--mic", "no such file.wav", "--speaker", "b.wav"]] {
            assert!(from(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn any_rate_becomes_the_one_of_the_call() {
        let wav = Wav { rate: 16_000, samples: commit_bird_rooms::wav::voice(150.0, 3, 1.0, 16_000) };
        let samples = at_rate(&wav);
        assert_eq!(samples.len(), RATE as usize);
        let loud = commit_bird_rooms::wav::loudness;
        assert!((loud(&samples) / loud(&wav.samples) - 1.0).abs() < 0.1);
    }
}
