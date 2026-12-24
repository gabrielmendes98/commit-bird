//! `commit-bird-fake-cli` as Claude Code and as Codex. The real CLIs are never started: each test
//! copies the fake into its own folder, with its own scenario and log, and git only ever sees
//! repositories and settings of that folder.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use commit_bird_mock::cli::scenarios;
use serde_json::{Value, json};

struct Fake {
    dir: tempfile::TempDir,
    program: PathBuf,
    cwd: PathBuf,
}

impl Fake {
    fn new(name: &str, scenario: Value) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(env!("CARGO_BIN_EXE_commit-bird-fake-cli"), &program).unwrap();
        std::fs::write(dir.path().join("fake-cli-scenario.json"), scenario.to_string()).unwrap();
        let cwd = dir.path().join("work");
        std::fs::create_dir(&cwd).unwrap();
        Self { dir, program, cwd }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(&self.program);
        command.args(args).current_dir(&self.cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn with_input(&self, args: &[&str], input: &str) -> Output {
        let mut child = self.command(args).stdin(Stdio::piped()).spawn().unwrap();
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap()
    }

    fn log(&self) -> Vec<Value> {
        std::fs::read_to_string(self.dir.path().join("fake-cli-log.jsonl")).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    /// git with nothing of the person: its own home and no settings.
    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let home = self.dir.path();
        let out = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .env("HOME", home)
            .env("USERPROFILE", home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", home.join("no-gitconfig"))
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

#[test]
fn it_logs_what_it_was_started_with_but_no_value_of_the_environment() {
    let fake = Fake::new("claude", json!({"steps": [{"print": "hello\n"}, {"exit": 5}]}));
    let out = fake.command(&["--model", "x"]).env("SECRET_FOR_TEST", "value-that-must-not-be-logged").output().unwrap();
    assert_eq!((out.status.code(), text(&out.stdout).as_str()), (Some(5), "hello\n"));
    let log = fake.log();
    assert_eq!((log.len(), log[0]["event"].as_str(), log[1]["event"].as_str(), log[1]["code"].as_i64()), (2, Some("start"), Some("exit"), Some(5)));
    assert_eq!((&log[0]["args"], log[0]["cli"].as_str(), log[0]["headless"].as_bool(), log[0]["refused"].as_bool()), (&json!(["--model", "x"]), Some("claude"), Some(false), Some(false)));
    assert!(Path::new(log[0]["cwd"].as_str().unwrap()).ends_with("work"));
    assert!(log[0]["env"].as_array().unwrap().iter().any(|n| n == "SECRET_FOR_TEST"));
    assert!(!log[0].to_string().contains("value-that-must-not-be-logged"));
}

#[test]
fn the_version_and_the_flags_that_are_refused() {
    let (claude, codex) = (Fake::new("claude", json!({})), Fake::new("codex", json!({"steps": [{"print": "ran"}]})));
    assert!(text(&claude.run(&["--version"]).stdout).contains("(Claude Code)"));
    assert!(text(&codex.run(&["--version"]).stdout).starts_with("codex-cli "));
    for args in [&["--dangerously-bypass-approvals-and-sandbox"][..], &["exec", "--full-auto", "x"], &["-a", "never"], &["--yolo"]] {
        let out = codex.run(args);
        assert_eq!((out.status.code(), out.stdout.is_empty()), (Some(2), true), "{args:?}");
    }
    assert_eq!(codex.log().iter().filter(|l| l["refused"] == true).count(), 4);
    // Without a run for the call it says so.
    assert_eq!(claude.run(&[]).status.code(), Some(3));
}

#[test]
fn a_headless_answer_has_the_form_of_the_named_cli() {
    let review = scenarios::review_ready();
    let wanted = &review["steps"][0]["review"];
    // claude -p --output-format json: one object (code.claude.com/docs/en/headless).
    let claude = Fake::new("claude", review.clone());
    let out = claude.with_input(&["-p", "Read REVIEW.md", "--output-format", "json"], "more text");
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!((result["type"].as_str(), result["subtype"].as_str(), result["is_error"].as_bool()), (Some("result"), Some("success"), Some(false)));
    assert_eq!(&serde_json::from_str::<Value>(result["result"].as_str().unwrap()).unwrap(), wanted);
    assert_eq!((claude.log()[0]["headless"].as_bool(), claude.log()[0]["stdin"].as_str()), (Some(true), Some("more text")));
    // The plain form is the text alone.
    assert_eq!(&serde_json::from_slice::<Value>(&claude.run(&["-p", "x"]).stdout).unwrap(), wanted);
    // codex exec: progress on stderr, the message on stdout and in the file of `-o`.
    let codex = Fake::new("codex", review.clone());
    let out = codex.run(&["exec", "--sandbox", "read-only", "-o", "last.txt", "Read REVIEW.md"]);
    assert_eq!(&serde_json::from_slice::<Value>(&out.stdout).unwrap(), wanted);
    assert!(!out.stderr.is_empty());
    assert_eq!(&serde_json::from_str::<Value>(&std::fs::read_to_string(codex.cwd.join("last.txt")).unwrap()).unwrap(), wanted);
    // With --json the events, one per line.
    let out = codex.run(&["exec", "--json", "x"]);
    let events: Vec<Value> = text(&out.stdout).lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(events.iter().map(|e| e["type"].as_str().unwrap()).collect::<Vec<_>>(), ["thread.started", "turn.started", "item.completed", "turn.completed"]);
    assert_eq!((events[2]["item"]["type"].as_str(), &serde_json::from_str::<Value>(events[2]["item"]["text"].as_str().unwrap()).unwrap()), (Some("agent_message"), wanted));
}

#[test]
fn a_finding_names_the_repository_as_the_task_does() {
    let fake = Fake::new("codex", scenarios::review_findings());
    std::fs::create_dir(fake.cwd.join("diffs")).unwrap();
    std::fs::write(fake.cwd.join("diffs").join("acme-my_api.patch"), "diff --git a/x.rs b/x.rs\n--- a/x.rs\n+++ b/x.rs\n@@ -0,0 +1 @@\n+x\n").unwrap();
    let named = || {
        let answer: Value = serde_json::from_slice(&fake.run(&["exec", "x"]).stdout).unwrap();
        (answer["findings"][0]["repository"].as_str().unwrap().to_string(), answer["findings"][0]["path"].as_str().unwrap().to_string())
    };
    assert_eq!(named(), ("acme-my_api".to_string(), "x.rs".to_string()));
    std::fs::write(fake.cwd.join("REVIEW.md"), "## Repositories\n\n- \"web\": no changes\n- \"acme/my_api\": `diffs/acme-my_api.patch`\n").unwrap();
    assert_eq!(named().0, "acme/my_api");
}

#[test]
fn a_failed_answer_looks_like_a_failed_answer() {
    // Claude Code keeps `subtype: success` when the API failed; only `is_error` says it.
    let claude = Fake::new("claude", scenarios::failed());
    let out = claude.run(&["-p", "x", "--output-format", "json"]);
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!((out.status.code(), result["subtype"].as_str(), result["is_error"].as_bool()), (Some(1), Some("success"), Some(true)));
    let codex = Fake::new("codex", scenarios::failed());
    let out = codex.run(&["exec", "-o", "last.txt", "x"]);
    assert_eq!((out.status.code(), out.stdout.is_empty(), codex.cwd.join("last.txt").exists()), (Some(1), true, false));
    assert!(text(&out.stderr).contains("529"));
    assert!(text(&codex.run(&["exec", "--json", "x"]).stdout).contains("\"turn.failed\""));
}

#[test]
fn a_question_waits_for_its_answer() {
    let fake = Fake::new("claude", json!({"steps": [
        {"ask": "Run the tests?", "yes": [{"print": "ran\n"}], "no": [{"print": "skipped\n"}]},
        {"print": "end\n"}
    ]}));
    assert_eq!(text(&fake.with_input(&[], "y\r\n").stdout), "Run the tests? (y/n) ran\nend\n");
    assert_eq!(text(&fake.with_input(&[], "no\n").stdout), "Run the tests? (y/n) skipped\nend\n");
    // No answer at all ends it; it never goes on by itself.
    let out = fake.run(&[]);
    assert_eq!((out.status.code(), text(&out.stdout).contains("end")), (Some(1), false));
    let answers: Vec<String> = fake.log().iter().filter(|l| l["event"] == "answer").map(|l| l["answer"].as_str().unwrap().to_string()).collect();
    assert_eq!(answers, ["y", "no"]);
    // It really waits: nothing comes after the question until the answer is there.
    let mut child = fake.command(&[]).stdin(Stdio::piped()).spawn().unwrap();
    let mut question = [0u8; 21];
    child.stdout.as_mut().unwrap().read_exact(&mut question).unwrap();
    assert_eq!(&question, b"Run the tests? (y/n) ");
    assert!(child.try_wait().unwrap().is_none());
    child.stdin.as_mut().unwrap().write_all(b"y\n").unwrap();
    assert!(child.wait().unwrap().success());
    let lines = Fake::new("codex", json!({"steps": [{"echo_lines": true}]}));
    assert_eq!(text(&lines.with_input(&[], "one\n/exit\ntwo\n").stdout), "> you wrote: one\n> ");
}

#[test]
fn it_commits_in_every_worktree_with_nothing_of_the_person() {
    let fake = Fake::new("claude", scenarios::work());
    // Two repositories, each with a worktree on a ticket branch below the working folder.
    for name in ["api", "web"] {
        let original = fake.dir.path().join(name);
        std::fs::create_dir(&original).unwrap();
        fake.git(&original, &["init", "--quiet", "-b", "main"]);
        std::fs::write(original.join("README.md"), "x\n").unwrap();
        fake.git(&original, &["add", "."]);
        fake.git(&original, &["commit", "--quiet", "-m", "first"]);
        // A hook of the repository must not run.
        std::fs::write(original.join(".git").join("hooks").join("pre-commit"), "#!/bin/sh\nexit 1\n").unwrap();
        fake.git(&original, &["worktree", "add", "--quiet", "-b", "ticket-12-login", fake.cwd.join(name).to_str().unwrap()]);
    }
    std::fs::create_dir(fake.cwd.join("not-a-repository")).unwrap();
    let out = fake.with_input(&[], "y\n");
    assert!(out.status.success(), "{}", text(&out.stderr));
    for name in ["api", "web"] {
        let original = fake.dir.path().join(name);
        assert_eq!(fake.git(&original, &["log", "--format=%an <%ae> %s", "main..ticket-12-login"]), "Fake CLI <fake@example.invalid> Repair the sign-in form");
        assert_eq!(fake.git(&original, &["show", "--name-only", "--format=", "ticket-12-login"]), "login.txt");
        assert_eq!(fake.git(&original, &["status", "--porcelain"]), "");
    }
    assert!(!fake.cwd.join("not-a-repository").join("login.txt").exists());
}

#[test]
fn files_stay_inside_the_working_folder() {
    let outside = ["../out.txt", "a/../../out.txt", "/out.txt", "C:\\out.txt", "C:out.txt", ""];
    for path in outside.into_iter().filter(|p| cfg!(windows) || !p.starts_with('C')) {
        let fake = Fake::new("claude", json!({"steps": [{"write_file": {"path": path, "text": "x"}}, {"print": "went on"}]}));
        let out = fake.run(&[]);
        assert_eq!((out.status.code(), out.stdout.is_empty()), (Some(4), true), "{path}");
        assert!(!fake.dir.path().join("out.txt").exists());
    }
    let fake = Fake::new("claude", json!({"steps": [{"write_file": {"path": "sub/in.txt", "text": "x"}}]}));
    assert!(fake.run(&[]).status.success() && fake.cwd.join("sub").join("in.txt").exists());
}

#[test]
fn it_floods_waits_and_leaves_a_child_for_the_caller_to_end() {
    let fake = Fake::new("claude", scenarios::flood());
    let out = fake.run(&[]);
    assert!(out.stdout.len() > 5_000_000 && text(&out.stdout).ends_with("after the flood\n"));
    let fake = Fake::new("codex", json!({"steps": [{"child": "beat.txt"}, {"wait_ms": 60_000}]}));
    let mut child = fake.command(&[]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let started = Instant::now();
    while !fake.cwd.join("beat.txt").exists() && started.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(fake.cwd.join("beat.txt").exists() && child.try_wait().unwrap().is_none());
    // Ends the two processes this test started, and nothing else.
    #[cfg(windows)]
    let _ = Command::new("taskkill").args(["/PID", &child.id().to_string(), "/T", "/F"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = child.kill();
    child.wait().unwrap();
    // The log has no exit line for a run that was ended from outside.
    assert_eq!(fake.log().iter().map(|l| l["event"].as_str().unwrap()).collect::<Vec<_>>(), ["start"]);
}

#[test]
fn the_scenario_chooses_the_run() {
    let fake = Fake::new("claude", json!({"runs": [
        {"when": {"headless": true}, "steps": [{"answer": "headless"}]},
        {"when": {"args_contain": "--resume"}, "steps": [{"print": "resumed"}]},
        {"when": {"call": 4}, "steps": [{"print": "the fourth call"}]},
        {"when": {"cwd_contains": "work"}, "steps": [{"print": "in work"}]}
    ]}));
    let said = |args: &[&str]| text(&fake.run(args).stdout);
    assert_eq!([said(&["-p", "x"]), said(&["--resume"]), said(&[]), said(&[]), said(&[])], ["headless\n", "resumed", "in work", "the fourth call", "in work"].map(String::from));
    // A step that is not known stops the run, so a typing mistake in a test is seen.
    let wrong = Fake::new("claude", json!({"steps": [{"pritn": "x"}]}));
    assert_eq!(wrong.run(&[]).status.code(), Some(3));
    for name in ["work", "review_ready", "review_findings", "flood", "failed"] {
        let out = Command::new(env!("CARGO_BIN_EXE_commit-bird-fake-cli")).args(["--dump-scenario", name]).output().unwrap();
        assert!(serde_json::from_slice::<Value>(&out.stdout).unwrap()["steps"].is_array(), "{name}");
    }
}
