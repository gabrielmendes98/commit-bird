//! Starting a CLI in a shell: the exact arguments and folder arrive in every shell, whatever
//! the folders are called, and the shell stays when the CLI ends.

mod common;

use std::path::Path;

use common::{Open, Probe, clean, installed, shell};
use commit_bird_term::{Cli, Key, Modifiers, Run, Session, StartError, Task};
use serde_json::{Value, json};

const PLAN: &str =
    "Read TICKET.md in this folder. Make a plan for it and show me the plan. Do not change any file yet.";
const WORK: &str = "Read TICKET.md in this folder and do the work it describes. Follow the rules in that file.";

/// Names a person can give a folder on Windows.
const FOLDERS: [&str; 8] = [
    "plain",
    "with blanks  two",
    "it's & co",
    "100%PATH% ^caret! %TEMP%",
    "$HOME `tick` $(x) ;semi",
    "(round) [square] {curly}",
    "quotes \u{2018}a\u{2019} \u{201c}b\u{201d}",
    "ação 日本 👍",
];

fn run(probe: &Probe, kind: Cli, task: Task) -> Option<Run> {
    Some(Run { cli: probe.program.clone(), kind, task })
}

fn check(start: &Value, args: &[&str], folder: &Path, what: &str) {
    assert_eq!(start["args"], json!(args), "{what}");
    let stands = std::fs::canonicalize(start["cwd"].as_str().unwrap()).unwrap();
    assert_eq!(stands, std::fs::canonicalize(folder).unwrap(), "{what}");
    assert_eq!(start["variable"], Value::Null, "{what}");
    let names = start["names"].as_array().unwrap();
    assert!(!names.contains(&json!("COMMIT_BIRD_FOLDER")) && !names.contains(&json!("MSYS2_ARG_CONV_EXCL")), "{what}");
    assert_eq!(start["term"], "xterm-256color", "{what}");
    assert_eq!(start["window"], false, "{what}");
    if cfg!(windows) {
        assert_eq!(start["below_normal"], true, "{what}");
    }
}

fn every_folder(put: fn(&Path, &str, Value) -> Probe) {
    let root = tempfile::tempdir().unwrap();
    for shell in installed() {
        for (number, name) in FOLDERS.iter().enumerate() {
            let what = format!("{} in {name:?}", shell.id);
            let programs = root.path().join(shell.id).join("programs").join(name);
            let work = root.path().join(shell.id).join("work").join(name);
            std::fs::create_dir_all(&work).unwrap();
            let probe = put(&programs, "claude", json!([{"print": "cli was here\r\n"}]));
            // Keep the sandbox profile separate from the two paths being tested.
            // PowerShell builds its semicolon-separated module path from USERPROFILE
            // during startup, before it can run the CLI in the requested directory.
            let home = root.path().join(shell.id).join("profiles").join(number.to_string());
            std::fs::create_dir_all(&home).unwrap();
            let mut start = clean(&shell, &home);
            start.cwd = work.clone();
            start.run = run(&probe, Cli::ClaudeCode, Task::Plan);
            let open = Open::start(start);
            open.see(&format!("the CLI: {what}"), |_| !probe.starts().is_empty());
            check(&probe.started(), &["--permission-mode", "plan", PLAN], &work, &what);
            open.see_row("cli was here");
            // The CLI has ended. The shell is there and takes input.
            open.ready(&shell, 100 + number as u32);
            assert!(open.session.is_running(), "{what}");
            assert_eq!(probe.starts().len(), 1, "{what}");
        }
    }
}

#[test]
fn a_program_starts_from_every_folder_in_every_shell() {
    every_folder(Probe::put);
}

#[cfg(windows)]
#[test]
fn a_program_of_npm_starts_from_every_folder_in_every_shell() {
    every_folder(Probe::put_batch);
}

