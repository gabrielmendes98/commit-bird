//! WAV encoding, the `src/wav.ts` silence checks, the mixer and the chunker.

use std::time::Duration;

use commit_bird_core::types::{AudioFrame, AudioSource, CaptureDevice};

use crate::audio::*;

const RATE: usize = TARGET_RATE as usize;

fn frame(device: CaptureDevice, sample_rate: u32, channels: u16, at_ms: u64, samples: Vec<f32>) -> AudioFrame {
    AudioFrame { device, sample_rate, channels, samples, at: Duration::from_millis(at_ms) }
}

/// 10 ms blocks of a constant level from `from_ms` to `to_ms`.
fn blocks(device: CaptureDevice, sample_rate: u32, channels: u16, from_ms: u64, to_ms: u64, level: f32) -> Vec<AudioFrame> {
    let per_block = sample_rate as usize / 100 * usize::from(channels);
    (from_ms..to_ms).step_by(10).map(|at| frame(device, sample_rate, channels, at, vec![level; per_block])).collect()
}

fn level(value: f32) -> i16 {
    (value * 32767.0).round() as i16
}

/// A 220 Hz tone; stands in for continuous speech.
fn tone(seconds: f64, amplitude: f64) -> Vec<i16> {
    let count = (seconds * RATE as f64) as usize;
    (0..count)
        .map(|i| (amplitude * 32767.0 * (2.0 * std::f64::consts::PI * 220.0 * i as f64 / RATE as f64).sin()) as i16)
        .collect()
}

#[test]
fn wav_header_is_canonical_pcm() {
    let wav = wav_bytes(&[1, -2, i16::MAX], TARGET_RATE, 1);
    let mut expected = Vec::new();
    expected.extend_from_slice(b"RIFF");
    expected.extend_from_slice(&42u32.to_le_bytes());
    expected.extend_from_slice(b"WAVEfmt ");
    expected.extend_from_slice(&16u32.to_le_bytes());
    expected.extend_from_slice(&1u16.to_le_bytes()); // PCM
    expected.extend_from_slice(&1u16.to_le_bytes()); // mono
    expected.extend_from_slice(&16_000u32.to_le_bytes());
    expected.extend_from_slice(&32_000u32.to_le_bytes()); // byte rate
    expected.extend_from_slice(&2u16.to_le_bytes()); // block align
    expected.extend_from_slice(&16u16.to_le_bytes()); // bits
    expected.extend_from_slice(b"data");
    expected.extend_from_slice(&6u32.to_le_bytes());
    expected.extend_from_slice(&[1, 0, 0xFE, 0xFF, 0xFF, 0x7F]);
    assert_eq!(wav, expected);
    let stereo = wav_bytes(&[0; 4], 48_000, 2);
    assert_eq!(&stereo[28..34], &[0x00, 0xEE, 0x02, 0x00, 4, 0]); // 192,000 B/s, align 4
}

#[test]
fn silence_check_uses_the_original_thresholds() {
    // 0.12 s of 16 kHz mono is 3,840 data bytes.
    let short = wav_bytes(&[1000; RATE * 12 / 100 - 1], TARGET_RATE, 1);
    assert!(!wav_has_audio(&short), "shorter than 0.12 s");
    let enough = wav_bytes(&[1000; RATE * 12 / 100], TARGET_RATE, 1);
    assert!(wav_has_audio(&enough));
    let quiet = wav_bytes(&[119, -119, 0, 50].repeat(RATE / 4), TARGET_RATE, 1);
    assert!(!wav_has_audio(&quiet), "peak below 120 is silent");
    let mut barely = vec![0i16; RATE];
    barely[RATE / 2] = -120;
    assert!(wav_has_audio(&wav_bytes(&barely, TARGET_RATE, 1)));
    let mut extreme = vec![0i16; RATE];
    extreme[10] = i16::MIN;
    assert!(wav_has_audio(&wav_bytes(&extreme, TARGET_RATE, 1)), "i16::MIN does not overflow");
    assert!(!wav_has_audio(&[]));
    assert!(!wav_has_audio(&[0; 44]));
    // Without a readable header the original 48 kHz stereo byte rate applies.
    let mut raw = vec![0u8; 44 + 23_040];
    raw[100] = 0x7F;
    assert!(wav_has_audio(&raw));
    raw.truncate(44 + 23_038);
    assert!(!wav_has_audio(&raw));
}

