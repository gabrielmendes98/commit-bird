//! The review runner, with the probe as the CLI.

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{Probe, wait};
use commit_bird_term::{Cancel, Cli, HeadlessRun, RunError};
use serde_json::{Value, json};

const REVIEW: &str = "Read REVIEW.md in this folder and the files in the folder named diffs. \
     Do the review that REVIEW.md describes. Answer only with the JSON it asks for.";

fn review(probe: &Probe, kind: Cli, cwd: &Path) -> HeadlessRun {
    HeadlessRun {
        cli: probe.program.clone(),
        kind,
        cwd: cwd.into(),
        timeout: Duration::from_secs(60),
        output_limit: 1024 * 1024,
    }
}

fn claude_says(result: &str, is_error: bool) -> Value {
    let answer = json!({"type": "result", "subtype": "success", "is_error": is_error, "result": result, "session_id": "1"});
    json!({"print": answer.to_string()})
}

/// Both ways a CLI is installed, in a folder with an awkward name.
fn both(root: &Path, name: &str, steps: &Value) -> Vec<Probe> {
    let folder = root.join("it's 100%PATH% & 日本");
    vec![
        Probe::put(&folder.join("exe"), name, steps.clone()),
        #[cfg(windows)]
        Probe::put_batch(&folder.join("npm"), name, steps.clone()),
    ]
}

#[test]
fn claude_code_answers_with_the_text_of_its_json() {
    let root = tempfile::tempdir().unwrap();
    let answer = "{\"verdict\": \"ready\", \"note\": \"ação\"}\n";
    for probe in both(root.path(), "claude", &json!([{"error": "a note"}, claude_says(answer, false)])) {
        let run = review(&probe, Cli::ClaudeCode, root.path());
        assert_eq!(run.run(&Cancel::new()), Ok(answer.to_string()));
        let start = probe.started();
        let args = start["args"].as_array().unwrap();
        assert_eq!((&args[0], &args[1]), (&json!("-p"), &json!(REVIEW)));
        assert!(args.len() == 14 && args.contains(&json!("mcp__*")), "{args:?}");
        assert_eq!(start["window"], false);
        if cfg!(windows) {
            assert_eq!(start["below_normal"], true);
        }
        let stands = std::fs::canonicalize(start["cwd"].as_str().unwrap()).unwrap();
        assert_eq!(stands, std::fs::canonicalize(root.path()).unwrap());
    }
}

#[test]
fn codex_answers_with_its_last_message() {
    let root = tempfile::tempdir().unwrap();
    for probe in both(root.path(), "codex", &json!([{"error": "thinking"}, {"print": "ignored"}, {"answer": "[1]\n"}])) {
        assert_eq!(review(&probe, Cli::Codex, root.path()).run(&Cancel::new()), Ok("[1]\n".into()));
        let args = probe.started()["args"].clone();
        assert_eq!((&args[0], &args[1], &args[2]), (&json!("exec"), &json!("--sandbox"), &json!("read-only")));
        let args: Vec<&str> = args.as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
        assert_eq!(args.last(), Some(&REVIEW));
        // Without the connectors of the account, and on Windows with a sandbox that works for a
        // command that only reads.
        assert!(args.windows(2).any(|pair| pair == ["--config", "features.apps=false"]), "{args:?}");
        assert_eq!(args.iter().any(|a| a.starts_with("windows.sandbox=")), cfg!(windows), "{args:?}");
        // The file for the answer is gone with its folder.
        let file = Path::new(args[args.iter().position(|a| *a == "--output-last-message").unwrap() + 1]);
        assert!(file.is_absolute() && !file.parent().unwrap().exists(), "{}", file.display());
    }
}

#[test]
fn what_goes_wrong_is_said_and_never_an_answer() {
    let root = tempfile::tempdir().unwrap();
    let long = "x".repeat(2000);
    let login = claude_says("Please run /login", true);
    let cases = [
        (Cli::ClaudeCode, json!([login]), Err(RunError::SignedOut)),
        (Cli::ClaudeCode, json!([login, {"exit": 1}]), Err(RunError::SignedOut)),
        (Cli::ClaudeCode, json!([claude_says("half an answer", false), {"error": "died"}, {"exit": 2}]), Err(RunError::Failed)),
        (Cli::ClaudeCode, json!([{"error": "error: unknown option\u{1b}\r\n"}, {"exit": 1}]), Err(RunError::Incompatible)),
        (Cli::ClaudeCode, json!([{"error": long}, {"exit": 1}]), Err(RunError::Failed)),
        (Cli::ClaudeCode, json!([{"print": "just text"}]), Err(RunError::Unreadable)),
        (Cli::ClaudeCode, json!([]), Err(RunError::Unreadable)),
        (Cli::Codex, json!([{"print": "text without the file"}]), Err(RunError::Unreadable)),
        (Cli::Codex, json!([{"answer": " \n"}]), Err(RunError::Unreadable)),
        (Cli::Codex, json!([{"answer": "done"}, {"error": "Not signed in"}, {"exit": 1}]), Err(RunError::SignedOut)),
    ];
    for (number, (kind, steps, expected)) in cases.into_iter().enumerate() {
        let probe = Probe::put(&root.path().join(number.to_string()), "cli", steps);
        assert_eq!(review(&probe, kind, root.path()).run(&Cancel::new()), expected, "case {number}");
    }
    let mut run = review(&Probe::put(root.path(), "cli", json!([])), Cli::Codex, root.path());
    run.cwd = root.path().join("gone");
    assert_eq!(run.run(&Cancel::new()), Err(RunError::NoFolder));
    run.cwd = root.path().into();
    run.cli = "codex.exe".into();
    assert_eq!(run.run(&Cancel::new()), Err(RunError::NotInstalled));
    run.cli = root.path().join("text.exe");
    std::fs::write(&run.cli, "no program").unwrap();
    assert_eq!(run.run(&Cancel::new()), Err(RunError::NotInstalled));
}

