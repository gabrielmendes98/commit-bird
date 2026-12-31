//! ScreenCaptureKit delivers independent, timestamped PCM blocks through the bundled helper.
use super::*;
use commit_bird_core::paths::native_helper;
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Read};
use std::os::fd::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::time::Instant;

const SYSTEM_ID: &str = "screen-capture-kit:system";
const RATE: u32 = 48_000;
const CHANNELS: u16 = 2;
const START_TIMEOUT: Duration = Duration::from_secs(20);
const STOP_TIMEOUT: Duration = Duration::from_secs(1);
const INVENTORY_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_INVENTORY_BYTES: usize = 1024 * 1024;
const MAX_ERROR_BYTES: usize = 16 * 1024;
const MAX_HEADER_BYTES: u64 = 128;
const MAX_PCM_BYTES: usize = 2 * 1024 * 1024;

/// Drain each helper pipe independently. After the child exits, consume any
/// remaining data without waiting on an inherited pipe that may never close.
struct HelperPipe<R> {
    pipe: R,
    exited: Arc<AtomicBool>,
    after_exit: usize,
}

impl<R> HelperPipe<R> {
    fn new(pipe: R, exited: Arc<AtomicBool>) -> Self {
        Self {
            pipe,
            exited,
            after_exit: 0,
        }
    }
}

impl<R: Read + AsRawFd> Read for HelperPipe<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        loop {
            let exited = self.exited.load(Ordering::Acquire);
            if exited && self.after_exit >= 64 * 1024 {
                return Ok(0);
            }
            let mut fd = libc::pollfd {
                fd: self.pipe.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let ready = unsafe { libc::poll(&mut fd, 1, if exited { 0 } else { 50 }) };
            if ready == 0 {
                if exited {
                    return Ok(0);
                }
                continue;
            }
            if ready < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            // Each pipe has one reader. A ready pipe's read returns available
            // bytes (or EOF), rather than waiting to fill the whole buffer.
            let read = self.pipe.read(bytes)?;
            if exited {
                self.after_exit += read;
            }
            return Ok(read);
        }
    }
}

/// Limit diagnostic memory while continuing to drain the pipe, so a verbose
/// helper cannot block on stderr or grow the app's memory without bound.
fn read_limited(mut pipe: impl Read, limit: usize) -> io::Result<(Vec<u8>, bool)> {
    let mut result = Vec::new();
    let mut buffer = [0; 8192];
    let mut truncated = false;
    loop {
        let count = pipe.read(&mut buffer)?;
        if count == 0 {
            return Ok((result, truncated));
        }
        let keep = count.min(limit.saturating_sub(result.len()));
        result.extend_from_slice(&buffer[..keep]);
        truncated |= keep < count;
    }
}

fn diagnostic(bytes: &[u8], truncated: bool) -> String {
    let mut text = String::from_utf8_lossy(bytes).trim().to_string();
    if truncated {
        text.push_str("\n[helper output truncated]");
    }
    text
}

/// The same uptime clock used by ScreenCaptureKit's CMClockGetHostTimeClock.
pub(super) fn qpc_now_ns() -> u128 {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { libc::clock_gettime(libc::CLOCK_UPTIME_RAW, &mut now) };
    now.tv_sec as u128 * 1_000_000_000 + now.tv_nsec as u128
}

fn system_endpoint() -> Endpoint {
    Endpoint {
        id: SYSTEM_ID.into(),
        name: "System audio (all applications)".into(),
    }
}

fn parse_inventory(bytes: &[u8]) -> Result<Inventory, String> {
    fn endpoint(value: &Value) -> Option<Endpoint> {
        Some(Endpoint {
            id: value.get("id")?.as_str()?.into(),
            name: value.get("name")?.as_str()?.into(),
        })
    }
    let json: Value =
        serde_json::from_slice(bytes).map_err(|e| format!("Could not read audio devices: {e}"))?;
    let mut microphones: Vec<_> = json
        .get("microphones")
        .and_then(Value::as_array)
        .ok_or("Could not read audio devices.")?
        .iter()
        .filter_map(endpoint)
        .collect();
    let default = json.get("default").and_then(endpoint);
    if let Some(mic) = &default
        && !microphones.iter().any(|e| e.id == mic.id)
    {
        microphones.push(mic.clone());
    }
    let system = system_endpoint();
    Ok(Inventory {
        defaults: Selection {
            microphone: default,
            system: Some(system.clone()),
        },
        available: Devices {
            microphone: microphones,
            system: vec![system],
        },
    })
}

