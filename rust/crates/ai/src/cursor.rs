//! Streaming adapter for the official Cursor SDK, through an on-demand Node helper.
//! Secrets and images go through a private pipe. No Cursor process runs for other providers.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout, Command};
use tokio_util::sync::CancellationToken;

use crate::openai::ABORTED_MESSAGE;
use crate::request::AgentRequest;
use crate::service::{AgentProvider, BoxFuture};

const OUTPUT_LIMIT: u64 = 32 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(180);
const STOP_TIMEOUT: Duration = Duration::from_secs(3);

struct Bridge {
    node: PathBuf,
    script: PathBuf,
}

impl Bridge {
    fn development_folder(folder: &Path, root: &Path) -> bool {
        // current_exe() and canonicalize() can use different Windows path
        // prefixes. Compare both canonical paths, never the working directory.
        let (Ok(folder), Ok(target)) = (folder.canonicalize(), root.join("rust/target").canonicalize()) else {
            return false;
        };
        folder == target.join("debug") || folder == target.join("release")
    }

    fn find() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|_| "Could not locate the Cursor helper.")?;
        let folder = exe.parent().ok_or("Could not locate the Cursor helper.")?;
        let node_name = format!("node{}", std::env::consts::EXE_SUFFIX);
        let mut candidates = vec![folder.join("cursor-helper")];
        if cfg!(target_os = "macos")
            && folder.ends_with("Contents/MacOS")
            && folder
                .parent()
                .and_then(|p| p.parent())
                .is_some_and(|p| p.extension().is_some_and(|ext| ext == "app"))
        {
            // Its JavaScript is not code to codesign, so it cannot be in Contents/Helpers.
            candidates.push(folder.join("../Resources/cursor-helper"));
        }
        if let Some(explicit) = std::env::var_os("COMMIT_BIRD_CURSOR_HELPER_DIR") {
            let explicit = PathBuf::from(explicit);
            if !explicit.is_absolute() {
                return Err("COMMIT_BIRD_CURSOR_HELPER_DIR must be an absolute directory.".into());
            }
            candidates.insert(0, explicit);
        }
        for folder in candidates {
            let script = folder.join("bridge.cjs");
            let node = folder.join(&node_name);
            if script.is_file() && node.is_file() {
                return Ok(Self { node, script });
            }
        }
        // The compile-time checkout is only used by the developer build, never a
        // packaged app. Do not load code from arbitrary working directories.
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
        if Self::development_folder(folder, &root) {
            let script = root.join("scripts/cursor-bridge.cjs");
            if script.is_file() && root.join("node_modules/@cursor/sdk/package.json").is_file() {
                return Ok(Self {
                    node: PathBuf::from(node_name),
                    script,
                });
            }
        }
        Err("The Cursor helper is unavailable. Install it or reinstall Commit Bird.".into())
    }
}

pub struct CursorProvider {
    key: String,
    model: String,
    disposed: CancellationToken,
}

impl CursorProvider {
    pub fn new(key: &str, model: &str) -> Self {
        Self {
            key: key.into(),
            model: model.into(),
            disposed: CancellationToken::new(),
        }
    }

