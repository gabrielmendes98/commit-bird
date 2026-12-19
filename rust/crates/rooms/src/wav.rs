//! WAV files and a made-up voice: the sound of the tests and of the helper's test mode. No test
//! opens a microphone or speakers, and no recording of a person is needed.
use std::f64::consts::{PI, TAU};

/// One channel of 16-bit samples.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wav {
    pub rate: u32,
    pub samples: Vec<i16>,
}

impl Wav {
    /// Reads 16-bit PCM and keeps the first channel.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes.strip_prefix(b"RIFF")?.get(4..)?.strip_prefix(b"WAVE")?;
        let mut format = None;
        loop {
            let (head, after) = rest.split_at_checked(8)?;
            let length = u32::from_le_bytes(head[4..].try_into().ok()?) as usize;
            let content = &after[..length.min(after.len())];
            match &head[..4] {
                b"fmt " => {
                    let number = |at: usize| Some(u16::from_le_bytes(content.get(at..at + 2)?.try_into().ok()?));
                    let rate = u32::from_le_bytes(content.get(4..8)?.try_into().ok()?);
                    (number(0)? == 1 && number(2)? > 0 && number(14)? == 16 && rate > 0).then_some(())?;
                    format = Some((rate, usize::from(number(2)?)));
                }
                b"data" => {
                    let (rate, channels) = format?;
                    let samples = content.chunks_exact(2 * channels).map(|s| i16::from_le_bytes([s[0], s[1]])).collect();
                    return Some(Self { rate, samples });
                }
                _ => {}
            }
            rest = after.get(length + length % 2..)?;
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let length = (self.samples.len() * 2) as u32;
        let mut bytes = Vec::with_capacity(44 + length as usize);
        bytes.extend(b"RIFF");
        bytes.extend((36 + length).to_le_bytes());
        bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        bytes.extend(self.rate.to_le_bytes());
        bytes.extend((self.rate * 2).to_le_bytes());
        bytes.extend(b"\x02\0\x10\0data");
        bytes.extend(length.to_le_bytes());
        bytes.extend(self.samples.iter().flat_map(|s| s.to_le_bytes()));
        bytes
    }
}

/// Something like speech: syllables with overtones and two resonances, and short breaths between
/// them. Two values of `seed` give two voices that do not resemble each other.
pub fn voice(pitch: f64, seed: u64, seconds: f64, rate: u32) -> Vec<i16> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut random = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64
    };
    let rate = f64::from(rate);
    let mut samples = vec![0; (seconds * rate) as usize];
    let mut at = 0;
    while at < samples.len() {
        let length = ((0.12 + 0.16 * random()) * rate) as usize;
        let pitch = pitch * (0.85 + 0.3 * random());
        let (first, second) = (300.0 + 500.0 * random(), 900.0 + 1400.0 * random());
        let near = |f: f64, middle: f64, width: f64| (-((f - middle) / width).powi(2)).exp();
        let tones: Vec<_> = (1..=20).map(|n| f64::from(n) * pitch).map(|f| (f, near(f, first, 150.0) + 0.6 * near(f, second, 250.0) + 0.03)).collect();
        for (i, sample) in samples[at..].iter_mut().take(length).enumerate() {
            let t = i as f64 / rate;
            let sound: f64 = tones.iter().map(|(f, loud)| loud * (TAU * f * t).sin()).sum();
            *sample = (sound * (PI * i as f64 / length as f64).sin().powi(2) * 7000.0) as i16;
        }
        at += length + ((if random() < 0.25 { 0.35 } else { 0.04 }) * rate) as usize;
    }
    samples
}

/// How loud it is, as the root of the mean square.
pub fn loudness(samples: &[i16]) -> f64 {
    (samples.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / samples.len().max(1) as f64).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_as_it_was_written() {
        let wav = Wav { rate: 48_000, samples: vec![0, 1, -1, i16::MAX, i16::MIN] };
        assert_eq!(Wav::read(&wav.bytes()).as_ref(), Some(&wav));
        // Two channels, and a part that nobody knows before the sound.
        let mut two = wav.bytes();
        two[22] = 2;
        two.splice(36..36, *b"LIST\x03\0\0\0abc\0");
        assert_eq!(Wav::read(&two).unwrap().samples, [0, -1]);
        for wrong in [&wav.bytes()[..30], b"", b"RIFF", b"ID3 something else entirely, not a WAV file"] {
            assert_eq!(Wav::read(wrong), None);
        }
    }

    #[test]
    fn a_made_up_voice_is_the_same_every_time_and_has_pauses() {
        let one = voice(120.0, 1, 2.0, 16_000);
        assert_eq!((one.len(), &one), (32_000, &voice(120.0, 1, 2.0, 16_000)));
        assert_ne!(one, voice(120.0, 2, 2.0, 16_000));
        assert!(loudness(&one) > 500.0, "{}", loudness(&one));
        assert!(one.chunks(160).any(|c| c.iter().all(|s| *s == 0)));
        assert!(one.iter().all(|s| s.abs() < i16::MAX));
    }
}
