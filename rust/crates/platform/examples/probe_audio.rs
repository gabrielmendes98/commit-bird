//! Plays a 440 Hz tone through the default output for ~2 s while capturing system audio
//! (WASAPI loopback), then reports the captured peak, pitch and frame timing. Also tries the
//! microphone (no microphone or silence is reported, not a failure) and `Both`.
#[path = "common/mod.rs"]
mod common;

#[cfg(not(windows))]
fn main() {
    println!("SKIP probe_audio: Windows only");
}

#[cfg(windows)]
fn main() {
    use commit_bird_core::{AudioFrame, AudioSource, CaptureDevice};
    use commit_bird_platform::audio::{peak, start_capture};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    const TONE_HZ: f32 = 440.0;
    const TONE_SECS: f32 = 2.0;

    // --- System loopback while a tone plays -------------------------------------------------
    let (tx, rx) = mpsc::channel::<AudioFrame>();
    let started = Instant::now();
    let mut capture = match start_capture(AudioSource::System, tx) {
        Ok(capture) => capture,
        Err(e) => {
            common::verdict("probe_audio", false, &format!("could not start loopback capture: {e}"));
            return;
        }
    };
    println!("start_capture(System) took {:?}; devices: {:?}", started.elapsed(), capture.devices());
    std::thread::sleep(Duration::from_millis(300));
    let tone_start = started.elapsed();
    let tone = match play_tone(TONE_HZ, TONE_SECS) {
        Ok(tone) => tone,
        Err(e) => {
            capture.stop();
            common::verdict("probe_audio", false, &format!("could not play the tone: {e}"));
            return;
        }
    };
    std::thread::sleep(Duration::from_secs_f32(TONE_SECS));
    drop(tone);
    let tone_end = started.elapsed();
    std::thread::sleep(Duration::from_millis(300));
    capture.stop();
    let error = capture.error();
    let frames: Vec<AudioFrame> = rx.try_iter().collect();

    let stats = timing(&frames);
    for f in frames.iter().take(4) {
        println!("  frame at {:?}, {} samples", f.at, f.samples.len());
    }
    if std::env::var_os("PROBE_AUDIO_DUMP").is_some() {
        let mut out = String::new();
        for f in &frames {
            out.push_str(&format!("{} {}
", f.at.as_nanos(), f.samples.len()));
        }
        std::fs::write(common::out_dir().join("probe-audio-frames.txt"), out).unwrap();
        let raw: Vec<u8> = frames.iter().flat_map(|f| f.samples.chunks(usize::from(f.channels)).map(|c| c[0])).flat_map(|s| s.to_le_bytes()).collect();
        std::fs::write(common::out_dir().join("probe-audio-ch0.f32"), raw).unwrap();
    }
    println!(
        "loopback: {} frames, {} Hz x {} ch, block ~{:.1} ms, timeline {:.3}-{:.3} s, coverage {:.1}%, max gap {:.2} ms, max overlap {:.2} ms, non-monotonic {}",
        frames.len(),
        frames.first().map_or(0, |f| f.sample_rate),
        frames.first().map_or(0, |f| f.channels),
        stats.mean_block_ms,
        stats.first_at,
        stats.last_end,
        stats.coverage * 100.0,
        stats.max_gap_ms,
        stats.max_overlap_ms,
        stats.backwards
    );
    // Samples inside the tone window (session clock ≈ time since start_capture was called).
    let window = (tone_start.as_secs_f64() + 0.15, tone_end.as_secs_f64() - 0.05);
    let (tone_samples, rate) = channel0_in_window(&frames, window);
    let tone_peak = peak(&tone_samples);
    let before: Vec<f32> = channel0_in_window(&frames, (0.0, tone_start.as_secs_f64() - 0.05)).0;
    let pitch = zero_crossing_hz(&tone_samples, rate);
    println!(
        "tone window {:.2}-{:.2} s: {} samples, peak {tone_peak:.3}, estimated pitch {pitch:.1} Hz; peak before tone {:.4}",
        window.0,
        window.1,
        tone_samples.len(),
        peak(&before)
    );
    if let Some(error) = &error {
        println!("stream error: {error}");
    }
    let system_ok = error.is_none()
        && tone_peak >= 0.05
        && (pitch - TONE_HZ).abs() <= 10.0
        && stats.coverage >= 0.95
        && stats.max_gap_ms <= 50.0
        && stats.backwards == 0;

    // --- Microphone (informational) ----------------------------------------------------------
    let (tx, rx) = mpsc::channel::<AudioFrame>();
    match start_capture(AudioSource::Microphone, tx) {
        Err(e) => println!("microphone: unavailable ({e}) - not a failure"),
        Ok(mut mic) => {
            std::thread::sleep(Duration::from_millis(1500));
            mic.stop();
            let frames: Vec<AudioFrame> = rx.try_iter().collect();
            let samples: Vec<f32> = frames.iter().flat_map(|f| f.samples.iter().copied()).collect();
            let mic_peak = peak(&samples);
            let stats = timing(&frames);
            println!(
                "microphone {:?}: {} frames, coverage {:.1}%, max gap {:.2} ms, peak {mic_peak:.4}{}",
                mic.devices().first().map(|d| d.name.as_str()).unwrap_or("?"),
                frames.len(),
                stats.coverage * 100.0,
                stats.max_gap_ms,
                if mic_peak < 1e-4 { " (silent - not a failure)" } else { "" }
            );
        }
    }

    // --- Both: one clock for the two devices -------------------------------------------------
    let (tx, rx) = mpsc::channel::<AudioFrame>();
    match start_capture(AudioSource::Both, tx) {
        Err(e) => println!("both: unavailable ({e}) - not a failure"),
        Ok(mut both) => {
            std::thread::sleep(Duration::from_millis(1000));
            both.stop();
            let frames: Vec<AudioFrame> = rx.try_iter().collect();
            for device in [CaptureDevice::System, CaptureDevice::Microphone] {
                let mine: Vec<&AudioFrame> = frames.iter().filter(|f| f.device == device).collect();
                println!(
                    "both/{device:?}: {} frames, first at {:?}, last at {:?}",
                    mine.len(),
                    mine.first().map(|f| f.at),
                    mine.last().map(|f| f.at)
                );
            }
        }
    }

    common::verdict(
        "probe_audio",
        system_ok,
        &format!(
            "loopback peak {tone_peak:.3} at {pitch:.1} Hz, {} frames, coverage {:.1}%, max gap {:.2} ms",
            frames.len(),
            stats.coverage * 100.0,
            stats.max_gap_ms
        ),
    );
}

#[cfg(windows)]
struct Timing {
    first_at: f64,
    last_end: f64,
    coverage: f64,
    max_gap_ms: f64,
    max_overlap_ms: f64,
    mean_block_ms: f64,
    backwards: usize,
}

#[cfg(windows)]
fn timing(frames: &[commit_bird_core::AudioFrame]) -> Timing {
    let duration = |f: &commit_bird_core::AudioFrame| f.samples.len() as f64 / f64::from(f.channels) / f64::from(f.sample_rate);
    let mut t = Timing { first_at: 0.0, last_end: 0.0, coverage: 0.0, max_gap_ms: 0.0, max_overlap_ms: 0.0, mean_block_ms: 0.0, backwards: 0 };
    let Some(first) = frames.first() else { return t };
    t.first_at = first.at.as_secs_f64();
    let mut previous_end = t.first_at + duration(first);
    let mut covered = duration(first);
    for pair in frames.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if b.at < a.at {
            t.backwards += 1;
        }
        let start = b.at.as_secs_f64();
        let delta_ms = (start - previous_end) * 1000.0;
        if delta_ms > t.max_gap_ms {
            t.max_gap_ms = delta_ms;
        }
        if -delta_ms > t.max_overlap_ms {
            t.max_overlap_ms = -delta_ms;
        }
        previous_end = start + duration(b);
        covered += duration(b);
    }
    t.last_end = previous_end;
    t.coverage = covered / (t.last_end - t.first_at).max(f64::EPSILON);
    t.mean_block_ms = covered / frames.len() as f64 * 1000.0;
    t
}

/// First-channel samples whose capture time falls inside `window` (seconds), and the rate.
#[cfg(windows)]
fn channel0_in_window(frames: &[commit_bird_core::AudioFrame], window: (f64, f64)) -> (Vec<f32>, u32) {
    let mut out = Vec::new();
    let mut rate = 0;
    for frame in frames {
        rate = frame.sample_rate;
        let channels = usize::from(frame.channels.max(1));
        for (i, chunk) in frame.samples.chunks(channels).enumerate() {
            let t = frame.at.as_secs_f64() + i as f64 / f64::from(frame.sample_rate);
            if t >= window.0 && t <= window.1 {
                out.push(chunk[0]);
            }
        }
    }
    (out, rate)
}

/// Pitch from rising crossings with hysteresis (the output path adds low-level noise around zero
/// that a plain zero-crossing count would pick up), over the span where the signal is present.
#[cfg(windows)]
fn zero_crossing_hz(samples: &[f32], rate: u32) -> f32 {
    const THRESHOLD: f32 = 0.02;
    let mut high = false;
    let mut rises = Vec::new();
    for (i, &s) in samples.iter().enumerate() {
        if !high && s > THRESHOLD {
            high = true;
            rises.push(i);
        } else if high && s < -THRESHOLD {
            high = false;
        }
    }
    match (rises.first(), rises.last()) {
        (Some(&first), Some(&last)) if rises.len() > 2 && rate > 0 => {
            (rises.len() - 1) as f32 / ((last - first) as f32 / rate as f32)
        }
        _ => 0.0,
    }
}

/// Play a sine on the default output device; stops when the returned stream is dropped.
#[cfg(windows)]
fn play_tone(hz: f32, seconds: f32) -> Result<cpal::Stream, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample};

    fn build<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        hz: f32,
        seconds: f32,
    ) -> Result<cpal::Stream, cpal::Error> {
        let rate = config.sample_rate as f32;
        let channels = usize::from(config.channels);
        let total = (rate * seconds) as u64;
        let mut n = 0u64;
        device.build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                for frame in data.chunks_mut(channels) {
                    let value = if n < total { 0.2 * (2.0 * std::f32::consts::PI * hz * n as f32 / rate).sin() } else { 0.0 };
                    n += 1;
                    for sample in frame {
                        *sample = T::from_sample(value);
                    }
                }
            },
            |e| eprintln!("tone stream error: {e}"),
            None,
        )
    }

    let device = cpal::default_host().default_output_device().ok_or("no output device")?;
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let config = supported.config();
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, config, hz, seconds),
        SampleFormat::I16 => build::<i16>(&device, config, hz, seconds),
        SampleFormat::I32 => build::<i32>(&device, config, hz, seconds),
        SampleFormat::U16 => build::<u16>(&device, config, hz, seconds),
        other => return Err(format!("unsupported output format {other}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}
