//! Audio capture. macOS streams from `native/audio-capture/main.swift` via
//! ScreenCaptureKit, and Windows uses WASAPI through cpal.
//!
//! On Windows (WASAPI, through cpal) `System` is a loopback capture of the default render device
//! (what the meeting participants say) and `Microphone` the default capture device. `Both` opens
//! the two. Unlike ScreenCaptureKit, the app's own audio is not excluded (it plays none).
//!
//! Frames are delivered as the devices produce them, in the device's own rate and channel count
//! (the `commit-bird-ai` mixer resamples). [`AudioFrame::at`] is the capture time of the frame's first
//! sample measured from the start of the session on one clock shared by both devices (the
//! performance counter WASAPI timestamps with). While audio capture is running a silent render
//! stream keeps the output device active, because WASAPI loopback delivers no packets at all
//! while nothing plays; with it, system audio arrives as one continuous stream (as
//! ScreenCaptureKit's did), silence included.
//!
//! `start_capture` can be called from any thread: it spawns a thread that owns the streams.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use commit_bird_core::{AudioFrame, AudioSource, CaptureDevice};

/// Swift `CaptureError.noAudio`, Windows wording: for when a session ends without any frame.
#[cfg(not(target_os = "macos"))]
pub const NO_AUDIO_MESSAGE: &str =
    "No audio reached the capture. Check the selected source and its Windows privacy setting.";
#[cfg(target_os = "macos")]
pub const NO_AUDIO_MESSAGE: &str =
    "No audio reached the capture. Check the selected source and its macOS permission.";

/// Swift `CaptureError.microphoneDenied`, Windows wording.
#[cfg(not(target_os = "macos"))]
pub const MICROPHONE_DENIED_MESSAGE: &str =
    "Microphone access is unavailable. Allow desktop apps in Windows Settings → Privacy → Microphone.";
#[cfg(target_os = "macos")]
pub const MICROPHONE_DENIED_MESSAGE: &str =
    "Microphone access is unavailable. Allow Commit Bird in Privacy & Security → Microphone.";

/// A capture timestamp further than this from the callback time is treated as bogus
/// (`abs(presentation - now) < 2` in `main.swift` `mix`).
pub const MAX_TIMESTAMP_SKEW: Duration = Duration::from_secs(2);

/// Offset of a frame's first sample from the session origin. All arguments are nanoseconds on
/// the same clock; `now_ns` is when the block reached the callback. When the device's capture
/// timestamp is plausible (not before the session started, and within [`MAX_TIMESTAMP_SKEW`] of
/// `now_ns`) it is used; otherwise the frame is assumed to have just ended (`now - duration`), as
/// `main.swift` does. Times before the origin clamp to zero.
///
/// WASAPI stamps the first packet after `Start` (device position 0) with a time from before the
/// stream started; the origin check catches that.
pub fn frame_offset(capture_ns: u128, now_ns: u128, origin_ns: u128, frames: usize, sample_rate: u32) -> Duration {
    let duration_ns = if sample_rate == 0 { 0 } else { frames as u128 * 1_000_000_000 / u128::from(sample_rate) };
    let plausible = capture_ns != 0
        && capture_ns >= origin_ns
        && capture_ns.abs_diff(now_ns) < MAX_TIMESTAMP_SKEW.as_nanos();
    let first = if plausible {
        capture_ns
    } else {
        now_ns.saturating_sub(duration_ns)
    };
    let offset = first.saturating_sub(origin_ns);
    Duration::new((offset / 1_000_000_000) as u64, (offset % 1_000_000_000) as u32)
}

/// A device opened by a capture session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    /// Identity of the endpoint actually opened, even when the caller selected
    /// the OS default. Never serialize this as part of a support report.
    pub endpoint_id: Option<String>,
    pub device: CaptureDevice,
    pub name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub sample_format: String,
}

/// Stable endpoint identities. An absent selection follows the Windows default
/// when the stream is opened. Never silently fall back from an explicit choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Devices<T> {
    pub microphone: T,
    pub system: T,
}

