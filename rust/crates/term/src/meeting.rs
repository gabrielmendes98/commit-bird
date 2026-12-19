//! One answer of Codex for the meeting assistant, without a terminal and without any tool: see
//! [`crate::cli::meeting_args`]. What was said, asked and seen goes in over stdin and in picture
//! files of a folder of its own, never in a command line. Nothing here writes a log, and an
//! error never carries a text of the CLI, which could repeat what was said.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::cli::{meeting_args, windows_sandbox};
use crate::environment::of_another_account;
use crate::headless::{Cancel, Job, RunError, Scratch, read_answer};

/// Characters Codex takes in one message: 1,048,576. A little stays for its own.
const TEXT_MAX: usize = 1_000_000;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The kinds of items in the events of Codex that say that a tool did something.
const TOOLS: [&str; 4] = ["command_execution", "file_change", "mcp_tool_call", "web_search"];

/// A question for Codex with everything it needs to know.
pub struct MeetingRun {
    /// From [`crate::find_cli`] for [`crate::Cli::Codex`].
    pub cli: PathBuf,
    /// The instructions and the content.
    pub text: String,
    /// PNG files.
    pub images: Vec<Vec<u8>>,
    /// `None`: the model Codex uses by itself.
    pub model: Option<String>,
    pub timeout: Duration,
    /// Bytes of output after which the run is ended.
    pub output_limit: usize,
}

/// Why there is no answer, in a sentence that says what to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeetingError {
    NotInstalled,
    SignedOut,
    /// The account or this version does not have the model.
    Model,
    /// This version does not know an option that keeps the tools off.
    Unsupported,
    /// The plan of the account is used up for now.
    Limit,
    TooLong,
    BadImage,
    TimedOut,
    Cancelled,
    TooLarge,
    /// A tool ran although all are off, so the answer is not used.
    UsedTool,
    NoAnswer,
    Failed,
}

impl std::fmt::Display for MeetingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotInstalled => "Codex was not found on this PC. Install it, then check again in Settings.",
            Self::SignedOut => "Codex is not signed in. Open Codex, sign in, then try again.",
            Self::Model => "Codex cannot use the model in Settings with this account. Choose another one.",
            Self::Unsupported => "This version of Codex is too old for the assistant. Update Codex, then try again.",
            Self::Limit => "The usage limit of your Codex plan is reached. Try again later, or choose another provider in Settings.",
            Self::TooLong => "This is too long for one question to Codex.",
            Self::BadImage => "The screenshot could not be read, so Codex was not asked.",
            Self::TimedOut => "Codex took too long and was stopped.",
            Self::Cancelled => "The question was stopped.",
            Self::TooLarge => "Codex gave too much output and was stopped.",
            Self::UsedTool => "Codex used a tool, which it must not do here, so its answer was dropped.",
            Self::NoAnswer => "Codex gave no answer. Try again.",
            Self::Failed => "Codex could not answer. Check your connection and that Codex works by itself, then try again.",
        })
    }
}

/// Whether a text can be the name of a model. It becomes an argument of Codex.
pub fn is_model_id(id: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-._:/".contains(c);
    id.len() <= 100 && id.starts_with(|c: char| c.is_ascii_alphanumeric()) && id.chars().all(plain)
}

impl MeetingRun {
    /// Asks Codex and waits for the answer: call it from a worker. When this returns, Codex and
    /// everything it started have ended, and the files of the question are gone.
    pub fn run(&self, cancel: &Cancel) -> Result<String, MeetingError> {
        if cancel.is_cancelled() {
            return Err(MeetingError::Cancelled);
        }
        if !(self.cli.is_absolute() && self.cli.is_file()) {
            return Err(MeetingError::NotInstalled);
        }
        if self.text.chars().count() > TEXT_MAX {
            return Err(MeetingError::TooLong);
        }
        if self.model.as_deref().is_some_and(|id| !is_model_id(id)) {
            return Err(MeetingError::Model);
        }
        // Codex leaves out a picture it cannot read and answers without it.
        if self.images.iter().any(|image| !image.starts_with(PNG)) {
            return Err(MeetingError::BadImage);
        }
        let scratch = Scratch::new("meeting").ok_or(MeetingError::Failed)?;
        let (answer, work) = (scratch.0.join("answer.txt"), scratch.0.join("work"));
        std::fs::create_dir(&work).map_err(|_| MeetingError::Failed)?;
        let mut images = Vec::new();
        for (number, image) in self.images.iter().enumerate() {
            let path = scratch.0.join(format!("image-{}.png", number + 1));
            std::fs::write(&path, image).map_err(|_| MeetingError::Failed)?;
            images.push(path);
        }
        let job = Job {
            cli: &self.cli,
            args: meeting_args(&answer, &images, self.model.as_deref(), windows_sandbox()),
            cwd: &work,
            timeout: self.timeout,
            output_limit: self.output_limit,
            input: Some(self.text.clone().into_bytes()),
            without: of_another_account(),
        };
        let output = job.execute(cancel).map_err(|error| match error {
            RunError::NotInstalled => MeetingError::NotInstalled,
            RunError::TimedOut => MeetingError::TimedOut,
            RunError::Cancelled => MeetingError::Cancelled,
            RunError::TooLarge => MeetingError::TooLarge,
            _ => MeetingError::Failed,
        })?;
        let events: Vec<Value> = output.stdout.split(|b| *b == b'\n').filter_map(|line| serde_json::from_slice(line).ok()).collect();
        if events.iter().any(used_a_tool) {
            return Err(MeetingError::UsedTool);
        }
        if !output.success {
            return Err(why(&events, &output.errors));
        }
        self.read(&answer)
    }

    fn read(&self, answer: &Path) -> Result<String, MeetingError> {
        read_answer(answer, self.output_limit).map_err(|error| if error == RunError::TooLarge { MeetingError::TooLarge } else { MeetingError::NoAnswer })
    }
}

fn used_a_tool(event: &Value) -> bool {
    let kind = event.pointer("/item/type").and_then(Value::as_str).unwrap_or_default();
    event["type"] == "item.completed" && TOOLS.contains(&kind)
}

/// What went wrong, from the error events and the end of the error output. Known words only.
fn why(events: &[Value], errors: &str) -> MeetingError {
    let told = events.iter().filter(|e| e["type"] == "error" || e["type"] == "turn.failed");
    let mut text: String = told.filter_map(|e| e["message"].as_str().or_else(|| e.pointer("/error/message")?.as_str())).collect();
    text.push_str(errors);
    let text = text.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| text.contains(word));
    if has(&["not logged in", "codex login", "401 unauthorized", "sign in again", "log in again"]) {
        MeetingError::SignedOut
    } else if has(&["unknown configuration field", "unexpected argument", "unrecognized"]) {
        MeetingError::Unsupported
    } else if has(&["usage limit", "rate limit", "quota"]) {
        MeetingError::Limit
    } else if has(&["context window", "maximum length", "too long"]) {
        MeetingError::TooLong
    } else if has(&["model is not supported", "model does not exist", "requires a newer version of codex"]) {
        MeetingError::Model
    } else {
        MeetingError::Failed
    }
}
