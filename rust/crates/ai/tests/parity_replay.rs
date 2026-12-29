//! Replays the behaviour recorded from the original TypeScript app
//! (`rust/parity/fixtures/*.json`, see `rust/parity/README.md`) against commit-bird-ai.
//!
//! Every case lands in exactly one bucket, and each test prints its counts
//! (`cargo test -p commit-bird-ai --test parity_replay -- --nocapture`):
//! - exact: the port returns the recorded output, or fails with the recorded message;
//! - mapped: exact after a fixture-wide normalization listed in [`ALLOWED`] (case `*`);
//! - allowed: a documented difference; the entry pins the port's own result;
//! - not replayable: the scenario cannot happen in the Rust API;
//! - elsewhere: replayed by `crates/core/tests/parity_replay.rs`.
//!
//! An allow-list entry that is never needed, or whose case matches exactly, fails the test.
//! Not compared, because they describe JavaScript objects rather than behaviour: request
//! `keys` (own-property order, `signal`), `hasSignal`, and `errorName` (errors cross crates
//! as messages). HTTP fakes are a raw TCP server on 127.0.0.1 that answers one scripted
//! response per connection, or drops the connection for a scripted `throw`.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use commit_bird_ai::audio::{NO_AUDIO_MESSAGE, SILENT_AUDIO_MESSAGE, assert_wav_has_audio, wav_has_audio};
use commit_bird_ai::auto_answer::{is_acknowledgment, is_interview_prompt};
use commit_bird_ai::notes::meeting_notes;
use commit_bird_ai::openai::OpenAiProvider;
use commit_bird_ai::request::{
    AgentRequest, AskInput, ChatTurn, ask_with_context_request, full_screenshot_request,
    screenshot_request,
};
use commit_bird_ai::service::{AgentProvider, AgentTarget, create_agent_provider};
use commit_bird_ai::stt::{CloudTranscriber, SttTarget};
use commit_bird_core::config::{SttProvider, read_agent_config, read_transcription_config};
use commit_bird_core::context::ContextLibrary;
use commit_bird_core::settings::output_language;
use commit_bird_core::types::Env;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