    async fn ask(
        &self,
        request: &AgentRequest,
        on_text: &mut (dyn FnMut(&str) + Send),
        cancel: CancellationToken,
    ) -> Result<String, String> {
        if cancel.is_cancelled() || self.disposed.is_cancelled() {
            return Err(ABORTED_MESSAGE.into());
        }
        let bridge = Bridge::find()?;
        // Keep the lease until the SDK exits. A later launch can recover the
        // four private store files if the desktop itself terminates first.
        let scratch = commit_bird_core::capture_temp::TemporaryCapture::cursor()
            .map_err(|_| "Could not create a private Cursor workspace.")?;
        let mut command = Command::new(&bridge.node);
        command
            .arg(&bridge.script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        // Limit inherited credentials. The selected Cursor key is sent only in stdin.
        command.env_clear();
        for key in [
            "PATH",
            "HOME",
            "USER",
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
            "SYSTEMROOT",
            "WINDIR",
            "HOMEDRIVE",
            "HOMEPATH",
            "COMSPEC",
            "PATHEXT",
            "TMPDIR",
            "TMP",
            "TEMP",
            "LANG",
            "LC_ALL",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "NO_PROXY",
            "NODE_EXTRA_CA_CERTS",
            "SSL_CERT_FILE",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        #[cfg(windows)]
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        let mut child = command.spawn().map_err(|_| "Could not start the Cursor helper. Reinstall it or install Node for the development checkout.")?;
        let mut input = child
            .stdin
            .take()
            .ok_or("Could not open the Cursor request pipe.")?;
        let mut output = child
            .stdout
            .take()
            .ok_or("Could not open the Cursor response pipe.")?;
        let mut payload = serde_json::to_vec(&json!({
            "apiKey": self.key, "model": self.model, "instructions": request.instructions, "text": request.text,
            "scratchDir": scratch.path(),
            "images": request.images.iter().map(|image| json!({"data": image.base64, "mimeType": image.mime})).collect::<Vec<_>>()
        })).map_err(|_| "Could not prepare the Cursor request.")?;
        payload.push(b'\n');

        let result = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(ABORTED_MESSAGE.into()),
            _ = self.disposed.cancelled() => Err(ABORTED_MESSAGE.into()),
            _ = tokio::time::sleep(TIMEOUT) => Err("The Cursor request timed out.".into()),
            result = exchange(&mut input, &mut output, &payload, on_text) => result,
        };
        if result.is_err() {
            // Give the SDK a chance to cancel its run and dispose of temporary files.
            let _ =
                tokio::time::timeout(STOP_TIMEOUT, input.write_all(b"{\"cancel\":true}\n")).await;
        }
        drop(input);
        // Drain any buffered SDK logs while it closes. A full pipe must not
        // prevent the process from exiting after an answer or cancellation.
        let shutdown = async {
            let mut sink = tokio::io::sink();
            tokio::join!(child.wait(), tokio::io::copy(&mut output, &mut sink)).0
        };
        match tokio::time::timeout(STOP_TIMEOUT, shutdown).await {
            Ok(Ok(status)) if status.success() => result,
            _ => {
                let _ = child.kill().await;
                match result {
                    Ok(_) => Err("The Cursor helper did not shut down normally.".into()),
                    Err(error) => Err(error),
                }
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Event {
    Text { text: String },
    Done { text: String },
    Error { text: String },
}

async fn exchange(
    input: &mut ChildStdin,
    output: &mut ChildStdout,
    payload: &[u8],
    on_text: &mut (dyn FnMut(&str) + Send),
) -> Result<String, String> {
    input
        .write_all(payload)
        .await
        .map_err(|_| "Could not write the Cursor request.")?;
    input
        .flush()
        .await
        .map_err(|_| "Could not send the Cursor request.")?;
    responses(output, on_text).await
}

// SDK output can contain the prompt or private diagnostics. The bridge emits
// a fixed set of instructions, and other error details stay out of the app.
fn bridge_error(text: &str) -> &'static str {
    const INVALID: &str = "Invalid Cursor request.";
    const INSTALL: &str = "The Cursor SDK could not be loaded. Reinstall the Cursor helper.";
    const FAILED: &str = "The Cursor agent failed. Check your Cursor API key, model and connection.";
    match text {
        INVALID => INVALID,
        INSTALL => INSTALL,
        ABORTED_MESSAGE => ABORTED_MESSAGE,
        _ => FAILED,
    }
}

async fn responses(
    output: impl AsyncRead + Unpin,
    on_text: &mut (dyn FnMut(&str) + Send),
) -> Result<String, String> {
    let mut lines = BufReader::new(output.take(OUTPUT_LIMIT)).lines();
    while let Some(line) = lines
        .next_line()
        .await
        .map_err(|_| "Could not read the Cursor response.")?
    {
        let Some(data) = line.strip_prefix("COMMIT_BIRD_CURSOR ") else {
            continue;
        };
        match serde_json::from_str::<Event>(data).map_err(|_| "Invalid Cursor response.")? {
            Event::Text { text } => on_text(&text),
            Event::Done { text } => return Ok(text),
            Event::Error { text } => return Err(bridge_error(&text).into()),
        }
    }
    Err("The Cursor helper ended before returning a response.".into())
}

impl AgentProvider for CursorProvider {
    fn warm(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Bridge::find().map(|_| ()) })
    }

    fn answer<'a>(
        &'a self,
        request: &'a AgentRequest,
        on_text: &'a mut (dyn FnMut(&str) + Send),
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(self.ask(request, on_text, cancel))
    }

    fn dispose(&self) -> BoxFuture<'_, ()> {
        self.disposed.cancel();
        Box::pin(async {})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_bridge_matches_only_the_checkout_build_directories() {
        let root = tempfile::tempdir().unwrap();
        for name in ["debug", "release"] {
            let build = root.path().join("rust/target").join(name);
            std::fs::create_dir_all(&build).unwrap();
            assert!(Bridge::development_folder(&build, root.path()));
            assert!(Bridge::development_folder(&build.canonicalize().unwrap(), root.path()));
        }
        let unrelated = root.path().join("other/release");
        std::fs::create_dir_all(&unrelated).unwrap();
        assert!(!Bridge::development_folder(&unrelated, root.path()));
        assert!(!Bridge::development_folder(root.path(), root.path()));
    }

    #[tokio::test]
    async fn cursor_protocol_accumulates_text_and_ignores_sdk_logs() {
        let frames = b"SDK startup\nCOMMIT_BIRD_CURSOR {\"type\":\"text\",\"text\":\"Hi\"}\nCOMMIT_BIRD_CURSOR {\"type\":\"text\",\"text\":\"Hi there\"}\nCOMMIT_BIRD_CURSOR {\"type\":\"done\",\"text\":\"Hi there\"}\n";
        let mut updates = Vec::new();
        let answer = responses(&frames[..], &mut |text| updates.push(text.to_string()))
            .await
            .unwrap();
        assert_eq!(updates, ["Hi", "Hi there"]);
        assert_eq!(answer, "Hi there");
    }

    #[tokio::test]
    async fn cursor_protocol_reports_helper_errors_and_incomplete_output() {
        let frames = b"COMMIT_BIRD_CURSOR {\"type\":\"error\",\"text\":\"Failed: synthetic-private-input\"}\n";
        assert_eq!(
            responses(&frames[..], &mut |_| {}).await.unwrap_err(),
            "The Cursor agent failed. Check your Cursor API key, model and connection."
        );
        for known in [
            ABORTED_MESSAGE,
            "Invalid Cursor request.",
            "The Cursor SDK could not be loaded. Reinstall the Cursor helper.",
        ] {
            assert_eq!(bridge_error(known), known);
            assert!(include_str!("../../../../scripts/cursor-bridge.cjs").contains(known));
        }
        let frames = b"COMMIT_BIRD_CURSOR invalid\n";
        assert_eq!(
            responses(&frames[..], &mut |_| {}).await.unwrap_err(),
            "Invalid Cursor response."
        );
        assert!(
            responses(&b"logs only\n"[..], &mut |_| {})
                .await
                .unwrap_err()
                .contains("ended before")
        );
    }
}
