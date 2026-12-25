//! `commit-bird-fake-cli`: a stand-in for Claude Code and Codex used by tests. The real CLIs are
//! never started by any test. Copy the program as `claude.exe` or `codex.exe` (or name the CLI
//! in the scenario) and give the app its path in `COMMIT_BIRD_CLAUDE` / `COMMIT_BIRD_CODEX`.
//!
//! It reads the scenario named in `FAKE_CLI_SCENARIO` (or `fake-cli-scenario.json` next to the
//! program) and appends JSON lines to `FAKE_CLI_LOG` (or `fake-cli-log.jsonl` next to it):
//! - `{event: "start", cli, program, pid, args, cwd, env: [names only, never a value], headless,
//!   stdin_terminal, stdout_terminal, console_window, stdin: text | null, images: [bytes],
//!   refused}`. `stdin` is what a headless run was given there (at most 64 KiB of it), and
//!   `images` how large the files after each `--image` are (-1: not a PNG file).
//! - `{event: "answer", pid, question, answer}` for each question that was answered.
//! - `{event: "exit", pid, code}`; missing when the process was ended from outside.
//!
//! `--version` answers like the named CLI. A flag that turns the questions or the sandbox off
//! (`dangerously`, `bypass`, `yolo`, `full-auto`, `danger-full-access`, an approval of `never`)
//! is refused: exit 2, logged with `"refused": true`, no step is run.
//!
//! Scenario format:
//! ```text
//! { cli?: "claude" | "codex",  // else from the program name, else `exec` means Codex
//!   version?: text,
//!   runs: [{ when?: {headless?: bool, args_contain?: text, cwd_contains?: text, stdin_contains?: text,
//!                    call?: n},  // the n-th start in this log
//!            steps: [step] }],  // the first run that matches
//!   steps?: [step] }            // instead of `runs`, when there is only one
//! step:
//!   {print: text}                  // stdout, as it is
//!   {stderr: text}
//!   {wait_ms: n}
//!   {flood: bytes}                 // numbered lines on stdout
//!   {ask: text, yes?: [step], no?: [step]}
//!                                  // "text (y/n) ", then waits for a line; `y` runs `yes`,
//!                                  // anything else `no`; without an answer it ends with 1
//!   {echo_lines: true}             // a prompt that repeats each line until `/exit` or the end
//!   {write_file: {path, text}}     // in the working folder
//!   {commit: {in?: folder | "*", file, text, message}}
//!                                  // writes the file and commits it with git; `*` is every
//!                                  // worktree directly below the working folder, and what is
//!                                  // used without `in` when the folder itself is none
//!   {child: file}                  // starts a child that rewrites the file every 50 ms for a
//!                                  // minute, to test that ending the CLI ends its children
//!   {answer: text, error?: true}   // the final message, in the output format of the CLI
//!   {review: json}                 // the same, with this JSON as the text; `{path}` in it is the
//!                                  // first path of the first `diffs/*.patch`, `{repository}` the
//!                                  // name that REVIEW.md gives that patch (else its file name)
//!   {exit: code}
//! ```
//! Files stay inside the working folder: an absolute path or one with `..` is an error (exit 4).
//! `--dump-scenario <work|review_ready|review_findings|flood|failed>` prints a ready-made one.

use std::io::{BufRead, IsTerminal, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const HEARTBEAT_ARG: &str = "--heartbeat";
const STDIN_LOGGED: usize = 64 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Claude,
    Codex,
}

/// The file named by `name`, or `sibling` next to this program.
fn file_for(name: &str, sibling: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| Some(std::env::current_exe().ok()?.parent()?.join(sibling)))
}

fn log(line: Value) {
    let Some(file) = file_for("FAKE_CLI_LOG", "fake-cli-log.jsonl") else { return };
    if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = out.write_all(format!("{line}\n").as_bytes());
    }
}

/// How often the program was started before, by this log.
fn earlier_starts() -> i64 {
    let text = file_for("FAKE_CLI_LOG", "fake-cli-log.jsonl").and_then(|file| std::fs::read_to_string(file).ok()).unwrap_or_default();
    text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|l| l["event"] == "start").count() as i64
}

