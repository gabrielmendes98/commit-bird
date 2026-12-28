//! Audio pipeline for live transcription: WAV encoding and the silence checks of
//! `src/wav.ts`, the two-device mixer of `native/audio-capture/main.swift` (`mix`, lines
//! ~187-258) and the chunker that replaced the helper's fixed-interval rotation.
//!
//! Output is mono 16-bit PCM at [`TARGET_RATE`].

use std::collections::VecDeque;

use commit_bird_core::types::{AudioFrame, AudioSource, CaptureDevice};

/// Sample rate of everything the mixer produces.
pub const TARGET_RATE: u32 = 16_000;

const WAV_HEADER: usize = 44;
/// Byte rate the original thresholds were written for (48 kHz stereo 16-bit,
/// `src/wav.ts:4`); used only when a buffer has no readable header.
const ORIGINAL_BYTES_PER_SEC: u32 = 48_000 * 2 * 2;
/// Peak below which audio counts as silent (`src/wav.ts:21`).
const SILENCE_PEAK: u16 = 120;

/// `src/wav.ts:8`, with the macOS advice replaced by its Windows equivalent.
pub const NO_AUDIO_MESSAGE: &str = "Capture recorded no system audio. Keep YouTube/Meet playing on the default output device, and record at least 1–2 seconds.";
/// `src/wav.ts:22`, with the macOS advice replaced by its Windows equivalent.
pub const SILENT_AUDIO_MESSAGE: &str = "Captured audio is silent. Raise the Windows volume (not muted) and play the video on the default output device.";

/// A canonical 44-byte PCM WAV header followed by the samples, little-endian (the
/// header layout of `wavHeader` in `main.swift`).
pub fn wav_bytes(samples: &[i16], rate: u32, channels: u16) -> Vec<u8> {
    let data_size = (samples.len() * 2) as u32;
    let block_align = channels * 2;
    let mut out = Vec::with_capacity(WAV_HEADER + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_size).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(block_align)).to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_size.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// Bytes per second from the header, so the original's duration thresholds (0.12 s and
/// 0.2 s) hold for any format.
fn byte_rate(wav: &[u8]) -> u32 {
    if wav.len() >= WAV_HEADER && &wav[0..4] == b"RIFF" && &wav[8..12] == b"WAVE" {
        let rate = u32::from_le_bytes([wav[28], wav[29], wav[30], wav[31]]);
        if rate > 0 {
            return rate;
        }
    }
    ORIGINAL_BYTES_PER_SEC
}

fn samples(wav: &[u8]) -> impl Iterator<Item = u16> + '_ {
    let (pairs, _) = wav.get(WAV_HEADER..).unwrap_or_default().as_chunks::<2>();
    pairs.iter().map(|pair| i16::from_le_bytes(*pair).unsigned_abs())
}

/// `wavHasAudio` (`src/wav.ts:28`): at least 0.12 s of data and a sample at or above
/// the silence peak.
pub fn wav_has_audio(wav: &[u8]) -> bool {
    let data = wav.len().saturating_sub(WAV_HEADER) as f64;
    if wav.len() < WAV_HEADER || data < f64::from(byte_rate(wav)) * 0.12 {
        return false;
    }
    samples(wav).any(|magnitude| magnitude >= SILENCE_PEAK)
}

/// `assertWavHasAudio` (`src/wav.ts:6`): at least 0.2 s of data, peak at least 120.
pub fn assert_wav_has_audio(wav: &[u8]) -> Result<(), String> {
    let data = wav.len().saturating_sub(WAV_HEADER) as f64;
    if wav.len() <= WAV_HEADER || data < f64::from(byte_rate(wav)) * 0.2 {
        return Err(NO_AUDIO_MESSAGE.into());
    }
    if samples(wav).max().unwrap_or(0) < SILENCE_PEAK {
        return Err(SILENT_AUDIO_MESSAGE.into());
    }
    Ok(())
}

/// A frame closer than this to where its device's previous frame ended continues it
/// seamlessly; a larger difference is a real gap (or overlap) and the frame is placed at
/// its own timestamp.
const CONTINUITY_TOLERANCE: u64 = TARGET_RATE as u64 / 50; // 20 ms
/// With both devices, samples newer than the latest audio minus this are held back for
/// a late frame from the other device. Loopback sends nothing during silence, so the
/// mixer cannot wait for it.
const LATENESS: u64 = TARGET_RATE as u64 / 2; // 500 ms
/// Longer silent gaps (no device delivering) are shortened to this, so a long pause does
/// not materialize minutes of zeros.
const MAX_GAP: u64 = TARGET_RATE as u64 * 10;