/// What the port does instead, for one allow-listed case.
#[derive(Clone, Copy, Debug)]
enum Port {
    /// Fails with exactly this message.
    Error(&'static str),
    /// Fails with a message containing this text (wording from the OS).
    ErrorContains(&'static str),
    /// Returns this JSON.
    Output(&'static str),
    /// Returns a value whose JSON contains this text.
    OutputContains(&'static str),
    /// The scenario cannot happen in the Rust API.
    NotReplayable,
    /// Fixture-wide normalization applied before an exact comparison (case `*`).
    Mapped,
}

struct Allowed {
    fixture: &'static str,
    case: &'static str,
    port: Port,
    reason: &'static str,
}

const ALLOWED: &[Allowed] = &[
    Allowed {
        fixture: "wav",
        case: "*",
        port: Port::Mapped,
        reason: "error wording changed for Windows (\"Raise the Windows volume\", default output device instead of Screen Recording and the Mac volume)",
    },
    Allowed {
        fixture: "wav",
        case: "assertWavHasAudio: 16 kHz mono 1 s silent except one 200 sample (32000 bytes)",
        port: Port::Output("null"),
        reason: "the original's byte thresholds assume 48 kHz stereo; at the header's 16 kHz mono, 32,000 bytes are 1 s, well over the 0.2 s minimum",
    },
    Allowed {
        fixture: "agent_requests",
        case: "OUTPUT_LANGUAGE=toString",
        port: Port::OutputContains("Write the response in English unless"),
        reason: "original bug: meetingLanguages[\"toString\"] puts a function's source into the instructions; the port falls back to English",
    },
    Allowed {
        fixture: "agent_requests",
        case: "130000 units: three sections plus a combining request (astral char split at 60000)",
        port: Port::OutputContains("Neighboring sections share a few minutes"),
        reason: "sections share a few minutes, because a task discussed at a hard cut was lost with a real provider",
    },
    Allowed {
        fixture: "agent_requests",
        case: "60001 units: two sections, empty section answers are kept",
        port: Port::OutputContains("Neighboring sections share a few minutes"),
        reason: "sections share a few minutes, because a task discussed at a hard cut was lost with a real provider",
    },
    Allowed {
        fixture: "agent_requests",
        case: "OUTPUT_LANGUAGE=ko-KR with two sections",
        port: Port::OutputContains("Neighboring sections share a few minutes"),
        reason: "sections share a few minutes, because a task discussed at a hard cut was lost with a real provider",
    },
    Allowed {
        fixture: "agent_requests",
        case: "askFromScreenshot: missing file",
        port: Port::ErrorContains("os error"),
        reason: "engine-dependent: the caller reads the PNG, so the OS error replaces Node's ENOENT text",
    },
    Allowed {
        fixture: "openai_adapter",
        case: "*",
        port: Port::Mapped,
        reason: "the port does not send the SDK's x-stainless-* telemetry headers (x-stainless-retry-count); all other headers and bodies compare exactly",
    },
    Allowed {
        fixture: "openai_adapter",
        case: "HTTP 401 JSON error",
        port: Port::Error("Assistant request failed (401). Check your assistant key and provider access in Settings."),
        reason: "SEC-03 keeps provider errors and echoed private content out of assistant failures",
    },
    Allowed {
        fixture: "openai_adapter",
        case: "HTTP 401 plain text",
        port: Port::Error("Assistant request failed (401). Check your assistant key and provider access in Settings."),
        reason: "SEC-03 keeps provider errors and echoed private content out of assistant failures",
    },
    Allowed {
        fixture: "openai_adapter",
        case: "HTTP 400 unsupported parameter",
        port: Port::Error("Assistant request failed (400). Check the selected model and request settings."),
        reason: "SEC-03 keeps provider errors and echoed private content out of assistant failures",
    },
    Allowed {
        fixture: "openai_adapter",
        case: "HTTP 404 model not found",
        port: Port::Error("Assistant request failed (404). Check the model name and provider address."),
        reason: "SEC-03 keeps provider errors and echoed private content out of assistant failures",
    },
    Allowed {
        fixture: "openai_adapter",
        case: "HTTP 500 twice (one retry, then fail)",
        port: Port::Error("Assistant request failed (500). The provider is temporarily unavailable. Try again shortly."),
        reason: "SEC-03 keeps provider errors and echoed private content out of assistant failures",
    },
    Allowed {
        fixture: "openai_adapter",
        case: "error event inside the stream",
        port: Port::Error("The assistant returned a stream error. Try again."),
        reason: "SEC-03 keeps provider errors and echoed private content out of assistant failures",
    },
    Allowed {
        fixture: "openai_adapter",
        case: "malformed SSE data",
        port: Port::Error("The assistant returned an invalid response. Try again."),
        reason: "SEC-03 keeps provider errors and echoed private content out of assistant failures",
    },
    Allowed {
        fixture: "openai_adapter",
        case: "ultrafast: failed with a message",
        port: Port::Error("The Ultrafast response failed."),
        reason: "SEC-03 keeps provider errors and echoed private content out of assistant failures",
    },
    Allowed {
        fixture: "openai_adapter",
        case: "ultrafast: error event",
        port: Port::Error("The assistant returned a stream error. Try again."),
        reason: "SEC-03 keeps provider errors and echoed private content out of assistant failures",
    },
    Allowed {
        fixture: "openai_adapter",
        case: "ultrafast: HTTP 403 no access",
        port: Port::Error("Assistant request failed (403). Check your assistant key and provider access in Settings."),
        reason: "SEC-03 keeps provider errors and echoed private content out of assistant failures",
    },
    Allowed {
        fixture: "openai_adapter",
        case: "ultrafast: error object inside the stream (HTTP-style)",
        port: Port::Error("The assistant returned a stream error. Try again."),
        reason: "SEC-03 keeps provider errors and echoed private content out of assistant failures",
    },
    Allowed {
        fixture: "cloud_stt",
        case: "non-JSON body",
        port: Port::Error("The transcription provider returned an invalid response. Try again."),
        reason: "SEC-03 keeps private endpoints, credentials and echoed meeting content out of transcription errors",
    },
    Allowed {
        fixture: "cloud_stt",
        case: "network error",
        port: Port::Error("Could not reach the transcription provider. Check your connection and retry."),
        reason: "SEC-03 keeps private endpoints, credentials and echoed meeting content out of transcription errors",
    },
    Allowed {
        fixture: "cloud_stt",
        case: "HTTP 401",
        port: Port::Error("Transcription failed (401). Check your transcription key and provider access in Settings."),
        reason: "SEC-03 keeps private endpoints, credentials and echoed meeting content out of transcription errors",
    },
    Allowed {
        fixture: "cloud_stt",
        case: "HTTP 413 JSON body",
        port: Port::Error("Transcription failed (413). The recording is too large. Try a shorter clip."),
        reason: "SEC-03 keeps private endpoints, credentials and echoed meeting content out of transcription errors",
    },
    Allowed {
        fixture: "cloud_stt",
        case: "HTTP 429 even with allowEmpty",
        port: Port::Error("Transcription failed (429). Wait a moment before retrying or check your provider quota."),
        reason: "SEC-03 keeps private endpoints, credentials and echoed meeting content out of transcription errors",
    },
    Allowed {
        fixture: "cloud_stt",
        case: "HTTP 500 body cut to 400 characters",
        port: Port::Error("Transcription failed (500). The provider is temporarily unavailable. Try again shortly."),
        reason: "SEC-03 keeps private endpoints, credentials and echoed meeting content out of transcription errors",
    },
    Allowed {
        fixture: "cloud_stt",
        case: "non-Error thrown",
        port: Port::NotReplayable,
        reason: "JavaScript-only: fetch rejecting with a non-Error value",
    },
    Allowed {
        fixture: "transcription_config",
        case: "createTranscriptionProvider: macos",
        port: Port::NotReplayable,
        reason: "the macOS speech adapter is not ported; commit-bird-ai only has the cloud transcriber",
    },
];

// ---------------------------------------------------------------------------
// Harness

fn load_fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../parity/fixtures")
        .join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn short(value: &impl std::fmt::Debug) -> String {
    let text = format!("{value:?}");
    if text.chars().count() > 400 {
        format!("{}…", text.chars().take(400).collect::<String>())
    } else {
        text
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Bucket {
    Exact,
    Mapped,
    Allowed,
    NotReplayable,
    Elsewhere,
}

struct Replay {
    fixture: &'static str,
    data: Value,
    counts: BTreeMap<&'static str, usize>,
    seen: usize,
    hit: Vec<&'static str>,
    failures: Vec<String>,
}

impl Replay {
    fn new(fixture: &'static str) -> Self {
        Self {
            fixture,
            data: load_fixture(fixture),
            counts: BTreeMap::new(),
            seen: 0,
            hit: Vec::new(),
            failures: Vec::new(),
        }
    }

    fn cases(&self) -> Vec<Value> {
        self.data["cases"].as_array().expect("cases").clone()
    }

    fn entry(&self, case: &str) -> Option<&'static Allowed> {
        ALLOWED
            .iter()
            .find(|entry| entry.fixture == self.fixture && entry.case == case)
    }

    fn put(&mut self, bucket: Bucket) {
        self.seen += 1;
        let label = match bucket {
            Bucket::Exact => "exact",
            Bucket::Mapped => "mapped",
            Bucket::Allowed => "allowed",
            Bucket::NotReplayable => "not replayable",
            Bucket::Elsewhere => "elsewhere",
        };
        *self.counts.entry(label).or_default() += 1;
        if bucket == Bucket::Mapped {
            self.hit.push("*");
        }
    }

    fn fail(&mut self, message: String) {
        self.seen += 1;
        self.failures.push(message);
    }

    fn not_replayable(&mut self, name: &str) {
        match self.entry(name) {
            Some(entry) if matches!(entry.port, Port::NotReplayable) => {
                self.hit.push(entry.case);
                self.put(Bucket::NotReplayable);
            }
            _ => self.fail(format!("{name}: not replayable but not allow-listed")),
        }
    }

    /// Side channels (HTTP calls, streamed text, earlier requests) must match exactly;
    /// a mismatch fails the case before its outcome is compared.
    fn same(&mut self, case: &Value, what: &str, expected: &Value, actual: &Value) -> bool {
        if expected == actual {
            return true;
        }
        self.fail(format!(
            "{} ({what}):\n    expected {}\n    actual   {}",
            case["name"].as_str().unwrap_or_default(),
            short(expected),
            short(actual)
        ));
        false
    }

    fn check(&mut self, case: &Value, actual: Result<Value, String>) {
        let expected = expected_of(case);
        self.check_against(case, expected, actual, false);
    }

    fn check_against(
        &mut self,
        case: &Value,
        expected: Result<Value, String>,
        actual: Result<Value, String>,
        mapped: bool,
    ) {
        let name = case["name"].as_str().expect("case name");
        let entry = self.entry(name);
        if actual == expected {
            if let Some(entry) = entry {
                self.fail(format!(
                    "{name}: allow-listed ({}) but matches exactly; remove the entry",
                    entry.reason
                ));
                return;
            }
            self.put(if mapped { Bucket::Mapped } else { Bucket::Exact });
            return;
        }
        if entry.is_some_and(|entry| port_matches(entry.port, &actual)) {
            self.hit.push(entry.expect("entry").case);
            self.put(Bucket::Allowed);
        } else {
            self.fail(format!(
                "{name}:\n    expected {}\n    actual   {}",
                short(&expected),
                short(&actual)
            ));
        }
    }

    fn finish(self, expected_cases: usize) {
        let total = self.data["cases"].as_array().map_or(0, Vec::len);
        let mut problems = self.failures;
        if total != expected_cases {
            problems.push(format!("fixture has {total} cases, README says {expected_cases}"));
        }
        if self.seen != total {
            problems.push(format!("bucketed {} of {total} cases", self.seen));
        }
        for entry in ALLOWED.iter().filter(|entry| entry.fixture == self.fixture) {
            if !self.hit.contains(&entry.case) {
                problems.push(format!(
                    "allow-list entry never needed: {:?} ({})",
                    entry.case, entry.reason
                ));
            }
        }
        let counts: Vec<String> = self
            .counts
            .iter()
            .map(|(label, count)| format!("{label} {count}"))
            .collect();
        println!("parity {}: {total} cases: {}", self.fixture, counts.join(", "));
        assert!(problems.is_empty(), "{} mismatches:\n{}", self.fixture, problems.join("\n"));
    }
}

fn port_matches(port: Port, actual: &Result<Value, String>) -> bool {
    match port {
        Port::Error(message) => actual.as_ref().err().is_some_and(|e| e == message),
        Port::ErrorContains(text) => actual.as_ref().err().is_some_and(|e| e.contains(text)),
        Port::Output(json) => actual.as_ref().ok() == Some(&serde_json::from_str(json).unwrap()),
        Port::OutputContains(text) => actual.as_ref().is_ok_and(|value| value.to_string().contains(text)),
        Port::NotReplayable | Port::Mapped => false,
    }
}

fn expected_of(case: &Value) -> Result<Value, String> {
    match case.get("error") {
        Some(error) => Err(error.as_str().expect("error message").to_string()),
        None => Ok(case["output"].clone()),
    }
}

fn is_undefined(value: &Value) -> bool {
    matches!(value, Value::Object(map) if map.len() == 1 && map.get("$undefined") == Some(&Value::Bool(true)))
}

/// `{"$undefined": true}` becomes a missing property (the recorder's `decode`).
fn decode(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(_, value)| !is_undefined(value))
                .map(|(key, value)| (key.clone(), decode(value)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(decode).collect()),
        other => other.clone(),
    }
}

fn env_of(value: &Value) -> Env {
    value
        .as_object()
        .map(|map| {
            map.iter()
                .filter_map(|(key, value)| value.as_str().map(|value| (key.clone(), value.into())))
                .collect()
        })
        .unwrap_or_default()
}

/// A folder under the system temp directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "commit-bird-ai-parity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------------------------------------------------------------------------
// Scripted HTTP server

#[derive(Clone, Debug)]
struct Call {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Call {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// A scripted reply: status, headers and body, or `None` to drop the connection.
type Reply = Option<(u16, Vec<(String, String)>, Vec<u8>)>;

fn find(data: &[u8], needle: &[u8]) -> Option<usize> {
    data.windows(needle.len()).position(|window| window == needle)
}

async fn read_request(socket: &mut TcpStream) -> Option<Call> {
    let mut data = Vec::new();
    let mut buffer = [0u8; 16 * 1024];
    let mut more = async |data: &mut Vec<u8>, socket: &mut TcpStream| -> Option<()> {
        let read = socket.read(&mut buffer).await.ok()?;
        (read > 0).then(|| data.extend_from_slice(&buffer[..read]))
    };
    let end = loop {
        if let Some(end) = find(&data, b"\r\n\r\n") {
            break end;
        }
        more(&mut data, socket).await?;
    };
    let head = String::from_utf8_lossy(&data[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut request = lines.next()?.split(' ');
    let (method, path) = (request.next()?.to_string(), request.next()?.to_string());
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    let mut call = Call { method, path, headers, body: data[end + 4..].to_vec() };
    if let Some(length) = call.header("content-length").and_then(|value| value.parse::<usize>().ok()) {
        while call.body.len() < length {
            more(&mut call.body, socket).await?;
        }
        call.body.truncate(length);
    } else if call.header("transfer-encoding").is_some_and(|value| value.contains("chunked")) {
        while !call.body.ends_with(b"0\r\n\r\n") {
            more(&mut call.body, socket).await?;
        }
        let (mut raw, mut body) = (&call.body[..], Vec::new());
        while let Some(line) = find(raw, b"\r\n") {
            let size = usize::from_str_radix(std::str::from_utf8(&raw[..line]).ok()?.trim(), 16).ok()?;
            if size == 0 {
                break;
            }
            body.extend_from_slice(&raw[line + 2..line + 2 + size]);
            raw = &raw[line + 4 + size..];
        }
        call.body = body;
    }
    Some(call)
}

/// Serves one reply per connection, in order, and records every request.
async fn scripted_server(replies: Vec<Reply>) -> (String, Arc<Mutex<Vec<Call>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    tokio::spawn(async move {
        let mut replies: VecDeque<Reply> = replies.into();
        while let Ok((mut socket, _)) = listener.accept().await {
            let Some(call) = read_request(&mut socket).await else { continue };
            seen.lock().unwrap().push(call);
            if let Some(Some((status, headers, body))) = replies.pop_front() {
                let mut head = format!("HTTP/1.1 {status} Scripted\r\n");
                for (key, value) in headers {
                    head.push_str(&format!("{key}: {value}\r\n"));
                }
                head.push_str(&format!("content-length: {}\r\nconnection: close\r\n\r\n", body.len()));
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
                let _ = socket.shutdown().await;
            }
        }
    });
    (base, calls)
}

/// A fixture response: `{status, headers, body}` or `{throw}`.
fn reply_of(response: &Value) -> Reply {
    if response.get("throw").is_some() {
        return None;
    }
    let headers = response["headers"]
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap().to_string()))
                .collect()
        })
        .unwrap_or_else(|| vec![("content-type".into(), "application/json".into())]);
    let body = response["body"].as_str().unwrap_or_default().as_bytes().to_vec();
    Some((response["status"].as_u64().unwrap_or(200) as u16, headers, body))
}

// ---------------------------------------------------------------------------
// WAV checks

#[test]
fn wav_replays() {
    let mut replay = Replay::new("wav");
    let wavs = replay.data["wavs"].clone();
    for case in replay.cases() {
        let name = case["input"]["wav"].as_str().unwrap();
        let bytes = STANDARD.decode(wavs[name].as_str().unwrap()).unwrap();
        let (actual, mut expected, mut mapped) = match case["fn"].as_str() {
            Some("wavHasAudio") => (Ok(json!(wav_has_audio(&bytes))), expected_of(&case), false),
            Some("assertWavHasAudio") => (
                assert_wav_has_audio(&bytes).map(|()| Value::Null),
                expected_of(&case),
                false,
            ),
            other => panic!("unknown wav fn {other:?}"),
        };
        if let Err(message) = &expected {
            let windows = match message.as_str() {
                "Capture recorded no system audio. Allow Screen Recording, keep YouTube/Meet playing, and record at least 1–2 seconds." => NO_AUDIO_MESSAGE,
                "Captured audio is silent. Raise the Mac volume (not muted) and play the video on the main display." => SILENT_AUDIO_MESSAGE,
                other => panic!("unknown wav message {other}"),
            };
            expected = Err(windows.to_string());
            mapped = true;
        }
        replay.check_against(&case, expected, actual, mapped);
    }
    replay.finish(46);
}

// ---------------------------------------------------------------------------
// Agent requests

/// The fake `AgentService.answer`: records each request, answers `answer-<n>` or the
/// scripted answers, and reports the answer through `on_text`.
#[derive(Default)]
struct Recorder {
    requests: Mutex<Vec<AgentRequest>>,
    scripted: Mutex<VecDeque<String>>,
}

impl AgentProvider for Recorder {
    fn answer<'a>(
        &'a self,
        request: &'a AgentRequest,
        on_text: &'a mut (dyn FnMut(&str) + Send),
        _cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let count = {
                let mut requests = self.requests.lock().unwrap();
                requests.push(request.clone());
                requests.len()
            };
            let answer = self
                .scripted
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| format!("answer-{count}"));
            on_text(&answer);
            Ok(answer)
        })
    }
}