/// An option, or the value right after one, that would turn off the questions or the sandbox.
/// A text with spaces (a prompt) is not an option.
fn is_dangerous(args: &[String]) -> bool {
    args.iter().enumerate().any(|(i, arg)| {
        let option = arg.starts_with('-') || (i > 0 && args[i - 1].starts_with('-'));
        let lower = arg.to_ascii_lowercase();
        let never = lower == "never" || lower.ends_with("=never") || lower.ends_with("=\"never\"");
        option && !arg.contains(char::is_whitespace) && (never || ["dangerously", "bypass", "yolo", "full-auto", "danger-full-access"].iter().any(|word| lower.contains(word)))
    })
}

struct Run {
    kind: Kind,
    headless: bool,
    args: Vec<String>,
    cwd: PathBuf,
    stdin: Option<String>,
}

/// Why a run ended before its last step.
struct End(i32);

impl Run {
    /// The value of an option, as `--name value` or `--name=value`.
    fn option(&self, names: &[&str]) -> Option<&str> {
        self.args.iter().enumerate().find_map(|(i, arg)| {
            names.iter().find_map(|name| if arg == name { self.args.get(i + 1).map(String::as_str) } else { arg.strip_prefix(name)?.strip_prefix('=') })
        })
    }

    fn matches(&self, when: &Value) -> bool {
        when["headless"].as_bool().is_none_or(|h| h == self.headless)
            && when["args_contain"].as_str().is_none_or(|text| self.args.iter().any(|a| a.contains(text)))
            && when["cwd_contains"].as_str().is_none_or(|text| self.cwd.to_string_lossy().contains(text))
            && when["stdin_contains"].as_str().is_none_or(|text| self.stdin.as_deref().is_some_and(|given| given.contains(text)))
            && when["call"].as_i64().is_none_or(|n| n == earlier_starts())
    }

    /// `path` inside the working folder; nothing else can be written.
    fn inside(&self, path: &str) -> Result<PathBuf, End> {
        let relative = Path::new(path);
        if path.is_empty() || !relative.components().all(|c| matches!(c, Component::Normal(_))) {
            eprintln!("fake cli: {path} is not inside the working folder");
            return Err(End(4));
        }
        Ok(self.cwd.join(relative))
    }