/// Streaming linear-interpolation resampler for one device, mono.
#[derive(Default)]
struct Resampler {
    rate: u32,
    /// Input position of the next output sample, relative to the next frame's first
    /// sample; `-1.0..0.0` interpolates from `last`.
    position: f64,
    last: Option<f32>,
}

impl Resampler {
    fn reset(&mut self, rate: u32) {
        *self = Self { rate, position: 0.0, last: None };
    }

    /// Resamples one block. An output sample between the block's last input sample and
    /// the next block's first waits for that block, so blocks join without clicks.
    fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        let n = input.len();
        if n == 0 {
            return;
        }
        let step = f64::from(self.rate) / f64::from(TARGET_RATE);
        // `position` is at least -1 here. On the last input sample exactly, `frac` is 0
        // and the next block is not needed.
        while self.position <= (n - 1) as f64 {
            let floor = self.position.floor();
            let frac = (self.position - floor) as f32;
            let i = floor as isize;
            let s0 = if i < 0 { self.last.unwrap_or(input[0]) } else { input[i as usize] };
            let s1 = input[((i + 1) as usize).min(n - 1)];
            out.push(s0 + (s1 - s0) * frac);
            self.position += step;
        }
        self.position -= n as f64;
        self.last = Some(input[n - 1]);
    }
}

#[derive(Default)]
struct DeviceTrack {
    /// Timeline position just after this device's latest sample.
    cursor: Option<u64>,
    resampler: Resampler,
}

/// Mixes frames from the system loopback and the microphone onto one timeline.
///
/// Frames are placed by [`AudioFrame::at`], not by arrival order, so the microphone
/// (which delivers continuously) and the loopback (which delivers nothing during
/// silence) stay aligned; gaps are zero-filled. Each device is downmixed to mono,
/// resampled to [`TARGET_RATE`] by linear interpolation and, when the session captures
/// both, added at half gain like the Swift mixer (`mixedSamples[i] += sample / 2`). The
/// gain follows the configured source, not momentary activity, so the microphone level
/// does not jump when the loopback goes quiet.
pub struct Mixer {
    source: AudioSource,
    gain: f32,
    /// Mixed samples from timeline position `base`.
    buffer: VecDeque<f32>,
    base: u64,
    /// Samples removed from the timeline by shortening long gaps.
    shift: u64,
    tracks: [DeviceTrack; 2],
    scratch: Vec<f32>,
}

impl Mixer {
    pub fn new(source: AudioSource) -> Self {
        let both = source == AudioSource::Both;
        Self {
            source,
            gain: if both { 0.5 } else { 1.0 },
            buffer: VecDeque::new(),
            base: 0,
            shift: 0,
            tracks: Default::default(),
            scratch: Vec::new(),
        }
    }

    fn end(&self) -> u64 {
        self.base + self.buffer.len() as u64
    }

    /// Keep the session clock and any mixed tail when the user changes inputs.
    pub(crate) fn set_source(&mut self, source: AudioSource) {
        self.source = source;
        self.gain = if source == AudioSource::Both { 0.5 } else { 1. };
        if source != AudioSource::Both {
            self.tracks[if source == AudioSource::System { 1 } else { 0 }] = DeviceTrack::default();
        }
    }

    /// Adds one captured block.
    pub fn push(&mut self, frame: &AudioFrame) {
        // A frame from a retired stream may already be queued when routing changes.
        if matches!((self.source, frame.device),
            (AudioSource::System, CaptureDevice::Microphone) | (AudioSource::Microphone, CaptureDevice::System)) {
            return;
        }
        let channels = usize::from(frame.channels);
        if channels == 0 || frame.sample_rate == 0 || frame.samples.len() < channels {
            return;
        }
        let mono: Vec<f32> = frame
            .samples
            .chunks_exact(channels)
            .map(|block| block.iter().sum::<f32>() / channels as f32)
            .collect();
        let index = match frame.device {
            CaptureDevice::System => 0,
            CaptureDevice::Microphone => 1,
        };
        let end = self.end();
        let track = &mut self.tracks[index];
        if track.resampler.rate != frame.sample_rate {
            track.resampler.reset(frame.sample_rate);
            track.cursor = None;
        }
        // Where this frame's first sample and the device's next output sample belong.
        let rate = f64::from(TARGET_RATE);
        let frame_start = frame.at.as_secs_f64() * rate;
        let next_output = frame_start + track.resampler.position * rate / f64::from(frame.sample_rate);
        let mut stamped = (next_output.round().max(0.0) as u64).saturating_sub(self.shift);
        if stamped > end + MAX_GAP {
            self.shift += stamped - (end + MAX_GAP);
            stamped = end + MAX_GAP;
        }
        let start = match track.cursor {
            Some(cursor) if cursor.abs_diff(stamped) <= CONTINUITY_TOLERANCE => cursor,
            Some(_) => {
                track.resampler.reset(frame.sample_rate);
                (frame_start.round().max(0.0) as u64).saturating_sub(self.shift)
            }
            None => stamped,
        };
        self.scratch.clear();
        track.resampler.process(&mono, &mut self.scratch);
        let stop = start + self.scratch.len() as u64;
        track.cursor = Some(stop);
        if stop > end {
            self.buffer.resize(self.buffer.len() + (stop - end) as usize, 0.0);
        }
        for (offset, sample) in self.scratch.iter().enumerate() {
            let position = start + offset as u64;
            if position >= self.base {
                self.buffer[(position - self.base) as usize] += sample * self.gain;
            }
        }
    }

