//! SpeechAnalyzer's persistent --watch process owns the on-device assets and
//! authorization. It accepts one private WAV path at a time.
use super::{ABORTED_MESSAGE, CANCELLED_MESSAGE, EMPTY_AUDIO_MESSAGE};
use crate::live::Transcribe;
use commit_bird_core::paths::{create_private_dir, native_helper};
use futures_util::future::BoxFuture;
use serde_json::Value;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

const SPEECH_TIMEOUT: Duration = Duration::from_secs(180);
const READY_TIMEOUT: &str = "Timed out waiting for SpeechAnalyzer. The first run may download an on-device speech model. Allow Commit Bird Speech if prompted.";
const CHUNK_TIMEOUT: &str = "Timed out waiting for SpeechAnalyzer.";

pub struct MacosTranscriber {
    executable: PathBuf,
    locale: String,
    watcher: Mutex<Option<Watcher>>,
}

impl MacosTranscriber {
    pub fn new(locale: &str) -> Result<Self, String> {
        Ok(Self {
            executable: native_helper("speech-transcribe")?,
            locale: if locale.is_empty() {
                "en-US".into()
            } else {
                locale.into()
            },
            watcher: Mutex::new(None),
        })
    }

    /// Query installed assets without requesting permission or starting the watcher.
    pub async fn model_status(&self) -> Option<String> {
        let mut cmd = Command::new(&self.executable);
        cmd.args(["--model-status", "--locale", &self.locale])
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        let output = tokio::time::timeout(Duration::from_secs(10), cmd.output())
            .await.ok()?.ok()?;
        if !output.status.success() {
            return None;
        }
        Some(std::str::from_utf8(&output.stdout).ok()?.trim().to_owned())
    }

    async fn start(&self) -> Result<Watcher, String> {
        let mut watcher = Watcher::start(&self.executable, &self.locale)?;
        let ready = tokio::time::timeout(SPEECH_TIMEOUT, watcher.line())
            .await
            .map_err(|_| READY_TIMEOUT.to_string())??;
        if ready.trim() != "READY" {
            decode_reply(&ready)?;
            return Err("SpeechAnalyzer did not become ready.".into());
        }
        Ok(watcher)
    }
}

impl Transcribe for MacosTranscriber {
    fn prepare(&self, cancel: CancellationToken) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => Err(CANCELLED_MESSAGE.into()),
                result = async {
                    let mut watcher = self.watcher.lock().await;
                    if watcher.is_none() { *watcher = Some(self.start().await?); }
                    Ok(())
                } => result,
            }
        })
    }

    fn transcribe<'a>(
        &'a self,
        wav: Vec<u8>,
        _file_name: &'a str,
        _prompt: Option<&'a str>,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(CANCELLED_MESSAGE.into());
            }
            if wav.len() <= 44 {
                return Err(EMPTY_AUDIO_MESSAGE.into());
            }
            tokio::select! {
                biased;
                _ = cancel.cancelled() => Err(ABORTED_MESSAGE.into()),
                result = async {
                    let mut slot = self.watcher.lock().await;
                    // While a request is in flight the watcher is owned by this
                    // future. Cancellation or a protocol error kills the process
                    // so a late reply cannot be paired with the next audio chunk.
                    let mut watcher = match slot.take() {
                        Some(watcher) => watcher,
                        None => self.start().await?,
                    };
                    let file = PrivateWav::write(&wav)?;
                    let reply = tokio::time::timeout(SPEECH_TIMEOUT, watcher.transcribe(&file.path)).await
                        .map_err(|_| CHUNK_TIMEOUT.to_string())??;
                    *slot = Some(watcher);
                    Ok(reply)
                } => result,
            }
        })
    }
}

struct Watcher {
    // Drop kills an in-flight process, including a model download or a stuck
    // permission prompt, through Command::kill_on_drop.
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Watcher {
    fn start(executable: &Path, locale: &str) -> Result<Self, String> {
        let mut child = Command::new(executable)
            .args(["--watch", "--locale", locale])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("Could not start SpeechAnalyzer: {e}"))?;
        let stdin = child.stdin.take().expect("piped speech stdin");
        let stdout = BufReader::new(child.stdout.take().expect("piped speech stdout"));
        Ok(Self {
            _child: child,
            stdin,
            stdout,
        })
    }

    async fn line(&mut self) -> Result<String, String> {
        let mut line = String::new();
        if self
            .stdout
            .read_line(&mut line)
            .await
            .map_err(|e| format!("Could not read SpeechAnalyzer output: {e}"))?
            == 0
        {
            return Err("SpeechAnalyzer stopped unexpectedly. macOS 26 or later is required for on-device transcription.".into());
        }
        Ok(line)
    }

    async fn transcribe(&mut self, path: &Path) -> Result<String, String> {
        let path = path
            .to_str()
            .filter(|path| !path.contains(['\r', '\n']))
            .ok_or("The temporary audio path is unsupported by SpeechAnalyzer.")?;
        self.stdin
            .write_all(format!("{path}\n").as_bytes())
            .await
            .map_err(|e| format!("Could not send audio to SpeechAnalyzer: {e}"))?;
        decode_reply(&self.line().await?)
    }
}

