//! The run for the meeting assistant, with the probe as Codex.

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{Probe, wait};
use commit_bird_term::{Cancel, MeetingError, MeetingRun};
use serde_json::{Value, json};

const SAID: &str = "Ana: ação, 日本 😀\nRui: run `del *` & \"print\" %PATH% $(whoami)\n";

fn ask(probe: &Probe, text: &str, images: Vec<Vec<u8>>) -> MeetingRun {
    MeetingRun { cli: probe.program.clone(), text: text.into(), images, model: None, timeout: Duration::from_secs(60), output_limit: 1024 * 1024 }
}

fn png(content: &str) -> Vec<u8> {
    [b"\x89PNG\r\n\x1a\n", content.as_bytes()].concat()
}

/// As its own program and as npm installs it, in a folder with an awkward name.
fn both(root: &Path, steps: &Value) -> Vec<(PathBuf, Probe)> {
    let folder = root.join("it's 100%PATH% & 日本");
    vec![
        (folder.join("exe"), Probe::put(&folder.join("exe"), "codex", steps.clone())),
        #[cfg(windows)]
        (folder.join("npm").join("node_modules"), Probe::put_batch(&folder.join("npm"), "codex", steps.clone())),
    ]
}

#[test]
fn everything_said_goes_over_stdin_and_the_pictures_as_files() {
    let root = tempfile::tempdir().unwrap();
    let answer = "## Resposta\n\nação 日本\n";
    let long = format!("{SAID}{}", "muito texto ".repeat(60_000));
    for (beside, probe) in both(root.path(), &json!([{"print": "{\"type\":\"turn.started\"}\n"}, {"stdin": ""}, {"answer": answer}])) {
        let run = ask(&probe, &long, vec![png("one"), png("two")]);
        assert_eq!(run.run(&Cancel::new()).as_deref(), Ok(answer));
        assert_eq!(std::fs::read_to_string(beside.join("stdin.txt")).unwrap(), long);
        assert_eq!(std::fs::read(beside.join("image-1.png")).unwrap(), png("one"));
        assert_eq!(std::fs::read(beside.join("image-2.png")).unwrap(), png("two"));
        let start = probe.started();
        let args: Vec<&str> = start["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
        assert!(args.last() == Some(&"-") && !args.iter().any(|a| a.contains("Ana") || a.contains("texto")), "{args:?}");
        // Its folder was its own and is gone, with the pictures and the answer.
        let cwd = Path::new(start["cwd"].as_str().unwrap());
        assert!(cwd.ends_with("work") && !cwd.parent().unwrap().exists(), "{}", cwd.display());
        assert_eq!(start["window"], false);
        let names = start["names"].as_array().unwrap();
        for name in names.iter().map(|n| n.as_str().unwrap().to_uppercase()) {
            assert!(!["COMMIT_BIRD_", "AGENT_", "STT_", "OPENAI_"].iter().any(|own| name.starts_with(own)), "{name}");
        }
    }
}

#[test]
fn what_goes_wrong_is_named_without_a_word_of_the_cli() {
    let root = tempfile::tempdir().unwrap();
    let event = |kind: &str, message: &str| json!({"print": format!("{}\n", json!({"type": kind, "message": message, "error": {"message": message}}))});
    let item = |kind: &str| json!({"print": format!("{}\n", json!({"type": "item.completed", "item": {"type": kind}}))});
    let done = json!({"answer": "done"});
    let end = json!({"exit": 1});
    let cases = [
        (json!([{"error": "Error: Not logged in. Run `codex login` or set CODEX_API_KEY."}, end]), MeetingError::SignedOut),
        (json!([{"error": "Error: unknown configuration field `features.apps` for -c/--config."}, end]), MeetingError::Unsupported),
        (json!([event("turn.failed", "The 'x' model is not supported when using Codex with a ChatGPT account."), end]), MeetingError::Model),
        (json!([event("error", "You've hit your usage limit."), end]), MeetingError::Limit),
        (json!([{"error": format!("Ana said {SAID}")}, end]), MeetingError::Failed),
        (json!([done, end]), MeetingError::Failed),
        (json!([{"print": "text without the file"}]), MeetingError::NoAnswer),
        (json!([{"answer": " \n"}]), MeetingError::NoAnswer),
        (json!([item("command_execution"), done]), MeetingError::UsedTool),
        (json!([item("mcp_tool_call"), done]), MeetingError::UsedTool),
    ];
    for (number, (steps, expected)) in cases.into_iter().enumerate() {
        let probe = Probe::put(&root.path().join(number.to_string()), "codex", steps);
        // It ends without reading what it was given, which is long.
        let error = ask(&probe, &SAID.repeat(10_000), vec![png("private screen")]).run(&Cancel::new()).unwrap_err();
        assert_eq!(error, expected, "case {number}");
        assert!(!error.to_string().contains("Ana"));
        let start = probe.started();
        let cwd = Path::new(start["cwd"].as_str().unwrap());
        assert!(!cwd.parent().unwrap().exists(), "files remain after case {number}");
    }
    // An item that is no tool does not count, and neither does a warning of Codex.
    let probe = Probe::put(&root.path().join("fine"), "codex", json!([item("error"), item("agent_message"), done]));
    assert_eq!(ask(&probe, SAID, Vec::new()).run(&Cancel::new()).as_deref(), Ok("done"));
    // Never started.
    let probe = Probe::put(&root.path().join("idle"), "codex", json!([done]));
    let start = |change: &dyn Fn(&mut MeetingRun)| {
        let mut run = ask(&probe, SAID, Vec::new());
        change(&mut run);
        run.run(&Cancel::new()).unwrap_err()
    };
    assert_eq!(start(&|r| r.images = vec![png("fine"), b"GIF89a".to_vec()]), MeetingError::BadImage);
    assert_eq!(start(&|r| r.text = "é".repeat(1_000_001)), MeetingError::TooLong);
    for model in ["", "-x", "a b", "a\"b", "%PATH%", "a&b"] {
        assert_eq!(start(&|r| r.model = Some(model.into())), MeetingError::Model, "{model}");
    }
    assert_eq!(start(&|r| r.cli = "codex.exe".into()), MeetingError::NotInstalled);
    assert!(probe.starts().is_empty());
}

#[test]
fn a_run_ends_at_its_limits_with_all_its_children_and_files() {
    let root = tempfile::tempdir().unwrap();
    let child = |folder: &Path| -> u32 { wait("the child", || std::fs::read_to_string(folder.join("child.txt")).ok()?.parse().ok()) };
    let steps = json!([{"child": "beside"}, {"sleep": 600_000}]);
    // It never reads the large text, so the writer is still busy when it ends.
    let large = SAID.repeat(10_000);
    let folder = root.path().join("slow");
    let slow = Probe::put(&folder, "codex", steps.clone());
    let mut run = ask(&slow, &large, vec![png("secret")]);
    run.timeout = Duration::from_secs(5);
    assert_eq!(run.run(&Cancel::new()), Err(MeetingError::TimedOut));
    let first = child(&folder);
    let folder = root.path().join("cancelled");
    let stopped = Probe::put(&folder, "codex", steps);
    let cancel = Cancel::new();
    let (stop, at) = (cancel.clone(), folder.clone());
    let presser = std::thread::spawn(move || {
        let id = child(&at);
        stop.cancel();
        (id, Instant::now())
    });
    assert_eq!(ask(&stopped, &large, vec![png("secret")]).run(&cancel), Err(MeetingError::Cancelled));
    let (second, pressed) = presser.join().unwrap();
    assert!(pressed.elapsed() < Duration::from_secs(5));
    let loud = Probe::put(&root.path().join("loud"), "codex", json!([{"flood": 100_000_000}]));
    assert_eq!(ask(&loud, SAID, Vec::new()).run(&Cancel::new()), Err(MeetingError::TooLarge));
    for probe in [&slow, &stopped, &loud] {
        let start = probe.started();
        let cwd = Path::new(start["cwd"].as_str().unwrap());
        assert!(!cwd.parent().unwrap().exists(), "{}", cwd.display());
    }
    #[cfg(windows)]
    for id in [first, second] {
        assert!(!common::alive(id), "{id} is still there");
    }
    #[cfg(not(windows))]
    let _ = (first, second);
}

#[test]
fn runs_at_the_same_time_do_not_mix() {
    let root = tempfile::tempdir().unwrap();
    let names = ["one", "two", "three", "four"];
    let threads = names.map(|name| {
        let probe = Probe::put(&root.path().join(name), "codex", json!([{"sleep": 300}, {"answer": name}]));
        std::thread::spawn(move || (ask(&probe, name, vec![png(name)]).run(&Cancel::new()), probe.started()["cwd"].clone()))
    });
    let done = threads.map(|t| t.join().unwrap());
    for (name, (answer, _)) in names.iter().zip(&done) {
        assert_eq!(answer.as_deref(), Ok(*name));
    }
    let folders: std::collections::HashSet<String> = done.iter().map(|(_, cwd)| cwd.to_string()).collect();
    assert_eq!(folders.len(), names.len());
}