#[test]
fn assert_wav_has_audio_reports_empty_short_and_silent_captures() {
    assert_eq!(assert_wav_has_audio(&wav_bytes(&[], TARGET_RATE, 1)).unwrap_err(), NO_AUDIO_MESSAGE);
    let short = wav_bytes(&[5000; RATE / 5 - 1], TARGET_RATE, 1);
    assert_eq!(assert_wav_has_audio(&short).unwrap_err(), NO_AUDIO_MESSAGE, "shorter than 0.2 s");
    let silent = wav_bytes(&[119; RATE], TARGET_RATE, 1);
    assert_eq!(assert_wav_has_audio(&silent).unwrap_err(), SILENT_AUDIO_MESSAGE);
    assert_eq!(assert_wav_has_audio(&wav_bytes(&[120; RATE / 5], TARGET_RATE, 1)), Ok(()));
}

#[test]
fn changing_sources_keeps_the_clock_and_mixed_tail_and_drops_retired_audio() {
    let mut mixer = Mixer::new(AudioSource::Both);
    let mut out = Vec::new();
    for (second, source, expected) in [
        (0, AudioSource::Both, 0.3), (1, AudioSource::System, 0.4),
        (2, AudioSource::Both, 0.3), (3, AudioSource::Microphone, 0.2),
    ] {
        mixer.set_source(source);
        for i in 0..100 {
            let ms = second * 1000 + i * 10;
            mixer.push(&frame(CaptureDevice::Microphone, 16_000, 1, ms, vec![0.2; 160]));
            mixer.push(&frame(CaptureDevice::System, 16_000, 1, ms, vec![0.4; 160]));
            out.extend(mixer.take_ready());
        }
        assert!(out[second as usize * RATE + RATE / 2].abs_diff(level(expected)) <= 2);
    }
    out.extend(mixer.take_all());
    assert_eq!(out.len(), RATE * 4);
}

#[test]
fn mixer_aligns_two_devices_across_a_silent_gap_on_one() {
    // The microphone flows for 3 s; the loopback delivers 0-1 s and 2-3 s and nothing in
    // between, as WASAPI loopback does during silence. Frames arrive interleaved.
    let mut frames: Vec<AudioFrame> = blocks(CaptureDevice::Microphone, 48_000, 1, 0, 3000, 0.2);
    frames.extend(blocks(CaptureDevice::System, 48_000, 2, 0, 1000, 0.4));
    frames.extend(blocks(CaptureDevice::System, 48_000, 2, 2000, 3000, 0.4));
    frames.sort_by_key(|frame| frame.at);
    let mut mixer = Mixer::new(AudioSource::Both);
    let mut out = Vec::new();
    for frame in &frames {
        mixer.push(frame);
        out.extend(mixer.take_ready());
    }
    out.extend(mixer.take_all());
    assert!(out.len().abs_diff(3 * RATE) <= 2, "{} samples", out.len());
    let both = level(0.5 * 0.2 + 0.5 * 0.4);
    let mic_only = level(0.5 * 0.2);
    for (seconds, expected) in [(0.5, both), (0.98, both), (1.02, mic_only), (1.5, mic_only), (1.98, mic_only), (2.02, both), (2.5, both), (2.95, both)] {
        let sample = out[(seconds * RATE as f64) as usize];
        assert!(sample.abs_diff(expected) <= 2, "at {seconds} s: {sample}, expected {expected}");
    }
}

#[test]
fn mixer_holds_back_recent_audio_for_the_other_device_when_capturing_both() {
    let mut mixer = Mixer::new(AudioSource::Both);
    for frame in blocks(CaptureDevice::Microphone, 16_000, 1, 0, 2000, 0.2) {
        mixer.push(&frame);
    }
    let ready = mixer.take_ready();
    assert_eq!(ready.len(), 2 * RATE - RATE / 2, "the last 500 ms wait for a late loopback frame");
    // A loopback frame for 1.6 s still lands in the held-back audio.
    mixer.push(&frame(CaptureDevice::System, 16_000, 1, 1600, vec![0.4; 160]));
    let rest = mixer.take_all();
    assert_eq!(rest.len(), RATE / 2);
    assert_eq!(rest[RATE / 10], level(0.5 * 0.2 + 0.5 * 0.4));
    assert_eq!(rest[0], level(0.5 * 0.2));
}

#[test]
fn single_device_is_released_at_full_gain_and_resampled() {
    let mut mixer = Mixer::new(AudioSource::System);
    for frame in blocks(CaptureDevice::System, 44_100, 2, 0, 1000, 0.25) {
        mixer.push(&frame);
    }
    let out = mixer.take_ready();
    assert!(out.len().abs_diff(RATE) <= 2, "{} samples", out.len());
    assert!(out[100..].iter().all(|&s| s.abs_diff(level(0.25)) <= 1));
    assert!(mixer.take_all().len() <= 2);

    // A loopback gap is zero-filled on the timeline instead of closing up.
    let mut mixer = Mixer::new(AudioSource::System);
    for frame in blocks(CaptureDevice::System, 48_000, 2, 0, 500, 0.25).into_iter().chain(blocks(CaptureDevice::System, 48_000, 2, 1500, 2000, 0.25)) {
        mixer.push(&frame);
    }
    let out = mixer.take_all();
    assert!(out.len().abs_diff(2 * RATE) <= 2, "{} samples", out.len());
    assert_eq!(out[RATE], 0);
    assert!(out[RATE * 7 / 4].abs_diff(level(0.25)) <= 1);
}