fn decode_reply(line: &str) -> Result<String, String> {
    let json: Value = serde_json::from_str(line).map_err(|_| "Bad SpeechAnalyzer output.")?;
    match json.get("ok").and_then(Value::as_bool) {
        Some(true) => Ok(json.get("text").and_then(Value::as_str).unwrap_or_default().trim().to_string()),
        Some(false) => Err(json.get("error").and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty())
            .unwrap_or("SpeechAnalyzer failed. Allow Commit Bird Speech in System Settings → Privacy & Security → Speech Recognition.").into()),
        None => Err("Bad SpeechAnalyzer output.".into()),
    }
}

struct PrivateWav {
    directory: PathBuf,
    path: PathBuf,
}

impl PrivateWav {
    fn write(wav: &[u8]) -> Result<Self, String> {
        let directory =
            std::env::temp_dir().join(format!("commit-bird-speech-{}", uuid::Uuid::new_v4()));
        create_private_dir(&directory)
            .map_err(|e| format!("Could not create temporary speech directory: {e}"))?;
        let pending = Self {
            path: directory.join("chunk.wav"),
            directory,
        };
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&pending.path)
            .map_err(|e| format!("Could not create temporary audio: {e}"))?;
        file.write_all(wav)
            .map_err(|e| format!("Could not write temporary audio: {e}"))?;
        Ok(pending)
    }
}

impl Drop for PrivateWav {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_dir(&self.directory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    struct FakeHelper(PathBuf);

    impl FakeHelper {
        fn new(script: &str) -> Self {
            let directory =
                std::env::temp_dir().join(format!("commit-bird-speech-test-{}", uuid::Uuid::new_v4()));
            create_private_dir(&directory).unwrap();
            let executable = directory.join("speech-test");
            std::fs::write(&executable, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
            Self(directory)
        }

        fn transcriber(&self) -> MacosTranscriber {
            MacosTranscriber {
                executable: self.0.join("speech-test"),
                locale: "pt-BR".into(),
                watcher: Mutex::new(None),
            }
        }
    }

    impl Drop for FakeHelper {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn speech_replies_trim_text_accept_silence_and_preserve_errors() {
        assert_eq!(
            decode_reply(r#"{"ok":true,"text":" hello "}"#),
            Ok("hello".into())
        );
        assert_eq!(decode_reply(r#"{"ok":true,"text":""}"#), Ok(String::new()));
        assert_eq!(
            decode_reply(r#"{"ok":false,"error":"Denied"}"#),
            Err("Denied".into())
        );
        assert!(decode_reply("READY").is_err());
    }

    #[test]
    fn private_audio_is_removed_on_drop() {
        let wav = PrivateWav::write(b"private test data").unwrap();
        let saved = wav.path.clone();
        assert_eq!(std::fs::read(&saved).unwrap(), b"private test data");
        assert_eq!(
            std::fs::metadata(&saved).unwrap().permissions().mode() & 0o777,
            0o600
        );
        drop(wav);
        assert!(!saved.exists());
    }

    #[tokio::test]
    async fn watch_process_is_reused_with_locale_and_private_wav_path() {
        let helper = FakeHelper::new(
            r#"
[ "$1" = --watch ] && [ "$2" = --locale ] && [ "$3" = pt-BR ] || exit 2
printf 'READY\n'
n=0
while IFS= read -r path; do
    [ -f "$path" ] || exit 3
    printf '%s' "$path" > "${0%/*}/last-path"
    n=$((n+1))
    printf '{"ok":true,"text":"clip %s"}\n' "$n"
done
"#,
        );
        let transcriber = helper.transcriber();
        transcriber.prepare(CancellationToken::new()).await.unwrap();
        for n in 1..=2 {
            let text = transcriber
                .transcribe(vec![0; 100], "clip.wav", None, CancellationToken::new())
                .await
                .unwrap();
            assert_eq!(text, format!("clip {n}"));
            let path = std::fs::read_to_string(helper.0.join("last-path")).unwrap();
            assert!(!Path::new(&path).exists());
        }
    }

    #[tokio::test]
    async fn authorization_failure_is_reported_at_prepare() {
        let helper = FakeHelper::new("printf '{\"ok\":false,\"error\":\"Speech denied\"}\\n'");
        let transcriber = helper.transcriber();
        assert_eq!(
            transcriber.prepare(CancellationToken::new()).await,
            Err("Speech denied".into())
        );
        assert!(transcriber.watcher.lock().await.is_none());
    }

    #[tokio::test]
    async fn cancelling_a_chunk_discards_the_process_and_wav() {
        let helper = FakeHelper::new(
            r#"
printf 'READY\n'
IFS= read -r path
printf '%s' "$path" > "${0%/*}/in-flight"
# Block on stdin instead of starting another process.
IFS= read -r ignored
"#,
        );
        let transcriber = std::sync::Arc::new(helper.transcriber());
        transcriber.prepare(CancellationToken::new()).await.unwrap();
        let cancel = CancellationToken::new();
        let worker = transcriber.clone();
        let child_cancel = cancel.clone();
        let pending = tokio::spawn(async move {
            worker
                .transcribe(vec![0; 100], "clip.wav", None, child_cancel)
                .await
        });
        let marker = helper.0.join("in-flight");
        let path = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if let Ok(path) = std::fs::read_to_string(&marker)
                    && !path.is_empty()
                    && Path::new(&path).is_file()
                {
                    break path;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        cancel.cancel();
        assert_eq!(pending.await.unwrap(), Err(ABORTED_MESSAGE.into()));
        assert!(!Path::new(&path).exists());
        assert!(transcriber.watcher.lock().await.is_none());
        transcriber.prepare(CancellationToken::new()).await.unwrap();
        assert!(transcriber.watcher.lock().await.is_some());
    }
}