impl<T> Devices<T> {
    pub fn get(&self, kind: CaptureDevice) -> &T {
        match kind {
            CaptureDevice::System => &self.system,
            CaptureDevice::Microphone => &self.microphone,
        }
    }

    pub fn set(&mut self, kind: CaptureDevice, value: T) {
        match kind {
            CaptureDevice::System => self.system = value,
            CaptureDevice::Microphone => self.microphone = value,
        }
    }
}

pub type Selection = Devices<Option<Endpoint>>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub defaults: Selection,
    pub available: Devices<Vec<Endpoint>>,
}

/// Enumerating devices doesn't start a stream. Call off the UI thread.
pub fn inventory() -> Result<Inventory, String> {
    #[cfg(debug_assertions)]
    if synthetic_inputs() {
        let mic = Endpoint { id:"test-mic".into(), name:"Test microphone".into() };
        let system = Endpoint { id:"test-system".into(), name:"Test output".into() };
        return Ok(Inventory {
            defaults: Selection { microphone:Some(mic.clone()), system:Some(system.clone()) },
            available: Devices { microphone:vec![mic], system:vec![system] },
        });
    }
    imp::inventory()
}

pub fn enabled(source: AudioSource, kind: CaptureDevice) -> bool {
    match kind {
        CaptureDevice::System => source != AudioSource::Microphone,
        CaptureDevice::Microphone => source != AudioSource::System,
    }
}

mod signal;
pub use signal::{InputMeter, Reading};

/// Separate owners allow a failed mic to be replaced without closing loopback.
/// All streams (including replacements) use the original session clock.
pub struct CaptureHandle {
    origin: u128,
    tx: Option<Sender<AudioFrame>>,
    streams: Vec<InputStream>,
    devices: Vec<DeviceInfo>,
    selection: Selection,
    delivered: u64,
    stopped_error: Option<String>,
}

struct InputStream {
    stop_tx: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
    shared: Arc<Shared>,
    info: DeviceInfo,
}

#[derive(Default)]
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
struct Shared {
    error: Mutex<Option<String>>,
    frames: AtomicU64,
    meter: InputMeter,
    active: std::sync::atomic::AtomicBool,
}

#[cfg(any(windows, target_os = "macos", test))]
impl Shared {
    fn deliver(&self, frame: AudioFrame, tx: &Sender<AudioFrame>) {
        if !self.active.load(Ordering::Acquire) { return; }
        self.meter.observe(&frame);
        self.frames.fetch_add(1, Ordering::Relaxed);
        let _ = tx.send(frame);
    }
}