    fn write_file(&self, path: &str, text: &str) -> Result<PathBuf, End> {
        let file = self.inside(path)?;
        let written = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, text));
        written.map(|()| file).map_err(|error| {
            eprintln!("fake cli: {path}: {error}");
            End(4)
        })
    }

    /// The worktrees a commit goes to, relative to the working folder.
    fn worktrees(&self, named: Option<&str>) -> Vec<String> {
        match named {
            Some(folder) if folder != "*" => vec![folder.to_string()],
            None if self.cwd.join(".git").exists() => vec![String::new()],
            _ => {
                let entries = std::fs::read_dir(&self.cwd).into_iter().flatten().flatten();
                let mut all: Vec<String> = entries.filter(|e| e.path().join(".git").exists()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
                all.sort();
                all
            }
        }
    }

    fn commit(&self, step: &Value) -> Result<(), End> {
        let text = |key: &str, default: &str| step[key].as_str().unwrap_or(default).to_string();
        let (file, content, message) = (text("file", "fake-cli.txt"), text("text", "made by the fake CLI\n"), text("message", "Work of the fake CLI"));
        let folders = self.worktrees(step["in"].as_str());
        if folders.is_empty() {
            eprintln!("fake cli: no worktree to commit in");
            return Err(End(4));
        }
        for folder in folders {
            let path = if folder.is_empty() { file.clone() } else { format!("{folder}/{file}") };
            self.write_file(&path, &content)?;
            let dir = if folder.is_empty() { self.cwd.clone() } else { self.inside(&folder)? };
            for args in [vec!["add", "--", file.as_str()], vec!["commit", "--quiet", "-m", message.as_str()]] {
                // Nothing of the person is used: no home folder, no global or system settings, no
                // hooks, no signing.
                let none = dir.join(".git").join("no-such-file");
                let done = Command::new("git")
                    .args(["-c", "core.hooksPath=no-such-folder", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
                    .args(&args)
                    .current_dir(&dir)
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .envs(["GIT_CONFIG_GLOBAL", "HOME", "USERPROFILE", "XDG_CONFIG_HOME"].map(|name| (name, &none)))
                    .env("GIT_TERMINAL_PROMPT", "0")
                    .envs([("GIT_AUTHOR_NAME", "Fake CLI"), ("GIT_AUTHOR_EMAIL", "fake@example.invalid"), ("GIT_COMMITTER_NAME", "Fake CLI"), ("GIT_COMMITTER_EMAIL", "fake@example.invalid")])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .status();
                if !done.is_ok_and(|status| status.success()) {
                    eprintln!("fake cli: git {} failed in {folder}", args[0]);
                    return Err(End(4));
                }
            }
        }
        Ok(())
    }

    /// The final message, the way the CLI prints it.
    fn answer(&self, text: &str, error: bool) -> Result<(), End> {
        match (self.kind, self.headless) {
            (_, false) => say(&format!("{text}\n")),
            (Kind::Claude, true) => claude_answer(self.option(&["--output-format"]).unwrap_or("text"), text, error),
            (Kind::Codex, true) => {
                // Progress goes to stderr, the final message to stdout, and with `-o` also to a
                // file (learn.chatgpt.com/docs/non-interactive-mode; codex-rs/exec/src/cli.rs in
                // github.com/openai/codex).
                eprintln!("OpenAI Codex (fake)\n--------\nthinking");
                if let Some(file) = self.option(&["-o", "--output-last-message"]).filter(|_| !error) {
                    let _ = std::fs::write(self.cwd.join(file), text);
                }
                codex_answer(self.args.iter().any(|a| a == "--json"), text, error);
            }
        }
        if error { Err(End(1)) } else { Ok(()) }
    }

    fn steps(&self, steps: &Value) -> Result<(), End> {
        for step in steps.as_array().into_iter().flatten() {
            self.step(step)?;
        }
        Ok(())
    }

    fn step(&self, step: &Value) -> Result<(), End> {
        let Some(map) = step.as_object() else { return Err(unknown(step)) };
        let has = |key: &str| map.contains_key(key);
        if let Some(text) = step["print"].as_str() {
            say(text);
        } else if let Some(text) = step["stderr"].as_str() {
            eprint!("{text}");
        } else if let Some(ms) = step["wait_ms"].as_u64() {
            std::thread::sleep(Duration::from_millis(ms));
        } else if let Some(bytes) = step["flood"].as_u64() {
            flood(bytes);
        } else if let Some(question) = step["ask"].as_str() {
            say(&format!("{question} (y/n) "));
            let Some(answer) = read_line() else { return Err(End(1)) };
            log(json!({"event": "answer", "pid": std::process::id(), "question": question, "answer": answer}));
            self.steps(&step[if answer.eq_ignore_ascii_case("y") { "yes" } else { "no" }])?;
        } else if step["echo_lines"] == true {
            say("> ");
            while let Some(line) = read_line().filter(|line| line != "/exit") {
                say(&format!("you wrote: {line}\n> "));
            }
        } else if has("write_file") {
            let file = &step["write_file"];
            self.write_file(file["path"].as_str().unwrap_or(""), file["text"].as_str().unwrap_or(""))?;
        } else if has("commit") {
            self.commit(&step["commit"])?;
        } else if let Some(file) = step["child"].as_str() {
            let file = self.inside(file)?;
            let me = std::env::current_exe().map_err(|_| End(4))?;
            // The child shares our pipes or terminal, as a real helper process would.
            Command::new(me).arg(HEARTBEAT_ARG).arg(file).spawn().map_err(|_| End(4))?;
        } else if let Some(text) = step["answer"].as_str() {
            self.answer(text, step["error"] == true)?;
        } else if has("review") {
            let (repository, path) = self.first_change();
            let mut review = step["review"].clone();
            fill(&mut review, &repository, &path);
            self.answer(&review.to_string(), false)?;
        } else if let Some(code) = step["exit"].as_i64() {
            return Err(End(code as i32));
        } else {
            return Err(unknown(step));
        }
        Ok(())
    }

    /// The name and the first path of the first `diffs/*.patch` in the working folder.
    fn first_change(&self) -> (String, String) {
        let entries = std::fs::read_dir(self.cwd.join("diffs")).into_iter().flatten().flatten();
        let mut patches: Vec<PathBuf> = entries.map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "patch")).collect();
        patches.sort();
        let Some(first) = patches.first() else { return (String::new(), String::new()) };
        let text = String::from_utf8_lossy(&std::fs::read(first).unwrap_or_default()).into_owned();
        let path = text.lines().find_map(|l| l.strip_prefix("+++ b/")).unwrap_or("").trim_end().to_string();
        // `- "name": `diffs/file.patch``, as the app lists it.
        let file = format!("`diffs/{}`", first.file_name().unwrap_or_default().to_string_lossy());
        let task = std::fs::read_to_string(self.cwd.join("REVIEW.md")).unwrap_or_default();
        let named = task.lines().find_map(|l| l.strip_prefix("- ")?.split_once(&file)).and_then(|(name, _)| serde_json::from_str(name.trim_end().strip_suffix(':')?).ok());
        (named.unwrap_or_else(|| first.file_stem().unwrap_or_default().to_string_lossy().into_owned()), path)
    }
}

