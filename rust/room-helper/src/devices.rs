//! The real microphone and speakers of this PC, through `cpal`. Not the device part of the call
//! library: it has an open issue with some output devices on Windows (livekit/rust-sdks 1713).
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, ErrorKind, FromSample, Sample as _, SampleFormat, SizedSample, Stream, StreamConfig};
use libwebrtc::native::audio_resampler::AudioResampler;

use crate::desk::{Desk, RATE, STEP};
use crate::out::Out;

const AGAIN: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq)]
enum Which {
    Microphone,
    Speakers,
}

impl Which {
    fn trouble(self, error: &cpal::Error) -> String {
        match self {
            Self::Microphone if error.kind() == ErrorKind::PermissionDenied => "Windows does not let this app use the microphone. Allow it in Settings, Privacy, Microphone.".into(),
            Self::Microphone => "The microphone does not work. The others cannot hear you.".into(),
            Self::Speakers => "The speakers do not work. You cannot hear the others.".into(),
        }
    }
}

/// Opens both and opens one again when it fails, until the value is dropped.
pub struct Devices {
    _open: [Sender<()>; 2],
}

impl Devices {
    pub fn start(desk: &Arc<Desk>, out: &Out) -> Self {
        Self { _open: [Which::Microphone, Which::Speakers].map(|which| keep(which, desk.clone(), out.clone())) }
    }
}

/// A stream belongs to the thread that opened it, so each device has one. It ends when the sender
/// is dropped.
fn keep(which: Which, desk: Arc<Desk>, out: Out) -> Sender<()> {
    let (open_until, dropped) = channel();
    std::thread::spawn(move || {
        let ended = |wait: Duration| dropped.recv_timeout(wait) == Err(RecvTimeoutError::Disconnected);
        let mut told = false;
        loop {
            let (tell, broke) = channel();
            let problem = match open(which, &desk, tell) {
                Ok(_stream) => {
                    told = false;
                    loop {
                        if ended(Duration::from_millis(200)) {
                            return;
                        }
                        if let Ok(error) = broke.try_recv() {
                            break error;
                        }
                    }
                }
                Err(error) => error,
            };
            if !told {
                told = true;
                out.trouble(which.trouble(&problem));
            }
            if ended(AGAIN) {
                return;
            }
        }
    });
    open_until
}

fn open(which: Which, desk: &Arc<Desk>, broke: Sender<cpal::Error>) -> Result<Stream, cpal::Error> {
    let host = cpal::default_host();
    let device = match which {
        Which::Microphone => host.default_input_device(),
        Which::Speakers => host.default_output_device(),
    };
    let device = device.ok_or_else(|| cpal::Error::from(ErrorKind::DeviceNotAvailable))?;
    let supported = match which {
        Which::Microphone => device.default_input_config()?,
        Which::Speakers => device.default_output_config()?,
    };
    let config = supported.config();
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(which, &device, config, desk, broke),
        SampleFormat::I16 => build::<i16>(which, &device, config, desk, broke),
        SampleFormat::I24 => build::<cpal::I24>(which, &device, config, desk, broke),
        SampleFormat::I32 => build::<i32>(which, &device, config, desk, broke),
        SampleFormat::U8 => build::<u8>(which, &device, config, desk, broke),
        _ => Err(ErrorKind::UnsupportedConfig.into()),
    }?;
    stream.play()?;
    Ok(stream)
}

fn build<T>(which: Which, device: &Device, config: StreamConfig, desk: &Arc<Desk>, broke: Sender<cpal::Error>) -> Result<Stream, cpal::Error>
where
    T: SizedSample + FromSample<i16> + Send + 'static,
    i16: FromSample<T>,
{
    let failed = move |error: cpal::Error| {
        // Another default device, a short hole and a refused priority mend themselves.
        if !matches!(error.kind(), ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied) {
            let _ = broke.send(error);
        }
    };
    let desk = desk.clone();
    let channels = usize::from(config.channels).max(1);
    let hz = config.sample_rate;
    // 10 ms of the device.
    let step = (hz / 100) as usize;
    let mut rate = AudioResampler::default();
    match which {
        Which::Microphone => {
            let mut waiting: Vec<i16> = Vec::new();
            let heard = move |data: &[T], info: &cpal::InputCallbackInfo| {
                let at = info.timestamp();
                desk.microphone_delay(at.callback.duration_since(at.capture).as_millis() as i32);
                waiting.extend(data.chunks_exact(channels).map(|all| (all.iter().map(|s| i32::from(i16::from_sample(*s))).sum::<i32>() / channels as i32) as i16));
                let whole = waiting.len() - waiting.len() % step;
                for ten in waiting[..whole].chunks_exact(step) {
                    if let Ok(samples) = rate.remix_and_resample(ten, step as u32, 1, hz, 1, RATE).try_into() {
                        desk.spoken(Box::new(samples));
                    }
                }
                waiting.drain(..whole);
            };
            device.build_input_stream(config, heard, failed, None)
        }
        Which::Speakers => {
            let mut waiting: VecDeque<i16> = VecDeque::new();
            let play = move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
                let at = info.timestamp();
                desk.speaker_delay(at.playback.duration_since(at.callback).as_millis() as i32);
                while waiting.len() < data.len() / channels {
                    waiting.extend(rate.remix_and_resample(&desk.played(), STEP as u32, 1, RATE, 1, hz));
                }
                for all in data.chunks_mut(channels) {
                    all.fill(T::from_sample(waiting.pop_front().unwrap_or(0)));
                }
            };
            device.build_output_stream(config, play, failed, None)
        }
    }
}