impl Recorder {
    fn requests(&self) -> Value {
        Value::Array(
            self.requests
                .lock()
                .unwrap()
                .iter()
                .map(|request| {
                    json!({
                        "instructions": request.instructions,
                        "text": request.text,
                        "imageCount": request.images.len(),
                        "images": if request.images.is_empty() {
                            Value::Null
                        } else {
                            request.images.iter().map(|image| json!({ "mimeType": image.mime, "data": image.base64 })).collect()
                        },
                    })
                })
                .collect(),
        )
    }
}

/// Requests as recorded, without the JavaScript-only `keys`.
fn without_keys(requests: &Value) -> Value {
    let mut requests = requests.clone();
    for request in requests.as_array_mut().into_iter().flatten() {
        request.as_object_mut().unwrap().remove("keys");
    }
    requests
}

/// Writes a library as the recorder did. Paths become absolute in the library folder,
/// which is what the recorder's `process.chdir(dir)` made the relative paths mean.
fn install_library(libraries: &Value, name: &str) -> TempDir {
    let library = &libraries[name];
    let dir = TempDir::new();
    let mut files = library["files"].clone();
    for file in files.as_array_mut().unwrap() {
        let path = dir.0.join(file["path"].as_str().unwrap());
        file["path"] = json!(path.to_string_lossy());
    }
    if !files.as_array().unwrap().is_empty() {
        std::fs::write(dir.0.join("context-files.json"), serde_json::to_string_pretty(&files).unwrap()).unwrap();
    }
    if !library["text"].is_null() {
        std::fs::write(dir.0.join("context-text.json"), library["text"].to_string()).unwrap();
    }
    for (file, content) in library["legacyFiles"].as_object().unwrap() {
        std::fs::write(dir.0.join(file), content.as_str().unwrap()).unwrap();
    }
    dir
}