fn unknown(step: &Value) -> End {
    eprintln!("fake cli: this step is not known: {step}");
    End(3)
}

/// Replaces the two placeholders in every string.
fn fill(value: &mut Value, repository: &str, path: &str) {
    match value {
        Value::String(text) => *text = text.replace("{repository}", repository).replace("{path}", path),
        Value::Array(items) => items.iter_mut().for_each(|item| fill(item, repository, path)),
        Value::Object(map) => map.values_mut().for_each(|item| fill(item, repository, path)),
        _ => {}
    }
}

fn say(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
}

/// A line of input without its end; `None` when there is no more.
fn read_line() -> Option<String> {
    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line).ok()?;
    (read > 0).then(|| line.trim_end_matches(['\r', '\n']).to_string())
}

fn flood(bytes: u64) {
    let mut out = std::io::stdout().lock();
    let (mut sent, mut n) = (0, 0u64);
    while sent < bytes {
        n += 1;
        let line = format!("{n:08} {}\n", "x".repeat(70));
        if out.write_all(line.as_bytes()).is_err() {
            return;
        }
        sent += line.len() as u64;
    }
    let _ = out.flush();
}

/// `claude -p --output-format json` prints one result object. When the API failed, `is_error` is
/// true while `subtype` is still `success` (code.claude.com/docs/en/headless and
/// code.claude.com/docs/en/agent-sdk/typescript, `SDKResultMessage`).
fn claude_answer(format: &str, text: &str, error: bool) {
    if format == "text" {
        return say(&format!("{text}\n"));
    }
    let result = json!({
        "type": "result", "subtype": "success", "is_error": error, "duration_ms": 1234, "duration_api_ms": 1200, "num_turns": 1, "result": text, "stop_reason": "end_turn",
        "session_id": "00000000-0000-4000-8000-000000000000", "total_cost_usd": 0.0123, "usage": {"input_tokens": 10, "output_tokens": 20}, "modelUsage": {},
        "permission_denials": [], "uuid": "00000000-0000-4000-8000-000000000001"
    });
    say(&format!("{result}\n"));
}

/// The final message of `codex exec`, or with `--json` its events, one per line
/// (github.com/openai/codex, codex-rs/exec/src/exec_events.rs).
fn codex_answer(events: bool, text: &str, error: bool) {
    if !events {
        if error {
            eprintln!("ERROR: {text}");
        } else {
            say(&format!("{text}\n"));
        }
        return;
    }
    let last = if error {
        vec![json!({"type": "error", "message": text}), json!({"type": "turn.failed", "error": {"message": text}})]
    } else {
        vec![
            json!({"type": "item.completed", "item": {"id": "item_1", "type": "agent_message", "text": text}}),
            json!({"type": "turn.completed", "usage": {"input_tokens": 10, "cached_input_tokens": 0, "output_tokens": 20, "reasoning_output_tokens": 0}}),
        ]
    };
    for event in [json!({"type": "thread.started", "thread_id": "00000000-0000-4000-8000-000000000000"}), json!({"type": "turn.started"})].into_iter().chain(last) {
        say(&format!("{event}\n"));
    }
}