pub(super) fn inventory() -> Result<Inventory, String> {
    let child = Command::new(native_helper("audio-capture")?)
        .env_clear().envs(commit_bird_core::child_env::native_environment())
        .arg("--inventory")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not enumerate macOS audio devices: {e}"))?;
    inventory_from(child, INVENTORY_TIMEOUT)
}

fn inventory_from(mut child: Child, timeout: Duration) -> Result<Inventory, String> {
    let exited = Arc::new(AtomicBool::new(false));
    let stdout = HelperPipe::new(child.stdout.take().expect("piped stdout"), exited.clone());
    let stderr = HelperPipe::new(child.stderr.take().expect("piped stderr"), exited.clone());
    let output = std::thread::spawn(move || read_limited(stdout, MAX_INVENTORY_BYTES));
    let errors = std::thread::spawn(move || read_limited(stderr, MAX_ERROR_BYTES));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => break Err("Timed out enumerating macOS audio devices.".to_string()),
            Err(e) => break Err(format!("Could not enumerate macOS audio devices: {e}")),
        }
    };
    if status.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    exited.store(true, Ordering::Release);
    let output = output.join();
    let errors = errors.join();
    if !status?.success() {
        let text = errors
            .ok()
            .and_then(Result::ok)
            .map_or_else(String::new, |(bytes, truncated)| {
                diagnostic(&bytes, truncated)
            });
        return Err(format!("Could not enumerate macOS audio devices: {}", text));
    }
    let (bytes, truncated) = output
        .ok()
        .and_then(Result::ok)
        .ok_or("Could not read macOS audio devices.")?;
    if truncated {
        return Err("The macOS audio device list was too large.".into());
    }
    parse_inventory(&bytes)
}

pub(super) fn start(
    kind: CaptureDevice,
    tx: Sender<AudioFrame>,
    origin: u128,
    choice: Option<Endpoint>,
) -> Result<InputStream, String> {
    start_cancellable(kind, tx, origin, choice, &|| false)
}

pub(super) fn start_cancellable(
    kind: CaptureDevice,
    tx: Sender<AudioFrame>,
    origin: u128,
    choice: Option<Endpoint>,
    cancelled: &impl Fn() -> bool,
) -> Result<InputStream, String> {
    if cancelled() {
        return Err("Audio capture was cancelled.".into());
    }
    if kind == CaptureDevice::System
        && choice
            .as_ref()
            .is_some_and(|endpoint| endpoint.id != SYSTEM_ID)
    {
        return Err("The selected system audio source is unavailable. Choose System audio (all applications).".into());
    }
    let helper = native_helper("audio-capture")?;
    // Resolve the default once at open time and pass the same identity to the
    // helper. If enumeration fails the helper can still open the default.
    let choice = choice.or_else(|| match kind {
        CaptureDevice::Microphone => inventory().ok()?.defaults.microphone,
        CaptureDevice::System => Some(system_endpoint()),
    });
    if cancelled() { return Err("Audio capture was cancelled.".into()); }
    let name = choice
        .as_ref()
        .map(|e| e.name.clone())
        .unwrap_or_else(|| match kind {
            CaptureDevice::System => system_endpoint().name,
            CaptureDevice::Microphone => "Default microphone".into(),
        });
    let info = DeviceInfo {
        endpoint_id: choice.as_ref().map(|d| d.id.clone()),
        device: kind,
        name,
        sample_rate: RATE,
        channels: CHANNELS,
        sample_format: "i16".into(),
    };
    let mut command = Command::new(helper);
    command.env_clear().envs(commit_bird_core::child_env::native_environment());
    command.arg("--frames").env(
        "AUDIO_SOURCE",
        match kind {
            CaptureDevice::System => "system",
            CaptureDevice::Microphone => "microphone",
        },
    );
    if kind == CaptureDevice::Microphone
        && let Some(endpoint) = choice
    {
        command.arg(endpoint.id);
    }
    let child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start macOS audio capture: {error}"))?;
    let shared = Arc::new(Shared::default());
    let (ready, readiness) = mpsc::channel();
    let (stop_tx, stop_rx) = mpsc::channel();
    let thread_shared = shared.clone();
    let thread =
        std::thread::spawn(move || run(child, tx, origin, kind, thread_shared, ready, stop_rx));
    let deadline = Instant::now() + START_TIMEOUT;
    let error = loop {
        if cancelled() {
            break "Audio capture was cancelled.".into();
        }
        if Instant::now() >= deadline {
            break "Timed out starting macOS audio capture. Check Screen Recording and Microphone permissions in System Settings.".into();
        }
        match readiness.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(())) => {
                return Ok(InputStream {
                    stop_tx: Some(stop_tx),
                    thread: Some(thread),
                    shared,
                    info,
                });
            }
            Ok(Err(message)) => break message,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break "macOS audio capture stopped unexpectedly.".into();
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    };
    drop(stop_tx);
    let _ = thread.join();
    Err(error)
}