    /// Mixed samples not yet taken.
    pub(crate) fn drained_position(&self)->u64 {self.base+self.shift}

    pub fn pending(&self) -> usize {
        self.buffer.len()
    }

    /// Mixed samples that no late frame can still change.
    pub fn take_ready(&mut self) -> Vec<i16> {
        let newest = self.tracks.iter().filter_map(|track| track.cursor).max().unwrap_or(self.base);
        let ready = if self.source == AudioSource::Both {
            let oldest = self.tracks.iter().map(|track| track.cursor.unwrap_or(self.base)).min().unwrap_or(self.base);
            oldest.max(newest.saturating_sub(LATENESS))
        } else {
            newest
        };
        self.drain(ready)
    }

    /// Everything mixed so far (a flush); later frames for earlier times are dropped.
    pub fn take_all(&mut self) -> Vec<i16> {
        self.drain(self.end())
    }

    fn drain(&mut self, until: u64) -> Vec<i16> {
        let count = until.saturating_sub(self.base).min(self.buffer.len() as u64) as usize;
        self.base += count as u64;
        self.buffer.drain(..count).map(to_i16).collect()
    }
}

fn to_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

/// Splits mixed audio into transcription chunks.
///
/// Once a chunk reaches 10 s it is cut at the quietest 50 ms window between 6 s and
/// 10 s, so words are not split. A window only counts as a pause when its energy is at
/// most a quarter of the chunk's average; continuous speech has none and is cut at 10 s.
/// Within a run of equally quiet windows (a silent gap) the cut is at the run's centre.
/// [`Chunker::flush`] cuts at once.
pub struct Chunker {
    buffer: Vec<i16>,
    min: usize,
    max: usize,
    window: usize,
}

private_debug!(Resampler, DeviceTrack, Mixer, Chunker);

impl Default for Chunker {
    fn default() -> Self {
        Self::new()
    }
}

impl Chunker {
    pub const MIN_SECONDS: usize = 6;
    pub const MAX_SECONDS: usize = 10;
    pub const WINDOW_MS: usize = 50;
    const QUIET_RATIO: f64 = 0.25;

    /// A chunker for mono audio at [`TARGET_RATE`].
    pub fn new() -> Self {
        let rate = TARGET_RATE as usize;
        Self {
            buffer: Vec::new(),
            min: rate * Self::MIN_SECONDS,
            max: rate * Self::MAX_SECONDS,
            window: rate * Self::WINDOW_MS / 1000,
        }
    }

    /// Samples waiting for the next cut.
    pub fn pending(&self) -> usize {
        self.buffer.len()
    }

    /// Appends samples and returns every chunk completed by them, in order.
    pub fn push(&mut self, samples: &[i16]) -> Vec<Vec<i16>> {
        let mut chunks = Vec::new();
        self.buffer.extend_from_slice(samples);
        while self.buffer.len() >= self.max {
            let cut = self.cut_point();
            let rest = self.buffer.split_off(cut);
            chunks.push(std::mem::replace(&mut self.buffer, rest));
        }
        chunks
    }

    /// Cuts now: returns the samples since the last cut (possibly empty).
    pub fn flush(&mut self) -> Vec<i16> {
        std::mem::take(&mut self.buffer)
    }

    fn cut_point(&self) -> usize {
        let energies: Vec<f64> = self.buffer[..self.max]
            .chunks(self.window)
            .map(|window| window.iter().map(|&s| f64::from(s) * f64::from(s)).sum::<f64>() / window.len() as f64)
            .collect();
        let mean = energies.iter().sum::<f64>() / energies.len() as f64;
        let first = self.min / self.window;
        let last = self.max / self.window;
        let (quietest, energy) = energies[first..last]
            .iter()
            .enumerate()
            .fold((first, f64::INFINITY), |best, (offset, &e)| if e < best.1 { (first + offset, e) } else { best });
        if energy > mean * Self::QUIET_RATIO {
            return self.max;
        }
        let mut run_end = quietest;
        while run_end + 1 < last && energies[run_end + 1] == energy {
            run_end += 1;
        }
        (quietest + run_end + 1) * self.window / 2
    }
}