/// What a headless run was given on stdin: read to its end, but like the real CLI it does not
/// wait for ever on a pipe that nobody closes.
fn piped_text() -> Option<String> {
    if std::io::stdin().is_terminal() {
        return None;
    }
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = std::io::stdin().take(8 * 1024 * 1024).read_to_end(&mut bytes);
        let _ = send.send(bytes);
    });
    let bytes = receive.recv_timeout(Duration::from_secs(3)).ok()?;
    Some(String::from_utf8_lossy(&bytes[..bytes.len().min(STDIN_LOGGED)]).into_owned())
}

#[cfg(windows)]
fn has_console_window() -> bool {
    unsafe extern "system" {
        fn GetConsoleWindow() -> *mut std::ffi::c_void;
    }
    // SAFETY: a call without arguments that only reads the process's console state.
    !unsafe { GetConsoleWindow() }.is_null()
}

#[cfg(not(windows))]
fn has_console_window() -> bool {
    false
}

fn heartbeat(file: &str) -> i32 {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(60) {
        let _ = std::fs::write(file, started.elapsed().as_nanos().to_string());
        std::thread::sleep(Duration::from_millis(50));
    }
    0
}

/// How large the pictures of this start are, -1 for a file that is no PNG.
fn images(args: &[String]) -> Vec<i64> {
    let files = args.windows(2).filter(|pair| pair[0] == "--image").map(|pair| std::fs::read(&pair[1]).unwrap_or_default());
    files.map(|bytes| if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { bytes.len() as i64 } else { -1 }).collect()
}

/// The program: returns the exit code.
pub fn main_exit() -> i32 {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["auth", "status"] => {
            let paid = std::env::var_os("FAKE_CLI_NO_PLAN").is_none();
            println!("{}", serde_json::json!({"loggedIn":paid,"authMethod":"claude.ai","subscriptionType":"pro"}));
            return 0;
        }
        ["app-server", "--listen", "stdio://"] => {
            use std::io::{BufRead, Write};
            let plan = if std::env::var_os("FAKE_CLI_NO_PLAN").is_some() { "free" } else { "plus" };
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { return 2 };
                let result = match v["method"].as_str() {
                    Some("initialize") => serde_json::json!({}),
                    Some("initialized") => continue,
                    Some("account/read") => serde_json::json!({"account":{"type":"chatgpt","planType":plan},"requiresOpenaiAuth":true}),
                    Some("account/rateLimits/read") => serde_json::json!({"rateLimits":{"planType":plan}}),
                    _ => return 2,
                };
                println!("{}", serde_json::json!({"id":v["id"],"result":result}));
                let _ = std::io::stdout().flush();
            }
            return 0;
        }
        ["--dump-scenario", name] => {
            return match scenarios::named(name) {
                Some(scenario) => {
                    println!("{scenario}");
                    0
                }
                None => 2,
            };
        }
        [HEARTBEAT_ARG, file] => return heartbeat(file),
        _ => {}
    }
    let scenario: Value = file_for("FAKE_CLI_SCENARIO", "fake-cli-scenario.json").and_then(|file| std::fs::read_to_string(file).ok()).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or(Value::Null);
    let program = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
    let exec = args.iter().any(|a| a == "exec");
    let kind = match scenario["cli"].as_str() {
        Some("codex") => Kind::Codex,
        Some(_) => Kind::Claude,
        None if program.to_ascii_lowercase().contains("codex") => Kind::Codex,
        None if program.to_ascii_lowercase().contains("claude") || !exec => Kind::Claude,
        None => Kind::Codex,
    };
    let version = args.iter().any(|a| a == "--version" || a == "-V");
    let headless = !version && if kind == Kind::Claude { args.iter().any(|a| a == "-p" || a == "--print") } else { exec };
    let refused = is_dangerous(&args);
    let stdin = if headless && !refused { piped_text() } else { None };
    let mut names: Vec<String> = std::env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned()).collect();
    names.sort();
    let cwd = std::env::current_dir().unwrap_or_default();
    log(json!({
        "event": "start", "cli": if kind == Kind::Claude { "claude" } else { "codex" }, "program": program, "pid": std::process::id(), "args": args, "cwd": cwd.to_string_lossy(), "env": names,
        "headless": headless, "stdin_terminal": std::io::stdin().is_terminal(), "stdout_terminal": std::io::stdout().is_terminal(), "console_window": has_console_window(), "stdin": stdin, "images": images(&args), "refused": refused,
    }));
    let code = if refused {
        eprintln!("fake cli: refused option");
        2
    } else if version {
        let known = if kind == Kind::Claude { "2.1.30 (Claude Code)" } else { "codex-cli 0.98.0" };
        println!("{}", scenario["version"].as_str().unwrap_or(known));
        0
    } else {
        let run = Run { kind, headless, args, cwd, stdin };
        let chosen = match scenario["runs"].as_array() {
            Some(runs) => runs.iter().find(|r| run.matches(&r["when"])).map(|r| r["steps"].clone()),
            None => Some(scenario["steps"].clone()).filter(Value::is_array),
        };
        match chosen.map(|steps| run.steps(&steps)) {
            Some(Ok(())) => 0,
            Some(Err(End(code))) => code,
            None => {
                eprintln!("fake cli: the scenario has no run for this call");
                3
            }
        }
    };
    log(json!({"event": "exit", "pid": std::process::id(), "code": code}));
    code
}