impl Drop for InputStream {
    fn drop(&mut self) {
        drop(self.stop_tx.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl CaptureHandle {
    /// Close every native stream before the final cut. Keep the channel alive
    /// until the speech worker has drained pre-stop frames, so an intentional
    /// stop cannot be mistaken for a device failure.
    pub fn stop_inputs(&mut self) {
        for stream in &self.streams {
            stream.shared.active.store(false, Ordering::Release);
        }
        self.delivered = self.frames_delivered();
        self.stopped_error = self.error();
        self.streams.clear();
    }

    pub fn stop(&mut self) {
        self.stop_inputs();
        self.tx = None;
    }

    pub fn devices(&self) -> &[DeviceInfo] { &self.devices }

    pub fn input(&self, kind: CaptureDevice) -> Option<InputMeter> {
        self.streams.iter().find(|s| s.info.device == kind).map(|s| s.shared.meter.clone())
    }

    /// Off-screen regression input. Only the disposable debug capture has
    /// simulated endpoints. Never write to an actual device or the speech queue.
    #[cfg(debug_assertions)]
    pub fn simulate_meter(&self, kind: CaptureDevice, level: Option<f32>) {
        if !synthetic_inputs() { return }
        let Some(input) = self.input(kind) else { return };
        if let Some(level) = level {
            input.observe(&AudioFrame { device: kind, sample_rate: 16_000, channels: 1, samples: vec![level; 1600], at: Default::default() });
        } else {
            input.disconnect();
        }
    }

    pub fn error(&self) -> Option<String> {
        self.stopped_error.clone().or_else(|| self.streams.iter().find_map(|s| s.shared.error.lock().ok()?.clone()))
    }

    pub fn frames_delivered(&self) -> u64 {
        self.delivered + self.streams.iter().map(|s| s.shared.frames.load(Ordering::Relaxed)).sum::<u64>()
    }

    /// Open replacements first. On failure the original routes and active
    /// streams remain intact. Newly opened streams are muted until commit.
    pub fn switch(&mut self, source: AudioSource, selection: &Selection, retry: Option<CaptureDevice>) -> Result<(), String> {
        // Isolated desktop tests feed samples via the automation channel.
        // Opening or changing routes in these tests must never touch real audio.
        #[cfg(debug_assertions)]
        if synthetic_inputs() {
            return self.switch_with(source, selection, retry, |device, _, _, _| Ok(InputStream {
                stop_tx: None, thread: None, shared: Arc::default(),
                info: DeviceInfo { device, endpoint_id: None, name: "Test audio".into(), sample_rate: 16000, channels: 1, sample_format: "f32".into() },
            }));
        }
        self.switch_with(source, selection, retry, imp::start)
    }

    fn switch_with(&mut self, source: AudioSource, selection: &Selection, retry: Option<CaptureDevice>,
                   mut open: impl FnMut(CaptureDevice, Sender<AudioFrame>, u128, Option<Endpoint>) -> Result<InputStream, String>) -> Result<(), String> {
        let tx = self.tx.as_ref().ok_or("Audio capture has stopped.")?;
        let mut opened = Vec::new();
        for kind in [CaptureDevice::System, CaptureDevice::Microphone] {
            if !enabled(source, kind) { continue; }
            if retry != Some(kind) && self.selection.get(kind) == selection.get(kind)
                && self.streams.iter().any(|s| s.info.device == kind) { continue; }
            opened.push(open(kind, tx.clone(), self.origin, selection.get(kind).clone())?);
        }
        self.streams.retain(|s| {
            let kind = s.info.device;
            let keep = enabled(source, kind) && !opened.iter().any(|new| new.info.device == kind);
            if !keep {
                s.shared.active.store(false, Ordering::Release);
                self.delivered += s.shared.frames.load(Ordering::Relaxed);
            }
            keep
        });
        for stream in opened {
            stream.shared.active.store(true, Ordering::Release);
            self.streams.push(stream);
        }
        self.selection = selection.clone();
        self.devices = self.streams.iter().map(|s| s.info.clone()).collect();
        Ok(())
    }
}

pub fn synthetic_inputs() -> bool {
    cfg!(debug_assertions) && std::env::var_os("COMMIT_BIRD_DATA_DIR").is_some()
        && std::env::var_os("COMMIT_BIRD_AUTOMATION").is_some()
        && std::env::var("COMMIT_BIRD_TEST_AUDIO").as_deref() == Ok("synthetic")
}

pub fn start_selected(source: AudioSource, selection: &Selection, tx: Sender<AudioFrame>) -> Result<CaptureHandle, String> {
    let mut capture = empty_capture(tx);
    capture.switch(source, selection, None)?;
    Ok(capture)
}

fn empty_capture(tx: Sender<AudioFrame>) -> CaptureHandle {
    CaptureHandle {
        origin: imp::qpc_now_ns(), tx: Some(tx), streams: Vec::new(), devices: Vec::new(),
        selection: Selection::default(), delivered: 0, stopped_error: None,
    }
}

/// Let the desktop cancel an in-progress native permission prompt without waiting
/// for the helper's startup timeout. No streams are published until all are ready.
#[cfg(target_os = "macos")]
pub fn start_selected_cancellable(source: AudioSource, selection: &Selection, tx: Sender<AudioFrame>, cancelled: impl Fn() -> bool) -> Result<CaptureHandle, String> {
    if synthetic_inputs() {
        return start_selected(source, selection, tx);
    }
    let mut capture = empty_capture(tx);
    capture.switch_with(source, selection, None, |kind, tx, origin, endpoint| {
        imp::start_cancellable(kind, tx, origin, endpoint, &cancelled)
    })?;
    if cancelled() { return Err("Audio capture was cancelled.".into()); }
    Ok(capture)
}

pub fn start_capture(source: AudioSource, tx: Sender<AudioFrame>) -> Result<CaptureHandle, String> {
    start_selected(source, &Selection::default(), tx)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample};
    use std::sync::mpsc;

    use crate::permissions::{PermissionStatus, microphone_status};

    /// Nanoseconds on the performance-counter clock, scaled exactly like cpal's WASAPI
    /// `StreamInstant`s (100 ns units, then nanoseconds).
    pub(super) fn qpc_now_ns() -> u128 {
        use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
        let mut counter = 0i64;
        let mut frequency = 0i64;
        unsafe {
            let _ = QueryPerformanceCounter(&mut counter);
            let _ = QueryPerformanceFrequency(&mut frequency);
        }
        if frequency <= 0 {
            return 0;
        }
        counter as u128 * 10_000_000 / frequency as u128 * 100
    }

    pub(super) fn start(kind: CaptureDevice, tx: Sender<AudioFrame>, origin: u128, choice: Option<Endpoint>) -> Result<InputStream, String> {
        if kind == CaptureDevice::Microphone
            && matches!(microphone_status(), PermissionStatus::Denied | PermissionStatus::Restricted)
        {
            return Err(MICROPHONE_DENIED_MESSAGE.into());
        }
        let shared = Arc::new(Shared::default());
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<DeviceInfo, String>>(1);
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let thread_shared = shared.clone();
        let thread = std::thread::Builder::new()
            .name("commit-bird-audio-capture".into())
            .spawn(move || run(kind, tx, origin, choice, thread_shared, ready_tx, stop_rx))
            .map_err(|e| format!("Could not start audio capture: {e}"))?;
        match ready_rx.recv() {
            Ok(Ok(info)) => Ok(InputStream { stop_tx: Some(stop_tx), thread: Some(thread), shared, info }),
            Ok(Err(message)) => {
                let _ = thread.join();
                Err(message)
            }
            Err(_) => {
                let _ = thread.join();
                Err("Audio capture stopped unexpectedly.".into())
            }
        }
    }

    fn run(
        kind: CaptureDevice,
        tx: Sender<AudioFrame>,
        origin: u128,
        choice: Option<Endpoint>,
        shared: Arc<Shared>,
        ready: mpsc::SyncSender<Result<DeviceInfo, String>>,
        stop: mpsc::Receiver<()>,
    ) {
        let opened = open(kind, choice, origin, &tx, &shared);
        drop(tx);
        let (streams, devices) = match opened {
            Ok(opened) => opened,
            Err(message) => {
                let _ = ready.send(Err(message));
                return;
            }
        };
        for stream in &streams {
            if let Err(e) = stream.play() {
                let _ = ready.send(Err(format!("Could not start audio capture: {e}")));
                return;
            }
        }
        let _ = ready.send(Ok(devices));
        // Block until `stop()` / drop of the handle drops the sender.
        let _ = stop.recv();
        for stream in &streams {
            let _ = stream.pause();
        }
        drop(streams);
    }

    type Opened = (Vec<cpal::Stream>, DeviceInfo);

    fn endpoint(device: &cpal::Device) -> Option<Endpoint> {
        Some(Endpoint { id: device.id().ok()?.to_string(), name: device_name(device) })
    }

    pub fn inventory() -> Result<Inventory, String> {
        let host = cpal::default_host();
        let defaults = Selection {
            microphone: host.default_input_device().as_ref().and_then(endpoint),
            system: host.default_output_device().as_ref().and_then(endpoint),
        };
        let available = Devices {
            microphone: host.input_devices().map_err(|e| e.to_string())?.filter_map(|d| endpoint(&d)).collect(),
            system: host.output_devices().map_err(|e| e.to_string())?.filter_map(|d| endpoint(&d)).collect(),
        };
        Ok(Inventory { defaults, available })
    }

    fn open(kind: CaptureDevice, choice: Option<Endpoint>, origin: u128, tx: &Sender<AudioFrame>, shared: &Arc<Shared>) -> Result<Opened, String> {
        let host = cpal::default_host();
        let loopback = kind == CaptureDevice::System;
        let is_default = choice.is_none();
        let device = if let Some(choice) = choice {
            let mut list = if loopback { host.output_devices() } else { host.input_devices() }.map_err(|e| e.to_string())?;
            list.find(|device| device.id().is_ok_and(|id| id.to_string() == choice.id))
                .ok_or_else(|| format!("{} is unavailable. Choose another audio device.", choice.name))?
        } else if loopback {
            host.default_output_device().ok_or("No audio output device is available to capture.")?
        } else {
            host.default_input_device().ok_or("No microphone is available. Connect one or choose System audio.")?
        };
        let (device, (stream, info)) = activate(
            device,
            is_default,
            |default| host.device_by_id(&default.id().ok()?),
            |d| open_input(d, loopback, kind, origin, tx, shared),
        )
        .map_err(|e| start_error(kind, e))?;
        let mut streams = vec![stream];
        if loopback && let Ok(keep_alive) = silent_output(&device) {
            streams.push(keep_alive);
        }
        Ok((streams, info))
    }

    // WASAPI uses ActivateAudioInterfaceAsync for the virtual default. Windows can
    // reject it with RPC_E_CHANGED_MODE. Retry once via IMMDevice::Activate on
    // the same endpoint. Successful virtual opens keep automatic rerouting.
    fn activate<D, T>(
        device: D,
        is_default: bool,
        resolve: impl FnOnce(&D) -> Option<D>,
        mut open: impl FnMut(&D) -> Result<T, cpal::Error>,
    ) -> Result<(D, T), cpal::Error> {
        match open(&device) {
            Ok(stream) => Ok((device, stream)),
            Err(error) if is_default && changed_mode(&error) => {
                let endpoint = resolve(&device).ok_or(error)?;
                let stream = open(&endpoint)?;
                Ok((endpoint, stream))
            }
            Err(error) => Err(error),
        }
    }

    fn changed_mode(error: &cpal::Error) -> bool {
        use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
        // cpal 0.18 wraps the HRESULT as an io::Error in its context message.
        // Match only the numeric OS error suffix, independent of the Windows language.
        error.kind() == cpal::ErrorKind::BackendError
            && error.message().is_some_and(|m| m.ends_with(&format!("(os error {})", RPC_E_CHANGED_MODE.0)))
    }

    fn device_name(device: &cpal::Device) -> String {
        device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "Unknown device".into())
    }

    fn start_error(kind: CaptureDevice, error: cpal::Error) -> String {
        if kind == CaptureDevice::Microphone && error.kind() == cpal::ErrorKind::PermissionDenied {
            return MICROPHONE_DENIED_MESSAGE.into();
        }
        let what = match kind {
            CaptureDevice::System => "system audio",
            CaptureDevice::Microphone => "the microphone",
        };
        format!("Could not capture {what}: {error}")
    }

    fn open_input(
        device: &cpal::Device,
        loopback: bool,
        kind: CaptureDevice,
        origin: u128,
        tx: &Sender<AudioFrame>,
        shared: &Arc<Shared>,
    ) -> Result<(cpal::Stream, DeviceInfo), cpal::Error> {
        let supported = if loopback { device.default_output_config() } else { device.default_input_config() }?;
        let config = supported.config();
        let format = supported.sample_format();
        let info = DeviceInfo {
            device: kind,
            endpoint_id: device.id().ok().map(|id| id.to_string()),
            name: device_name(device),
            sample_rate: config.sample_rate,
            channels: config.channels,
            sample_format: format.to_string(),
        };
        let stream = match format {
            SampleFormat::F32 => build::<f32>(device, config, kind, origin, tx, shared),
            SampleFormat::F64 => build::<f64>(device, config, kind, origin, tx, shared),
            SampleFormat::I8 => build::<i8>(device, config, kind, origin, tx, shared),
            SampleFormat::I16 => build::<i16>(device, config, kind, origin, tx, shared),
            SampleFormat::I24 => build::<cpal::I24>(device, config, kind, origin, tx, shared),
            SampleFormat::I32 => build::<i32>(device, config, kind, origin, tx, shared),
            SampleFormat::U8 => build::<u8>(device, config, kind, origin, tx, shared),
            SampleFormat::U16 => build::<u16>(device, config, kind, origin, tx, shared),
            other => return Err(cpal::Error::with_message(cpal::ErrorKind::UnsupportedConfig, format!("Unsupported audio sample format {other}."))),
        }?;
        Ok((stream, info))
    }

    fn build<T>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        kind: CaptureDevice,
        origin: u128,
        tx: &Sender<AudioFrame>,
        shared: &Arc<Shared>,
    ) -> Result<cpal::Stream, cpal::Error>
    where
        T: SizedSample,
        f32: FromSample<T>,
    {
        let tx = tx.clone();
        let rate = config.sample_rate;
        let channels = config.channels;
        let data_shared = shared.clone();
        let error_shared = shared.clone();
        device.build_input_stream(
            config,
            move |data: &[T], info: &cpal::InputCallbackInfo| {
                if data.is_empty() || channels == 0 {
                    return;
                }
                // "Now" from the performance counter directly: the stream clock's own callback
                // stamp is stale on the first packet, like its capture stamp.
                let now = qpc_now_ns();
                let frames = data.len() / usize::from(channels);
                let at = frame_offset(info.timestamp().capture.as_nanos(), now, origin, frames, rate);
                let samples = data.iter().map(|&s| s.to_sample::<f32>()).collect();
                data_shared.deliver(AudioFrame { device: kind, sample_rate: rate, channels, samples, at }, &tx);
            },
            move |error: cpal::Error| record_error(&error_shared, kind, error),
            None,
        )
    }