/// The start-up files of the person run first, and they can go anywhere.
#[test]
fn a_start_up_file_does_not_take_the_cli_elsewhere() {
    let Some(bash) = shell(if cfg!(windows) { "git-bash" } else { "bash" }) else { return };
    let root = tempfile::tempdir().unwrap();
    let work = root.path().join("work");
    std::fs::create_dir(&work).unwrap();
    std::fs::write(root.path().join(".bash_profile"), "export FROM_PROFILE=1\ncd /\n").unwrap();
    let probe = Probe::put(&root.path().join("programs"), "codex", json!([{"print": "cli was here\r\n"}]));
    let mut start = clean(&bash, &work);
    // Not clean, but the home folder is the temporary one.
    start.clean = false;
    start.env = ["HOME", "USERPROFILE"].iter().map(|name| (name.into(), root.path().into())).collect();
    start.run = run(&probe, Cli::Codex, Task::Open);
    let open = Open::start(start);
    open.see_row("cli was here");
    let start = probe.started();
    assert!(start["names"].as_array().unwrap().contains(&json!("FROM_PROFILE")), "the file was read");
    let args = ["--sandbox", "workspace-write", "--ask-for-approval", "on-request"];
    check(&start, &args, &work, "git-bash with a profile");
}

#[test]
fn each_task_has_its_arguments() {
    let root = tempfile::tempdir().unwrap();
    for shell in installed() {
        for (kind, task, args) in [
            (Cli::ClaudeCode, Task::Work, vec!["--permission-mode", "default", WORK]),
            (Cli::ClaudeCode, Task::Open, vec!["--permission-mode", "default"]),
            (Cli::Codex, Task::Plan, vec!["--sandbox", "read-only", "--ask-for-approval", "on-request", PLAN]),
            (Cli::Codex, Task::Work, vec!["--sandbox", "workspace-write", "--ask-for-approval", "on-request", WORK]),
            (Cli::Codex, Task::Open, vec!["--sandbox", "workspace-write", "--ask-for-approval", "on-request"]),
        ] {
            let what = format!("{} {kind:?} {task:?}", shell.id);
            let folder = root.path().join(&what);
            let probe = Probe::put(&folder, "cli", json!([]));
            let mut start = clean(&shell, &folder);
            start.run = run(&probe, kind, task);
            let _open = Open::start(start);
            check(&probe.started(), &args, &folder, &what);
        }
    }
}

#[test]
fn ctrl_c_in_the_cli_leads_back_to_the_shell() {
    for shell in installed() {
        let folder = tempfile::tempdir().unwrap();
        let probe = Probe::put(folder.path(), "codex", json!([{"print": "asking\r\n"}, {"sleep": 600_000}]));
        let mut start = clean(&shell, folder.path());
        start.run = run(&probe, Cli::Codex, Task::Work);
        let open = Open::start(start);
        open.see_row("asking");
        assert!(open.session.key(Key::Char('c'), Modifiers::CTRL));
        open.ready(&shell, 55);
        open.type_line("exit 5");
        assert_eq!(open.ended(), (5, false), "{}", shell.id);
    }
}

#[test]
fn a_cli_that_fails_leaves_the_shell_open() {
    for shell in installed() {
        let folder = tempfile::tempdir().unwrap();
        let probe = Probe::put(folder.path(), "claude", json!([{"error": "no sign-in\r\n"}, {"exit": 1}]));
        let mut start = clean(&shell, folder.path());
        start.run = run(&probe, Cli::ClaudeCode, Task::Work);
        let open = Open::start(start);
        open.see_row("no sign-in");
        open.ready(&shell, 11);
    }
}

#[test]
fn a_cli_that_is_gone_is_said_before_anything_starts() {
    let Some(cmd) = shell("cmd") else { return };
    let folder = tempfile::tempdir().unwrap();
    for cli in [folder.path().join("gone.exe"), "claude.exe".into(), folder.path().into()] {
        let mut start = clean(&cmd, folder.path());
        start.run = Some(Run { cli, kind: Cli::ClaudeCode, task: Task::Open });
        assert!(matches!(Session::start(start, |_| {}), Err(StartError::NoCli)));
    }
}