#[test]
fn mixer_resampling_is_continuous_across_frames() {
    // A 48 kHz ramp split into odd-sized frames resamples to the same ramp at 16 kHz.
    let input: Vec<f32> = (0..48_000).map(|i| i as f32 / 48_000.0).collect();
    let mut mixer = Mixer::new(AudioSource::Microphone);
    let mut at = 0usize;
    for size in [7usize, 480, 333, 1, 1024].iter().cycle() {
        if at >= input.len() {
            break;
        }
        let end = (at + size).min(input.len());
        let start_us = (at as u64 * 1_000_000) / 48_000;
        mixer.push(&AudioFrame {
            device: CaptureDevice::Microphone,
            sample_rate: 48_000,
            channels: 1,
            samples: input[at..end].to_vec(),
            at: Duration::from_micros(start_us),
        });
        at = end;
    }
    let out = mixer.take_all();
    assert!(out.len().abs_diff(RATE) <= 1);
    for (i, &sample) in out.iter().enumerate() {
        let expected = level(i as f32 * 3.0 / 48_000.0);
        assert!(sample.abs_diff(expected) <= 2, "sample {i}: {sample} vs {expected}");
    }
}

#[test]
fn long_silence_is_shortened() {
    let mut mixer = Mixer::new(AudioSource::System);
    mixer.push(&frame(CaptureDevice::System, 16_000, 1, 0, vec![0.1; 160]));
    mixer.push(&frame(CaptureDevice::System, 16_000, 1, 600_000, vec![0.1; 160]));
    let out = mixer.take_all();
    assert_eq!(out.len(), 160 + 10 * RATE + 160);
}

#[test]
fn chunker_cuts_in_a_quiet_gap_near_seven_seconds() {
    let mut audio = tone(12.0, 0.3);
    let (gap_start, gap_end) = (RATE * 69 / 10, RATE * 72 / 10);
    audio[gap_start..gap_end].fill(0);
    let mut chunker = Chunker::new();
    let chunks = chunker.push(&audio);
    assert_eq!(chunks.len(), 1);
    let cut = chunks[0].len();
    assert!((gap_start..gap_end).contains(&cut), "cut at {cut}");
    assert_eq!(cut, (gap_start + gap_end) / 2, "in the middle of the gap");
    assert_eq!(chunker.pending(), audio.len() - cut);
}

#[test]
fn chunker_cuts_continuous_speech_at_ten_seconds() {
    let audio = tone(25.0, 0.3);
    let mut chunker = Chunker::new();
    let mut chunks = Vec::new();
    for block in audio.chunks(1600) {
        chunks.extend(chunker.push(block));
    }
    assert_eq!(chunks.iter().map(Vec::len).collect::<Vec<_>>(), vec![10 * RATE, 10 * RATE]);
    assert_eq!(chunker.pending(), 5 * RATE);
    assert_eq!(chunks.concat(), audio[..20 * RATE]);
}

#[test]
fn chunker_ignores_pauses_before_six_seconds() {
    let mut audio = tone(11.0, 0.3);
    audio[RATE * 5..RATE * 55 / 10].fill(0);
    let chunks = Chunker::new().push(&audio);
    assert_eq!(chunks[0].len(), 10 * RATE);
}

#[test]
fn chunker_picks_the_quietest_pause() {
    let mut audio = tone(10.0, 0.3);
    // A soft dip at 6.5 s and a deeper one at 8.5 s.
    for sample in &mut audio[RATE * 65 / 10..RATE * 65 / 10 + 800] {
        *sample /= 10;
    }
    for sample in &mut audio[RATE * 85 / 10..RATE * 85 / 10 + 800] {
        *sample /= 100;
    }
    let chunks = Chunker::new().push(&audio);
    assert_eq!(chunks[0].len(), RATE * 85 / 10 + 400);
}

#[test]
fn chunker_flush_mid_chunk_cuts_at_once() {
    let mut chunker = Chunker::new();
    assert!(chunker.push(&tone(3.0, 0.3)).is_empty());
    assert_eq!(chunker.flush().len(), 3 * RATE);
    assert!(chunker.flush().is_empty());
    assert_eq!(chunker.pending(), 0);
}