    fn record_error(shared: &Shared, kind: CaptureDevice, error: cpal::Error) {
        use cpal::ErrorKind::*;
        // Rerouting to a new default device, glitches and refused realtime priority are not fatal.
        if matches!(error.kind(), DeviceChanged | Xrun | RealtimeDenied) {
            return;
        }
        shared.meter.disconnect();
        if let Ok(mut slot) = shared.error.lock() {
            slot.get_or_insert_with(|| start_error(kind, error));
        }
    }

    /// A render stream that plays nothing (cpal pre-fills output buffers with silence).
    fn silent_output(device: &cpal::Device) -> Result<cpal::Stream, cpal::Error> {
        let supported = device.default_output_config()?;
        device.build_output_stream_raw(
            supported.config(),
            supported.sample_format(),
            |_data: &mut cpal::Data, _info: &cpal::OutputCallbackInfo| {},
            |_error| {},
            None,
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use cpal::{Error, ErrorKind};
        use windows::Win32::Foundation::RPC_E_CHANGED_MODE;

        // Exercise the actual cpal conversion of a Windows error, without needing hardware.
        fn mode_error() -> Error {
            let cause = Error::from(windows::core::Error::from_hresult(RPC_E_CHANGED_MODE));
            Error::with_message(cause.kind(), format!("Failed to get audio client: {cause}"))
        }

        #[test]
        fn changed_mode_retries_only_the_resolved_default_endpoint() {
            for (default, endpoint) in [("default input", "mic"), ("default output", "speakers")] {
                let mut attempts = Vec::new();
                let (opened, stream) = activate(
                    default,
                    true,
                    |d| {
                        assert_eq!(*d, default);
                        Some(endpoint)
                    },
                    |d| {
                        attempts.push(*d);
                        if *d == default { Err(mode_error()) } else { Ok("stream") }
                    },
                )
                .unwrap();
                assert_eq!(attempts, [default, endpoint]);
                assert_eq!((opened, stream), (endpoint, "stream"));
            }
        }

        #[test]
        fn successful_default_and_explicit_or_unrelated_failures_never_reroute() {
            let keep = activate("default", true, |_| panic!("unexpected resolution"), |_| Ok(1)).unwrap();
            assert_eq!(keep, ("default", 1));
            for (default, error) in [
                (false, mode_error()),
                (true, Error::new(ErrorKind::PermissionDenied)),
                (true, Error::new(ErrorKind::DeviceBusy)),
                (true, Error::with_message(ErrorKind::BackendError, "Failed to get audio client: (os error -2147024891)")),
            ] {
                let expected = error.to_string();
                let mut error = Some(error);
                let result = activate("original", default, |_| panic!("unexpected resolution"), |_| Err::<(), _>(error.take().unwrap()));
                assert_eq!(result.unwrap_err().to_string(), expected);
            }
        }

        #[test]
        fn missing_endpoint_preserves_the_cause_and_a_failed_retry_stops() {
            let missing = activate("default", true, |_| None, |_| Err::<(), _>(mode_error()));
            assert!(changed_mode(&missing.unwrap_err()));
            let mut attempts = 0;
            let failed = activate("default", true, |_| Some("endpoint"), |_| {
                attempts += 1;
                Err::<(), _>(if attempts == 1 { mode_error() } else { Error::new(ErrorKind::DeviceNotAvailable) })
            });
            assert_eq!(attempts, 2);
            assert_eq!(failed.unwrap_err().kind(), ErrorKind::DeviceNotAvailable);
        }
    }
}

#[cfg(target_os = "macos")]
#[path = "audio/macos.rs"]
mod imp;

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use super::*;