fn reference_ids(args: &Value) -> Option<Vec<String>> {
    args.get("referenceIds").map(|ids| {
        ids.as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_str().unwrap().to_string())
            .collect()
    })
}

/// The PNG used as `screen.png` in the recorded request fixtures.
const SCREEN_PNG: &[u8] = b"fake-png-bytes";

/// `askWithContext`: references resolved by the library unless archived, the request
/// built by `ask_with_context_request`, answered by the service.
async fn ask_with_context(recorder: &Recorder, library: &ContextLibrary, env: &Env, args: &Value) -> Result<String, String> {
    let archive = args["archive"].as_bool().unwrap_or(false);
    let reference = if archive {
        String::new()
    } else {
        library.agent_context(reference_ids(args).as_deref())?
    };
    let text = |key: &str| args.get(key).map(|value| value.as_str().unwrap().to_string());
    let input = AskInput {
        question: text("question").unwrap_or_default(),
        transcript: text("transcript"),
        history: args.get("history").map(|turns| {
            turns
                .as_array()
                .unwrap()
                .iter()
                .map(|turn| ChatTurn {
                    question: turn["question"].as_str().unwrap().into(),
                    answer: turn["answer"].as_str().unwrap().into(),
                })
                .collect()
        }),
        mode: text("mode"),
        reference,
        screenshot: args.get("screenshot").map(|_| SCREEN_PNG.to_vec()),
        archive,
        smart: args["smart"].as_bool().unwrap_or(false),
        language: output_language(env).to_string(),
    };
    let request = ask_with_context_request(&input);
    recorder.answer(&request, &mut |_| {}, CancellationToken::new()).await
}

