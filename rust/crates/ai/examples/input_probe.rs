//! Explicit test-only stream comparison. No device access, networking or files.
//! Stdin contains two base64 mono 16 kHz PCM16 tracks, one per line.
use base64::{Engine, engine::general_purpose::STANDARD};
use commit_bird_ai::audio::{Mixer, TARGET_RATE, wav_bytes};
use commit_bird_core::{AudioFrame, AudioSource, CaptureDevice};
use std::time::Duration;
fn main() {
    let split = match std::env::args().nth(1).as_deref() {
        Some("--split") => true,
        Some("--mixed") => false,
        _ => panic!("Pass --mixed or --split for a fixture replay."),
    };
    let mut tracks = Vec::new();
    for device in [CaptureDevice::Microphone, CaptureDevice::System] {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).unwrap();
        let bytes = STANDARD.decode(line.trim()).unwrap();
        let samples = bytes
            .chunks_exact(2)
            .map(|x| f32::from(i16::from_le_bytes([x[0], x[1]])) / 32768.)
            .collect();
        tracks.push(AudioFrame {
            device,
            samples,
            channels: 1,
            sample_rate: TARGET_RATE,
            at: Duration::ZERO,
        });
    }
    let routes: &[_] = if split {
        &[AudioSource::Microphone, AudioSource::System]
    } else {
        &[AudioSource::Both]
    };
    for &route in routes {
        let mut m = Mixer::new(route);
        for track in &tracks {
            m.push(track);
        }
        println!("{}", STANDARD.encode(wav_bytes(&m.take_all(), TARGET_RATE, 1)));
    }
}