    pub(super) fn qpc_now_ns() -> u128 { 0 }

    pub fn inventory() -> Result<Inventory, String> {
        Err(crate::not_supported("Audio capture"))
    }

    pub(super) fn start(_: CaptureDevice, _: Sender<AudioFrame>, _: u128, _: Option<Endpoint>) -> Result<InputStream, String> {
        Err(crate::not_supported("Audio capture"))
    }
}

/// Peak absolute sample value of interleaved samples.
pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |peak, s| peak.max(s.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u128 = 1_000_000_000;

    #[test]
    fn callbacks_keep_meters_separate_across_failed_and_successful_repairs() {
        use CaptureDevice::{Microphone, System};
        let (tx, rx) = std::sync::mpsc::channel();
        let mut capture = CaptureHandle {
            origin: 987, tx: Some(tx.clone()), streams: vec![], devices: vec![],
            selection: Selection::default(), delivered: 0, stopped_error: None,
        };
        let open = |device, _, origin, _| {
            assert_eq!(origin, 987);
            let info = DeviceInfo { device, endpoint_id: None, name: format!("{device:?}"), channels: 1, sample_rate: 16_000, sample_format: "f32".into() };
            Ok(InputStream { info, shared: Arc::default(), stop_tx: None, thread: None })
        };
        let defaults = Selection::default();
        capture.switch_with(AudioSource::Both, &defaults, None, open).unwrap();
        let endpoint = |c: &CaptureHandle, k| c.streams.iter().find(|s| s.info.device == k).unwrap().shared.clone();
        let mic = endpoint(&capture, Microphone);
        let system = endpoint(&capture, System);
        let packet = |stream: &Shared, device, amplitude| stream.deliver(AudioFrame {
            device, channels: 1, at: Duration::ZERO, sample_rate: 16_000, samples: vec![amplitude; 1600],
        }, &tx);
        let levels = |c: &CaptureHandle| (c.input(Microphone).unwrap().read().level, c.input(System).unwrap().read().level);
        packet(&mic, Microphone, 0.);
        packet(&system, System, 0.5);
        assert_eq!(levels(&capture), (0., 1.));
        assert_eq!(rx.recv().unwrap().device, Microphone);
        assert_eq!(rx.recv().unwrap().device, System);
        drop(rx); // A local check has no PCM consumer.
        packet(&mic, Microphone, 0.4);
        packet(&system, System, 0.);
        assert_eq!(levels(&capture), (1., 0.));
        let failed = capture.switch_with(AudioSource::Both, &defaults, Some(Microphone), |_,_,_,_| Err("offline".into()));
        assert!(failed.is_err());
        assert!(Arc::ptr_eq(&mic, &endpoint(&capture, Microphone)));
        capture.switch_with(AudioSource::Both, &defaults, Some(Microphone), open).unwrap();
        assert!(Arc::ptr_eq(&system, &endpoint(&capture, System)));
        packet(&mic, Microphone, 0.9); // Retired callbacks cannot contribute.
        packet(&system, System, 0.7);
        assert_eq!(levels(&capture), (0., 1.));
        capture.switch_with(AudioSource::System, &defaults, None, open).unwrap();
        assert!(capture.input(Microphone).is_none());
        capture.stop_inputs();
        packet(&system, System, 0.9); // A late callback after Pause cannot leak audio.
        assert!(capture.tx.is_some());
        assert_eq!(system.frames.load(Ordering::Relaxed), 3);
        capture.stop();
        assert!(capture.tx.is_none());
        assert_eq!(capture.frames_delivered(), 5);
    }

    #[test]
    fn uses_the_device_capture_time() {
        let origin = 100 * S;
        let at = frame_offset(101 * S + 500, 101 * S + 10_000_000, origin, 480, 48_000);
        assert_eq!(at, Duration::from_nanos(1_000_000_500));
    }

    #[test]
    fn bogus_capture_time_falls_back_to_callback_minus_duration() {
        let origin = 100 * S;
        // 480 frames at 48 kHz = 10 ms.
        let expected = Duration::from_millis(1_990);
        assert_eq!(frame_offset(0, 102 * S, origin, 480, 48_000), expected);
        assert_eq!(frame_offset(50 * S, 102 * S, origin, 480, 48_000), expected);
        assert_eq!(frame_offset(105 * S, 102 * S, origin, 480, 48_000), expected);
        // Just inside the skew window is still trusted.
        assert_eq!(frame_offset(100 * S + 1, 102 * S, origin, 480, 48_000), Duration::from_nanos(1));
    }

    #[test]
    fn capture_time_before_the_origin_is_not_trusted() {
        // The first WASAPI packet: stamped before the session began, delivered 134 ms in.
        let origin = 100 * S;
        let at = frame_offset(origin - 50_000_000, origin + 134_000_000, origin, 480, 48_000);
        assert_eq!(at, Duration::from_millis(124));
    }

    #[test]
    fn times_before_the_origin_clamp_to_zero() {
        assert_eq!(frame_offset(99 * S, 99 * S, 100 * S, 480, 48_000), Duration::ZERO);
        assert_eq!(frame_offset(0, 0, 100 * S, 480, 0), Duration::ZERO);
    }

    #[test]
    fn consecutive_blocks_line_up() {
        // Two 10 ms blocks captured back to back stay back to back on the session timeline.
        let origin = 7 * S;
        let first = frame_offset(8 * S, 8 * S + 12_000_000, origin, 441, 44_100);
        let second = frame_offset(8 * S + 10_000_000, 8 * S + 22_000_000, origin, 441, 44_100);
        assert_eq!(second - first, commit_bird_core::samples_to_duration(441, 44_100));
    }

    #[test]
    fn peak_is_absolute() {
        assert_eq!(peak(&[0.1, -0.7, 0.3]), 0.7);
        assert_eq!(peak(&[]), 0.0);
    }
}