/// `askFromScreenshot` / `askFromFullScreenshot`: the caller reads the PNG and resolves
/// the references.
async fn ask_from_image(recorder: &Recorder, library: &ContextLibrary, dir: &Path, full: bool, args: &Value) -> Result<String, String> {
    let png = match args.get("pngBase64") {
        Some(data) => STANDARD.decode(data.as_str().unwrap()).unwrap(),
        None => std::fs::read(dir.join(args["pngPath"].as_str().unwrap())).map_err(|error| error.to_string())?,
    };
    let reference = library.agent_context(reference_ids(args).as_deref())?;
    let mode = args.get("modeInstructions").and_then(Value::as_str);
    let request = if full {
        full_screenshot_request(&png, &reference, mode)
    } else {
        screenshot_request(&png, &reference, mode)
    };
    recorder.answer(&request, &mut |_| {}, CancellationToken::new()).await
}

#[tokio::test]
async fn agent_requests_replay() {
    let mut replay = Replay::new("agent_requests");
    let libraries = replay.data["libraries"].clone();
    for case in replay.cases() {
        let input = &case["input"];
        let dir = install_library(&libraries, input["library"].as_str().unwrap());
        let library = ContextLibrary::new(&dir.0);
        let env = env_of(&input["env"]);
        let args = decode(&input["args"]);
        let recorder = Recorder::default();
        if let Some(answers) = input["scriptedAnswers"].as_array() {
            let answers = answers.iter().map(|answer| answer.as_str().unwrap().to_string());
            recorder.scripted.lock().unwrap().extend(answers);
        }
        let result = match case["fn"].as_str() {
            Some("askWithContext") => ask_with_context(&recorder, &library, &env, &args).await,
            Some("askFromScreenshot") => ask_from_image(&recorder, &library, &dir.0, false, &args).await,
            Some("askFromFullScreenshot") => ask_from_image(&recorder, &library, &dir.0, true, &args).await,
            Some("generateMeetingNotes") => {
                let transcript = args["transcript"].as_str().unwrap();
                meeting_notes(&recorder, transcript, output_language(&env)).await
            }
            other => panic!("unknown agent_requests fn {other:?}"),
        };
        let requests = recorder.requests();
        let mut expected = expected_of(&case);
        match &mut expected {
            Ok(output) => output["requests"] = without_keys(&output["requests"]),
            Err(_) => {
                let before = without_keys(case.get("requestsBeforeError").unwrap_or(&json!([])));
                if !replay.same(&case, "requests before the error", &before, &requests) {
                    continue;
                }
            }
        }
        let actual = result.map(|result| json!({ "result": result, "requests": requests }));
        replay.check_against(&case, expected, actual, false);
    }
    replay.finish(57);
}

