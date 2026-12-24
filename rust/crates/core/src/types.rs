//! Types shared by every crate. Owned by the integrator: change only with care,
//! because `commit-bird-ai`, `commit-bird-platform` and the app depend on them.

use std::collections::BTreeMap;
use std::time::Duration;

/// The configuration environment. The Electron app used `process.env` as its
/// configuration store (`.env` values overlaid by saved settings); this is the same
/// flat key/value map.
pub type Env = BTreeMap<String, String>;

/// Operating system, for behaviour that differs by platform (shortcut normalization).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Darwin,
    Win32,
    Linux,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Platform::Darwin
        } else if cfg!(windows) {
            Platform::Win32
        } else {
            Platform::Linux
        }
    }
}

/// Which audio the user wants captured (`AUDIO_SOURCE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioSource {
    System,
    Microphone,
    Both,
}

impl AudioSource {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "microphone" => Some(Self::Microphone),
            "both" => Some(Self::Both),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Microphone => "microphone",
            Self::Both => "both",
        }
    }
}

/// The device a block of samples came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureDevice {
    /// System output (loopback): what the meeting participants say.
    System,
    /// The default microphone: what the user says.
    Microphone,
}

/// One block of captured PCM, as delivered by a device callback.
#[derive(Clone, Debug)]
pub struct AudioFrame {
    pub device: CaptureDevice,
    pub sample_rate: u32,
    pub channels: u16,
    /// Interleaved samples in [-1.0, 1.0].
    pub samples: Vec<f32>,
    /// Capture time of the first sample, measured from the start of the capture session
    /// on a clock shared by every device in the session.
    pub at: Duration,
}

/// OS credential storage for API keys (`AGENT_API_KEY`, `STT_PROVIDER_API_KEY`).
pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn delete(&self, key: &str) -> Result<(), String>;
}

/// In-memory secret store for tests and for running without OS storage.
#[derive(Default)]
pub struct MemorySecretStore(std::sync::Mutex<BTreeMap<String, String>>);

impl SecretStore for MemorySecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().map_err(|e| e.to_string())?.get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.insert(key.into(), value.into());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.remove(key);
        Ok(())
    }
}

/// Window or display rectangle in desktop units (points on macOS, physical pixels on Windows).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Lets `Duration` be used in frame arithmetic without importing it everywhere.
pub fn samples_to_duration(samples: usize, sample_rate: u32) -> Duration {
    Duration::from_secs_f64(samples as f64 / sample_rate as f64)
}