fn run(
    mut child: Child,
    tx: Sender<AudioFrame>,
    origin: u128,
    kind: CaptureDevice,
    shared: Arc<Shared>,
    ready: mpsc::Sender<Result<(), String>>,
    stop: mpsc::Receiver<()>,
) {
    let exited = Arc::new(AtomicBool::new(false));
    let stdout = HelperPipe::new(child.stdout.take().expect("piped stdout"), exited.clone());
    let stderr = HelperPipe::new(child.stderr.take().expect("piped stderr"), exited.clone());
    let errors = std::thread::spawn(move || read_limited(stderr, MAX_ERROR_BYTES));
    let frame_shared = shared.clone();
    let frame_ready = ready.clone();
    let reader = std::thread::spawn(move || {
        let mut stream = BufReader::new(stdout);
        if read_header(&mut stream)?.as_deref().map(str::trim) != Some("RECORDING") {
            return Err("The macOS audio capture helper did not start.".to_string());
        }
        let _ = frame_ready.send(Ok(()));
        while let Some(frame) = read_frame(&mut stream, kind, origin)? {
            frame_shared.deliver(frame, &tx);
        }
        Err::<(), _>("macOS audio capture stopped unexpectedly.".into())
    });
    let stopped = loop {
        if !matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            break true;
        }
        if reader.is_finished() || !matches!(child.try_wait(), Ok(None)) {
            break false;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    // EOF asks the helper to stop its SCStream. If it hangs (including a pending
    // permission prompt), reap it anyway so dropping a recording cannot hang.
    drop(child.stdin.take());
    if stopped {
        let start = Instant::now();
        while start.elapsed() < STOP_TIMEOUT && matches!(child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    if !matches!(child.try_wait(), Ok(Some(_))) {
        let _ = child.kill();
    }
    let _ = child.wait();
    exited.store(true, Ordering::Release);
    let read_error = reader.join().ok().and_then(Result::err);
    let stderr = errors
        .join()
        .ok()
        .and_then(Result::ok)
        .map_or_else(String::new, |(bytes, truncated)| {
            diagnostic(&bytes, truncated)
        });
    if !stopped {
        let message = if stderr.is_empty() {
            read_error.unwrap_or_else(|| "macOS audio capture stopped unexpectedly.".into())
        } else {
            stderr
        };
        shared.meter.disconnect();
        if let Ok(mut error) = shared.error.lock() {
            *error = Some(message.clone());
        }
        let _ = ready.send(Err(message));
    }
}

fn read_header(stream: &mut impl BufRead) -> Result<Option<String>, String> {
    let mut line = String::new();
    if stream
        .take(MAX_HEADER_BYTES + 1)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?
        == 0
    {
        return Ok(None);
    }
    if line.len() as u64 > MAX_HEADER_BYTES || !line.ends_with('\n') {
        return Err("Bad macOS audio frame header.".into());
    }
    Ok(Some(line))
}

fn read_frame(
    stream: &mut impl BufRead,
    kind: CaptureDevice,
    origin: u128,
) -> Result<Option<AudioFrame>, String> {
    let malformed = || "Bad macOS audio frame.".to_string();
    let Some(line) = read_header(stream)? else {
        return Ok(None);
    };
    let mut fields = line.split_whitespace();
    if fields.next() != Some("FRAME") {
        return Err(malformed());
    }
    let capture_ns: u128 = fields
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(malformed)?;
    let now_ns: u128 = fields
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(malformed)?;
    let size: usize = fields
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(malformed)?;
    let stride = usize::from(CHANNELS) * 2;
    if fields.next().is_some() || size == 0 || size > MAX_PCM_BYTES || !size.is_multiple_of(stride)
    {
        return Err(malformed());
    }
    let mut pcm = vec![0; size];
    stream
        .read_exact(&mut pcm)
        .map_err(|e| format!("Incomplete macOS audio frame: {e}"))?;
    let samples = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .map(|bytes| f32::from(i16::from_le_bytes(*bytes)) / 32768.)
        .collect();
    let at = frame_offset(capture_ns, now_ns, origin, size / stride, RATE);
    Ok(Some(AudioFrame {
        device: kind,
        sample_rate: RATE,
        channels: CHANNELS,
        samples,
        at,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_frame_preserves_timestamp_and_pcm() {
        let mut packet = b"FRAME 1010000000 1020000000 4\n".to_vec();
        packet.extend_from_slice(&[0, 128, 0, 64]);
        let mut input = BufReader::new(packet.as_slice());
        let frame = read_frame(&mut input, CaptureDevice::System, 1_000_000_000)
            .unwrap()
            .unwrap();
        assert_eq!(frame.at, Duration::from_millis(10));
        assert_eq!(frame.samples, [-1., 0.5]);
        assert!(
            read_frame(&mut input, CaptureDevice::System, 0)
                .unwrap()
                .is_none()
        );
        assert!(read_frame(&mut b"FRAME 0 0 5\n".as_slice(), CaptureDevice::System, 0).is_err());
    }

    #[test]
    fn system_scope_and_default_mic_are_explicit() {
        let devices = parse_inventory(br#"{"microphones":[{"id":"one","name":"Mic"}],"default":{"id":"default","name":"Other Mic"}}"#).unwrap();
        assert_eq!(devices.available.microphone.len(), 2);
        assert_eq!(devices.defaults.microphone.unwrap().id, "default");
        assert_eq!(devices.available.system, vec![system_endpoint()]);
        let no_mic = parse_inventory(br#"{"microphones":[],"default":null}"#).unwrap();
        assert!(no_mic.defaults.microphone.is_none());
        assert!(no_mic.available.microphone.is_empty());
        assert!(parse_inventory(b"{}").is_err());
    }

    type FakeCapture = (
        Sender<()>,
        JoinHandle<()>,
        mpsc::Receiver<Result<(), String>>,
        mpsc::Receiver<AudioFrame>,
        Arc<Shared>,
    );

    fn fake_capture(script: &str) -> FakeCapture {
        let child = Command::new("/bin/sh")
            .args(["-c", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (stop, stopped) = mpsc::channel();
        let (ready, readiness) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Shared::default());
        shared.active.store(true, Ordering::Release);
        let state = shared.clone();
        let thread = std::thread::spawn(move || {
            run(
                child,
                tx,
                1_000_000_000,
                CaptureDevice::System,
                state,
                ready,
                stopped,
            )
        });
        (stop, thread, readiness, rx, shared)
    }

    #[test]
    fn ready_frame_and_eof_shutdown_without_hardware() {
        let (stop, thread, ready, frames, shared) = fake_capture(
            "printf 'RECORDING\\nFRAME 1010000000 1020000000 4\\n\\000\\200\\000\\100'; read stop",
        );
        assert_eq!(ready.recv_timeout(Duration::from_secs(3)).unwrap(), Ok(()));
        let frame = frames.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(frame.samples, [-1., 0.5]);
        drop(stop);
        thread.join().unwrap();
        assert_eq!(shared.frames.load(Ordering::Relaxed), 1);
        assert!(shared.error.lock().unwrap().is_none());
    }

    #[test]
    fn startup_failure_reports_helper_stderr() {
        let (_stop, thread, ready, _frames, shared) =
            fake_capture("printf 'Permission denied\\n' >&2; exit 2");
        assert_eq!(
            ready.recv_timeout(Duration::from_secs(3)).unwrap(),
            Err("Permission denied".into())
        );
        thread.join().unwrap();
        assert!(shared.meter.read().disconnected);
        assert_eq!(
            shared.error.lock().unwrap().as_deref(),
            Some("Permission denied")
        );
    }

    #[test]
    fn dropping_before_ready_reaps_waiting_helper() {
        let (stop, thread, _ready, _frames, shared) = fake_capture("read stop");
        drop(stop);
        thread.join().unwrap();
        assert!(shared.error.lock().unwrap().is_none());
    }

    #[test]
    fn helper_ignoring_eof_is_killed_and_reaped() {
        let (stop, thread, ready, _frames, shared) =
            fake_capture("printf 'RECORDING\\n'; exec /bin/sleep 60");
        assert_eq!(ready.recv_timeout(Duration::from_secs(3)).unwrap(), Ok(()));
        let started = Instant::now();
        drop(stop);
        thread.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(shared.error.lock().unwrap().is_none());
    }

    #[test]
    fn inventory_times_out_without_a_reply() {
        let child = Command::new("/bin/sleep")
            .arg("60")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let result = inventory_from(child, Duration::from_millis(30));
        assert_eq!(
            result.unwrap_err(),
            "Timed out enumerating macOS audio devices."
        );
    }

    #[test]
    fn pipe_limits_header_and_diagnostic_memory() {
        let header = vec![b'x'; 4096];
        assert!(read_header(&mut header.as_slice()).is_err());
        let (bounded, truncated) = read_limited(header.as_slice(), 16).unwrap();
        assert_eq!(bounded.len(), 16);
        assert!(truncated);
    }
}