/// Ready-made scenarios, for the tests and for `--dump-scenario`.
pub mod scenarios {
    use serde_json::{Value, json};

    /// A terminal run that asks once and then commits in every worktree.
    pub fn work() -> Value {
        json!({"steps": [
            {"print": "Reading TICKET.md\n"},
            {"ask": "Do you want to run the tests?", "yes": [{"print": "Tests passed\n"}], "no": [{"print": "Skipped\n"}]},
            {"commit": {"file": "login.txt", "text": "fixed\n", "message": "Repair the sign-in form"}},
            {"print": "Done\n"}
        ]})
    }

    /// A review without findings.
    pub fn review_ready() -> Value {
        json!({"steps": [{"review": {"verdict": "ready", "summary": "The change does what the ticket asks.", "findings": []}}]})
    }

    /// A review with one finding about the first file of the first diff.
    pub fn review_findings() -> Value {
        json!({"steps": [{"review": {"verdict": "needs_changes", "summary": "One case is missing.", "findings": [
            {"repository": "{repository}", "path": "{path}", "line": 1, "severity": "high", "title": "An empty name is accepted", "detail": "Nothing checks the length of the name."}
        ]}}]})
    }

    pub fn flood() -> Value {
        json!({"steps": [{"flood": 5_000_000}, {"print": "\nafter the flood\n"}]})
    }

    /// The service behind the CLI did not answer.
    pub fn failed() -> Value {
        json!({"steps": [{"answer": "API Error: 529 Overloaded", "error": true}]})
    }

    pub fn named(name: &str) -> Option<Value> {
        Some(match name {
            "work" => work(),
            "review_ready" => review_ready(),
            "review_findings" => review_findings(),
            "flood" => flood(),
            "failed" => failed(),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_options_can_be_dangerous() {
        let dangerous = |args: &[&str]| is_dangerous(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        for bad in [
            &["--dangerously-skip-permissions"][..],
            &["-p", "x", "--permission-mode", "bypassPermissions"],
            &["--permission-mode=bypassPermissions"],
            &["exec", "--full-auto"],
            &["--yolo"],
            &["--ask-for-approval", "never"],
            &["-c", "approval_policy=\"never\""],
            &["--sandbox", "danger-full-access"],
        ] {
            assert!(dangerous(bad), "{bad:?}");
        }
        for fine in [&["-p", "Never bypass the rules, and dangerously long words are fine"][..], &["exec", "--sandbox", "read-only", "Read REVIEW.md"], &["never"], &[]] {
            assert!(!dangerous(fine), "{fine:?}");
        }
    }

    #[test]
    fn placeholders_are_filled_everywhere() {
        let mut review = scenarios::review_findings()["steps"][0]["review"].clone();
        fill(&mut review, "api", "src/a.rs");
        assert_eq!((review["findings"][0]["repository"].as_str(), review["findings"][0]["path"].as_str()), (Some("api"), Some("src/a.rs")));
        assert!(["work", "review_ready", "review_findings", "flood", "failed"].iter().all(|n| scenarios::named(n).is_some()) && scenarios::named("x").is_none());
    }
}