// ---------------------------------------------------------------------------
// OpenAI adapter

const KEEP_HEADERS: &[&str] = &["authorization", "content-type", "accept", "x-stainless-retry-count", "x-stainless-timeout"];

fn openai_request(request: &Value) -> AgentRequest {
    AgentRequest {
        instructions: request["instructions"].as_str().unwrap().into(),
        text: request.get("text").map(|text| text.as_str().unwrap().into()),
        images: request["images"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|image| commit_bird_ai::request::ImageInput {
                base64: image["data"].as_str().unwrap().into(),
                mime: image["mimeType"].as_str().unwrap().into(),
            })
            .collect(),
    }
}

#[tokio::test]
async fn openai_adapter_replays() {
    let mut replay = Replay::new("openai_adapter");
    for case in replay.cases() {
        let input = &case["input"];
        let replies = input["responses"].as_array().unwrap().iter().map(reply_of).collect();
        let (base, calls) = scripted_server(replies).await;
        // Configured as in production; only the endpoint and the retry pause differ.
        let config = read_agent_config(&env_of(&input["env"])).unwrap();
        assert_eq!(config.base_url, "https://api.openai.com/v1");
        let provider = OpenAiProvider::new(config.api_key, config.model, format!("{base}/v1"))
            .with_service_tier(config.service_tier)
            .with_retry_delay(Duration::ZERO);
        let mut updates = Vec::new();
        let result = provider
            .answer(&openai_request(&input["request"]), |text: &str| updates.push(text.to_string()), CancellationToken::new())
            .await;

        let actual_calls: Vec<Value> = calls
            .lock()
            .unwrap()
            .iter()
            .map(|call| {
                let headers: serde_json::Map<String, Value> = KEEP_HEADERS
                    .iter()
                    .filter_map(|key| call.header(key).map(|value| (key.to_string(), json!(value))))
                    .collect();
                json!({
                    "url": format!("https://api.openai.com{}", call.path),
                    "method": call.method,
                    "headers": headers,
                    "body": serde_json::from_slice::<Value>(&call.body).unwrap(),
                })
            })
            .collect();
        let mut expected_calls = case["httpCalls"].clone();
        for call in expected_calls.as_array_mut().unwrap() {
            call["headers"].as_object_mut().unwrap().retain(|key, _| !key.starts_with("x-stainless-"));
        }
        if !replay.same(&case, "httpCalls", &expected_calls, &json!(actual_calls))
            || !replay.same(&case, "onText", &case["onText"], &json!(updates))
        {
            continue;
        }
        replay.check_against(&case, expected_of(&case), result.map(|result| json!({ "result": result })), true);
    }
    replay.finish(56);
}

