//! The settings and keys of this app do not reach what it starts. One test alone in its
//! program, because it changes the environment of the process.

mod common;

use common::{Open, Probe, clean, installed};
use commit_bird_term::{Cancel, Cli, HeadlessRun, Run, Task};
use serde_json::{Value, json};

/// Every form the app uses, and one in the wrong case (the same name on Windows).
const OWN: &[&str] = &[
    "BIRD_SUPABASE_SECRET_KEY",
    "BIRD_SPEECH_KEY",
    "BIRD_DATABASE_URL",
    "COMMIT_BIRD_CERT_SHA1",
    "CSC_KEY_PASSWORD",
    "STRIPE_SECRET_KEY",
    "STRIPE_WEBHOOK_SECRET",
    "RAILWAY_TOKEN",
    "PGPASSWORD",
    "AGENT_API_KEY",
    "AGENT_MODEL",
    "STT_PROVIDER_API_KEY",
    "COMMIT_BIRD_DATA_DIR",
    "COMMIT_BIRD_CLAUDE",
    "COMMIT_BIRD_ANYTHING",
    if cfg!(windows) { "stt_Provider" } else { "STT_PROVIDER" },
];
/// What is the person's, and what a fake CLI needs.
const SHARED: [&str; 6] =
    ["OPENAI_API_KEY", "GROQ_API_KEY", "ANTHROPIC_API_KEY", "GH_TOKEN", "GITHUB_TOKEN", "FAKE_CLI_SCENARIO"];

fn check(start: &Value, what: &str) {
    let names: Vec<String> =
        start["names"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_uppercase()).collect();
    for own in OWN {
        assert!(!names.contains(&own.to_uppercase()), "{what}: {own} is there");
    }
    for begin in ["BIRD_", "COMMIT_BIRD_", "AGENT_", "STT_"] {
        assert!(!names.iter().any(|name| name.starts_with(begin)), "{what}: {begin}");
    }
    for shared in SHARED {
        if matches!(shared, "OPENAI_API_KEY" | "ANTHROPIC_API_KEY") {
            assert!(!names.contains(&shared.to_string()), "{what}: {shared} could override the subscription");
        } else {
            assert!(names.contains(&shared.to_string()), "{what}: {shared} is missing");
        }
    }
}

#[test]
fn the_variables_of_the_app_reach_neither_shell_nor_cli_nor_review() {
    for name in OWN.iter().chain(&SHARED) {
        // SAFETY: the only test of this program, and nothing else runs in it yet.
        unsafe { std::env::set_var(name, "not-a-real-value") };
    }
    let root = tempfile::tempdir().unwrap();
    for shell in installed() {
        let folder = root.path().join(shell.id);
        let cli = Probe::put(&folder, "claude", json!([{"print": "cli was here\r\n"}]));
        let inner = Probe::put(&folder, "inner", json!([]));
        let mut start = clean(&shell, &folder);
        // Nor when the caller hands one over by mistake.
        start.env.push(("AGENT_API_KEY".into(), "by mistake".into()));
        start.env.push(("BIRD_SPEECH_KEY".into(), "by mistake".into()));
        start.env.push(("CSC_KEY_PASSWORD".into(), "by mistake".into()));
        start.env.push(("FAKE_OF_THE_CALLER".into(), "arrives".into()));
        start.run = Some(Run { cli: cli.program.clone(), kind: Cli::ClaudeCode, task: Task::Open });
        let open = Open::start(start);
        check(&cli.started(), shell.id);
        open.see_row("cli was here");
        // The shell itself, read back at its prompt...
        open.ready(&shell, 41);
        open.type_line(match shell.id {
            "cmd" => "if defined AGENT_API_KEY (echo it leaked) else echo it is%NOTHING:~0,0% missing",
            "powershell" | "pwsh" => "if (Test-Path Env:AGENT_API_KEY) {'it ' + 'leaked'} else {'it is ' + 'missing'}",
            _ => "echo \"it is ${AGENT_API_KEY:-missing}\"",
        });
        open.see("the answer of the shell", |s| {
            s.rows.iter().any(|r| r.text().starts_with("it is") && r.text().ends_with("missing"))
        });
        // ...and what a program started from that prompt is given.
        open.run(&shell, "inner");
        let start = inner.started();
        check(&start, shell.id);
        assert!(start["names"].as_array().unwrap().contains(&json!("FAKE_OF_THE_CALLER")), "{}", shell.id);
    }
    for kind in [Cli::ClaudeCode, Cli::Codex] {
        let folder = root.path().join(format!("review {kind:?}"));
        let probe = Probe::put(&folder, "cli", json!([]));
        let run = HeadlessRun {
            cli: probe.program.clone(),
            kind,
            cwd: folder,
            timeout: common::PATIENCE,
            output_limit: 1024,
        };
        // It gives no answer, but it was started.
        assert!(run.run(&Cancel::new()).is_err());
        check(&probe.started(), &format!("{kind:?}"));
    }
}
