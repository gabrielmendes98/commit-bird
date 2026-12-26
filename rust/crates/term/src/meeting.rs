//! One CLI answer for the meeting assistant, without a terminal and without any tool: see
//! [`crate::cli::meeting_args`]. What was said, asked and seen goes in over stdin and in picture
//! files of a folder of its own, never in a command line. Nothing here writes a log, and an
//! error never carries a text of the CLI, which could repeat what was said.

use std::path::{Path, PathBuf};
use std::time::Duration;

use commit_bird_core::capture_temp::MeetingFiles;
use serde_json::Value;

use crate::cli::{meeting_args, windows_sandbox};
use crate::environment::of_another_account;
use crate::Cli;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use crate::headless::{Cancel, Job, RunError, read_answer};

/// Characters Codex takes in one message: 1,048,576. A little stays for its own.
const TEXT_MAX: usize = 1_000_000;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The kinds of items in the events of Codex that say that a tool did something.
const TOOLS: [&str; 4] = ["command_execution", "file_change", "mcp_tool_call", "web_search"];

/// One meeting question for a local CLI.
pub struct MeetingRun {
    /// From [`crate::find_cli`] for the chosen CLI.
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
        f.write_str(&self.message_for(Cli::Codex))
    }
}

impl MeetingError {
    pub fn message_for(self, cli: Cli) -> String {
        let name = cli.name();
        match self {
            Self::NotInstalled => format!("{name} was not found on this PC. Install it, then check again in Settings."),
            Self::SignedOut => format!("{name} is not signed in. Open {name}, sign in, then try again."),
            Self::Model => format!("{name} cannot use the model in Settings with this account. Choose another one."),
            Self::Unsupported => format!("This version of {name} is too old for the assistant. Update {name}, then try again."),
            Self::Limit => format!("The usage limit of your {name} plan is reached. Try again later, or choose another provider in Settings."),
            Self::TooLong => format!("This is too long for one question to {name}."),
            Self::BadImage => format!("The screenshot could not be read, so {name} was not asked."),
            Self::TimedOut => format!("{name} took too long and was stopped."),
            Self::Cancelled => "The question was stopped.".into(),
            Self::TooLarge => format!("{name} gave too much output and was stopped."),
            Self::UsedTool => format!("{name} used a tool, which it must not do here, so its answer was dropped."),
            Self::NoAnswer => format!("{name} gave no answer. Try again."),
            Self::Failed => format!("{name} could not answer. Check your connection and that {name} works by itself, then try again."),
        }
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
        self.run_for(Cli::Codex, cancel)
    }

    /// Run the selected CLI using its local sign-in, with no access to project tools.
    pub fn run_for(&self, kind: Cli, cancel: &Cancel) -> Result<String, MeetingError> {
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
        let claude = kind == Cli::ClaudeCode;
        let files = MeetingFiles::new(if claude { &[] } else { &self.images }).map_err(|_| MeetingError::Failed)?;
        let (args, input) = if claude {
            // A single user message over stdin keeps meeting text and screenshots out of
            // command lines. Safe mode skips user customizations but keeps the CLI login.
            let mut args: Vec<std::ffi::OsString> = [
                "-p", "--safe-mode", "--input-format", "stream-json", "--output-format", "stream-json",
                "--verbose", "--no-session-persistence", "--permission-mode", "dontAsk",
                "--strict-mcp-config", "--disallowedTools", "mcp__*", "--tools", "",
            ].into_iter().map(Into::into).collect();
            if let Some(model) = &self.model {
                args.extend(["--model".into(), model.into()]);
            }
            let mut content = vec![serde_json::json!({"type":"text","text":self.text})];
            content.extend(self.images.iter().map(|png| serde_json::json!({
                "type":"image","source":{"type":"base64","media_type":"image/png","data":STANDARD.encode(png)}
            })));
            let message = serde_json::json!({"type":"user","message":{"role":"user","content":content}});
            (args, format!("{message}
").into_bytes())
        } else {
            (meeting_args(files.answer(), &files.images, self.model.as_deref(), windows_sandbox()), self.text.as_bytes().to_vec())
        };
        let job = Job {
            cli: &self.cli,
            args,
            cwd: &files.work,
            timeout: self.timeout,
            output_limit: self.output_limit,
            input: Some(input),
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
        if claude {
            return claude_result(&events, output.success, &output.errors);
        }
        if events.iter().any(used_a_tool) {
            return Err(MeetingError::UsedTool);
        }
        if !output.success {
            return Err(why(&events, &output.errors));
        }
        self.read(files.answer())
    }

    fn read(&self, answer: &Path) -> Result<String, MeetingError> {
        read_answer(answer, self.output_limit).map_err(|error| if error == RunError::TooLarge { MeetingError::TooLarge } else { MeetingError::NoAnswer })
    }
}

fn claude_result(events: &[Value], success: bool, errors: &str) -> Result<String, MeetingError> {
    if events.iter().any(|event| event.pointer("/message/content").and_then(Value::as_array)
        .is_some_and(|blocks| blocks.iter().any(|b| matches!(b["type"].as_str(), Some("tool_use" | "server_tool_use"))))) {
        return Err(MeetingError::UsedTool);
    }
    let result = events.iter().rev().find(|e| e["type"] == "result");
    if !success || result.is_some_and(|e| e["is_error"] != false || e["subtype"] != "success") {
        let detail = result.and_then(|e| e["result"].as_str()).unwrap_or_default();
        return Err(why(events, &format!("{errors}
{detail}")));
    }
    result.and_then(|e| e["result"].as_str()).map(str::trim).filter(|s| !s.is_empty())
        .map(String::from).ok_or(MeetingError::NoAnswer)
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
    if has(&["not logged in", "please run /login", "authentication_error", "codex login", "401 unauthorized", "sign in again", "log in again"]) {
        MeetingError::SignedOut
    } else if has(&["unknown configuration field", "unknown option", "unexpected argument", "unrecognized"]) {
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