// ---------------------------------------------------------------------------
// Cloud transcription

/// FormData entries in order, as the recorder listed them.
fn form_entries(call: &Call) -> Value {
    let content_type = call.header("content-type").unwrap_or_default();
    let boundary = content_type.split("boundary=").nth(1).unwrap_or_default().trim_matches('"');
    let delimiter = format!("--{boundary}");
    let mut entries = Vec::new();
    let mut rest = &call.body[..];
    while let Some(start) = find(rest, delimiter.as_bytes()) {
        rest = &rest[start + delimiter.len()..];
        if rest.starts_with(b"--") {
            break;
        }
        let part_end = find(rest, delimiter.as_bytes()).unwrap_or(rest.len());
        let part = rest[..part_end].strip_prefix(b"\r\n").unwrap_or(&rest[..part_end]);
        let part = part.strip_suffix(b"\r\n").unwrap_or(part);
        let split = find(part, b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&part[..split]).into_owned();
        let content = &part[split + 4..];
        let param = |name: &str| {
            let marker = format!("{name}=\"");
            head.find(&marker).map(|at| {
                let value = &head[at + marker.len()..];
                value[..value.find('"').unwrap()].to_string()
            })
        };
        let field = param("name").unwrap();
        match param("filename") {
            Some(file_name) => {
                let mime = head
                    .lines()
                    .find_map(|line| line.to_ascii_lowercase().starts_with("content-type:").then(|| line[13..].trim().to_string()))
                    .unwrap_or_default();
                entries.push(json!([field, {
                    "fileName": file_name, "type": mime, "size": content.len(), "base64": STANDARD.encode(content),
                }]));
            }
            None => entries.push(json!([field, String::from_utf8_lossy(content)])),
        }
    }
    json!(entries)
}