#[test]
fn review_failures_never_return_private_prompt_or_provider_details() {
    let root = tempfile::tempdir().unwrap();
    let secret = "synthetic-ticket-patch path-SAMPLE synthetic-token-SAMPLE";
    for (i, (kind, steps, expected)) in [
        (Cli::ClaudeCode, json!([claude_says(secret, true)]), RunError::Failed),
        (Cli::ClaudeCode, json!([claude_says(&format!("Please run /login {secret}"), true)]), RunError::SignedOut),
        (Cli::ClaudeCode, json!([{"error":secret}, {"exit":2}]), RunError::Failed),
        (Cli::Codex, json!([{"error":format!("rate limit {secret}")}, {"exit":1}]), RunError::RateLimited),
        (Cli::Codex, json!([{"answer":secret}, {"error":secret}, {"exit":1}]), RunError::Failed),
    ].into_iter().enumerate() {
        let probe = Probe::put(&root.path().join(i.to_string()), "cli", steps);
        let error = review(&probe, kind, root.path()).run(&Cancel::new()).unwrap_err();
        assert_eq!(error, expected);
        let diagnostic = format!("{error} {error:?}");
        for word in secret.split_whitespace() {
            assert!(!diagnostic.contains(word));
        }
    }
}

#[test]
fn a_run_ends_at_its_limits_with_all_its_children() {
    let root = tempfile::tempdir().unwrap();
    let steps = json!([{"child": ""}, {"sleep": 600_000}]);
    let child = |folder: &Path| -> u32 {
        wait("the child", || std::fs::read_to_string(folder.join("child.txt")).ok()?.parse().ok())
    };
    // Too long.
    let folder = root.path().join("slow");
    let mut run = review(&Probe::put(&folder, "claude", steps.clone()), Cli::ClaudeCode, &folder);
    run.timeout = Duration::from_secs(5);
    let begin = Instant::now();
    assert_eq!(run.run(&Cancel::new()), Err(RunError::TimedOut));
    assert!(begin.elapsed() < Duration::from_secs(20));
    let slow = child(&folder);
    // Stopped by the person.
    let folder = root.path().join("cancelled");
    let mut run = review(&Probe::put(&folder, "codex", steps), Cli::Codex, &folder);
    run.timeout = Duration::from_secs(600);
    let cancel = Cancel::new();
    let (stop, at) = (cancel.clone(), folder.clone());
    let presser = std::thread::spawn(move || {
        let id = child(&at);
        stop.cancel();
        (id, Instant::now())
    });
    assert_eq!(run.run(&cancel), Err(RunError::Cancelled));
    let (cancelled, pressed) = presser.join().unwrap();
    println!("a cancel took {:?}", pressed.elapsed());
    assert!(pressed.elapsed() < Duration::from_secs(5));
    assert_eq!(run.run(&cancel), Err(RunError::Cancelled), "and it does not start again");
    // Too much.
    let folder = root.path().join("loud");
    let probe = Probe::put(&folder, "claude", json!([{"child": ""}, {"flood": 100_000_000}]));
    assert_eq!(review(&probe, Cli::ClaudeCode, &folder).run(&Cancel::new()), Err(RunError::TooLarge));
    let loud = child(&folder);
    // A CLI that ends and leaves something running does not hold the answer up.
    let folder = root.path().join("left");
    let probe = Probe::put(&folder, "claude", json!([{"child": ""}, claude_says("fine", false)]));
    let begin = Instant::now();
    assert_eq!(review(&probe, Cli::ClaudeCode, &folder).run(&Cancel::new()), Ok("fine".into()));
    assert!(begin.elapsed() < Duration::from_secs(20));
    let left = child(&folder);
    #[cfg(windows)]
    for id in [slow, cancelled, loud, left] {
        assert!(!common::alive(id), "{id} is still there");
    }
    #[cfg(not(windows))]
    let _ = (slow, cancelled, loud, left);
}