#[tokio::test]
async fn cloud_stt_replays() {
    let mut replay = Replay::new("cloud_stt");
    for case in replay.cases() {
        let input = &case["input"];
        let name = case["name"].as_str().unwrap();
        if input["response"]["throw"] == json!("non-error") {
            replay.not_replayable(name);
            continue;
        }
        let env = env_of(&input["env"]);
        let (base, calls) = scripted_server(vec![reply_of(&input["response"])]).await;
        // Configured as in production; only the host differs.
        let config = read_transcription_config(&env).unwrap();
        let path = config.url.split_once("://").unwrap().1;
        let path = &path[path.find('/').unwrap()..];
        let target = SttTarget {
            provider: config.provider.as_str().into(),
            api_key: config.api_key.clone(),
            model: config.model.clone(),
            url: format!("{base}{path}"),
        };
        let language = env.get("MEETING_AUDIO_LANGUAGE").cloned().unwrap_or_default();
        let transcriber = CloudTranscriber::create(target, &language).unwrap();
        if input["disposedFirst"] == json!(true) {
            transcriber.dispose();
        }
        let wav = STANDARD.decode(input["wavBase64"].as_str().unwrap()).unwrap();
        let file_name = input["fileName"].as_str().unwrap();
        let allow_empty = input["allowEmpty"].as_bool().unwrap();
        let result = transcriber.transcribe(wav, file_name, None, allow_empty, CancellationToken::new()).await;

        let actual_calls: Vec<Value> = calls
            .lock()
            .unwrap()
            .iter()
            .map(|call| {
                json!({
                    "url": if call.path == path { config.url.clone() } else { call.path.clone() },
                    "method": call.method,
                    "headers": { "Authorization": call.header("authorization") },
                    "form": form_entries(call),
                })
            })
            .collect();
        let mut expected_calls = case["httpCalls"].clone();
        for call in expected_calls.as_array_mut().unwrap() {
            call.as_object_mut().unwrap().remove("hasSignal");
        }
        if !replay.same(&case, "httpCalls", &expected_calls, &json!(actual_calls)) {
            continue;
        }
        replay.check(&case, result.map(|text| json!({ "text": text })));
    }
    replay.finish(28);
}

// ---------------------------------------------------------------------------
// Provider factories (the rest of these fixtures is replayed by commit-bird-core)

#[test]
fn agent_config_create_provider_replays() {
    let mut replay = Replay::new("agent_config");
    for case in replay.cases() {
        if case["fn"] != json!("createAgentProvider") {
            replay.put(Bucket::Elsewhere);
            continue;
        }
        let config = read_agent_config(&env_of(&case["input"]["env"])).unwrap();
        let target = AgentTarget {
            provider: config.provider.as_str().into(),
            api_key: config.api_key,
            model: config.model,
            service_tier: config.service_tier,
            base_url: config.base_url,
        };
        let actual = create_agent_provider(&target).map(|_| json!({ "adapter": if target.provider == "cursor" { "CursorProvider" } else { "OpenAIProvider" } }));
        replay.check(&case, actual);
    }
    replay.finish(53);
}

#[test]
fn transcription_config_create_provider_replays() {
    let mut replay = Replay::new("transcription_config");
    for case in replay.cases() {
        if case["fn"] != json!("createTranscriptionProvider") {
            replay.put(Bucket::Elsewhere);
            continue;
        }
        let env = env_of(&case["input"]["env"]);
        let config = read_transcription_config(&env).unwrap();
        if config.provider == SttProvider::Macos {
            replay.not_replayable(case["name"].as_str().unwrap());
            continue;
        }
        let target = SttTarget {
            provider: config.provider.as_str().into(),
            api_key: config.api_key,
            model: config.model,
            url: config.url,
        };
        let actual = CloudTranscriber::create(target, "en-US")
            .map(|_| json!({ "adapter": "CloudTranscriptionProvider" }));
        replay.check(&case, actual);
    }
    replay.finish(68);
}

#[test]
fn auto_answer_replays() {
    let mut replay = Replay::new("auto_answer");
    for case in replay.cases() {
        let text = case["input"]["text"].as_str().expect("text");
        let actual = match case["fn"].as_str() {
            Some("isAcknowledgment") => is_acknowledgment(text),
            Some("isInterviewPrompt") => is_interview_prompt(text),
            other => panic!("unknown auto_answer fn {other:?}"),
        };
        replay.check(&case, Ok(json!(actual)));
    }
    replay.finish(268);
}
