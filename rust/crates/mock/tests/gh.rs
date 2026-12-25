//! `commit_bird_platform::gh` against `commit-bird-fake-gh`. The real `gh` is never started: every
//! test copies the fake into its own folder with its own scenario and log, and builds
//! `Gh::new` on that copy.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use commit_bird_core::workbench::workspaces::{OrganizationRole, RepositoryRole, visible_to_others};
use commit_bird_mock::gh::scenarios::{self, ALICE_TOKEN, BOB_TOKEN};
use commit_bird_platform::gh::{Cancel, Gh, GhError, redact};
use serde_json::{Value, json};

struct Fake {
    dir: tempfile::TempDir,
    gh: Gh,
}

impl Fake {
    fn new(scenario: Value) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join(if cfg!(windows) { "gh.exe" } else { "gh" });
        std::fs::copy(env!("CARGO_BIN_EXE_commit-bird-fake-gh"), &program).unwrap();
        std::fs::write(dir.path().join("fake-gh-scenario.json"), scenario.to_string()).unwrap();
        Self { gh: Gh::new(program), dir }
    }

    fn standard() -> Self {
        Self::new(scenarios::standard())
    }

    fn log(&self) -> Vec<Value> {
        std::fs::read_to_string(self.dir.path().join("fake-gh-log.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn log_text(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("fake-gh-log.jsonl")).unwrap_or_default()
    }

    fn get(&self, account: &str, path: &str) -> Result<commit_bird_platform::gh::Response, GhError> {
        self.gh.get(account, path, &[], &Cancel::new())
    }
}

fn args_of(entry: &Value) -> Vec<String> {
    entry["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect()
}

#[test]
fn version_and_the_environment_of_every_call() {
    let fake = Fake::standard();
    assert_eq!(fake.gh.version(&Cancel::new()).unwrap(), "gh version 2.62.0 (2025-01-01)");
    let log = fake.log();
    assert_eq!(log.len(), 1);
    let call = &log[0];
    assert_eq!(args_of(call), ["--version"]);
    assert_eq!(call["prompt_disabled"], "1");
    assert_eq!(call["no_update_notifier"], "1");
    assert_eq!(call["no_color"], "1");
    assert_eq!(call["token_set"], false);
    assert_eq!(call["github_token_set"], false);
    assert_eq!(call["gh_debug_set"], false);
    // No window: the flag is CREATE_NO_WINDOW and the child sees no console window. (The
    // second part only means something when the tests run from a console.)
    assert_eq!(commit_bird_platform::gh::CREATE_NO_WINDOW, 0x0800_0000);
    assert_eq!(call["console_window"], false);
}

#[test]
fn unrelated_credentials_never_reach_github_commands() {
    // Seed an isolated copy of this test. Never change another test's process environment.
    const CHILD: &str = "CB_TEST_ISOLATED_GH_ENV";
    if std::env::var_os(CHILD).is_none() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            child.creation_flags(commit_bird_platform::gh::CREATE_NO_WINDOW);
        }
        for key in [
            "BIRD_DATABASE_URL", "BIRD_SUPABASE_SECRET_KEY", "BIRD_SPEECH_KEY", "AGENT_API_KEY",
            "STT_PROVIDER_API_KEY", "COMMIT_BIRD_SIGNING_IDENTITY", "COMMIT_BIRD_CERT_SHA1", "CSC_KEY_PASSWORD",
            "PGPASSWORD", "GROQ_API_KEY", "ANTHROPIC_API_KEY", "OPENAI_API_KEY", "STRIPE_SECRET_KEY",
            "STRIPE_WEBHOOK_SECRET", "RAILWAY_TOKEN", "GH_TOKEN", "GITHUB_TOKEN", "GH_DEBUG",
        ] {
            child.env(key, "cb-synthetic-gh-private-marker");
        }
        let result = child
            .args(["--exact", "unrelated_credentials_never_reach_github_commands", "--test-threads=1"])
            .env(CHILD, "1")
            .env_remove("FAKE_GH_LOG")
            .env_remove("FAKE_GH_SCENARIO")
            .env_remove("FAKE_GH_STATE")
            .output()
            .unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stdout));
        assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
        return;
    }
    assert_eq!(std::env::var("BIRD_SPEECH_KEY").unwrap(), "cb-synthetic-gh-private-marker");
    let fake = Fake::standard();
    fake.gh.version(&Cancel::new()).unwrap();
    fake.gh.accounts(&Cancel::new()).unwrap();
    for login in ["alice", "bob"] {
        assert_eq!(fake.get(login, "user").unwrap().json["login"], login);
    }
    let log = fake.log();
    assert!(log.len() >= 6);
    for call in &log {
        assert_eq!(call["private_marker"], false);
        assert_eq!(call["token_set"], args_of(call)[0] == "api");
    }
}

#[test]
fn a_missing_program_is_not_installed() {
    let gh = Gh::new(PathBuf::from("Z:\\no\\such\\gh.exe"));
    let error = gh.version(&Cancel::new()).unwrap_err();
    assert_eq!(error, GhError::NotInstalled);
    assert!(error.to_string().contains("cli.github.com"));
    assert_eq!(gh.accounts(&Cancel::new()).unwrap_err(), GhError::NotInstalled);
}

#[test]
fn nobody_signed_in() {
    for scenario in [scenarios::not_signed_in(), scenarios::not_signed_in_text()] {
        let fake = Fake::new(scenario);
        assert_eq!(fake.gh.accounts(&Cancel::new()).unwrap_err(), GhError::NotSignedIn);
        assert_eq!(fake.gh.token("alice", &Cancel::new()).unwrap_err(), GhError::NotSignedIn);
        assert_eq!(fake.get("alice", "user").unwrap_err(), GhError::NotSignedIn);
    }
}

#[test]
fn two_accounts_on_one_host_in_every_form() {
    for mode in ["json", "text", "old_text"] {
        let fake = Fake::new(scenarios::with_auth_mode(mode));
        let accounts = fake.gh.accounts(&Cancel::new()).unwrap();
        let logins: Vec<_> = accounts.iter().map(|a| a.login.as_str()).collect();
        assert_eq!(logins, ["alice", "bob"], "{mode}");
        assert!(accounts.iter().all(|a| a.usable));
        if mode != "old_text" {
            assert_eq!(accounts.iter().map(|a| a.active).collect::<Vec<_>>(), [true, false], "{mode}");
        }
        let calls: Vec<_> = fake.log().iter().map(args_of).collect();
        assert_eq!(calls[0], ["auth", "status", "--json", "hosts"]);
        if mode != "json" {
            assert_eq!(calls[1], ["auth", "status"], "{mode}: falls back to the plain text");
        }
    }
    let fake = Fake::new(scenarios::broken_account());
    let accounts = fake.gh.accounts(&Cancel::new()).unwrap();
    assert!(accounts[0].usable && !accounts[1].usable);
    let text = Fake::new({
        let mut s = scenarios::broken_account();
        s["auth"]["mode"] = json!("text");
        s
    });
    assert!(!text.gh.accounts(&Cancel::new()).unwrap()[1].usable);
}

#[test]
fn tokens_come_from_auth_token_and_never_show() {
    let fake = Fake::standard();
    let token = fake.gh.token("alice", &Cancel::new()).unwrap();
    let shown = format!("{token:?} {token:#?}");
    assert!(!shown.contains("ghp_") && !shown.contains("alice_fake"), "{shown}");
    assert_eq!(args_of(&fake.log()[0]), ["auth", "token", "--hostname", "github.com", "--user", "alice"]);
    assert_eq!(fake.gh.token("carol", &Cancel::new()).unwrap_err(), GhError::NotSignedIn);
    // A login that is not a login never reaches the program.
    let before = fake.log().len();
    for bad in ["", "-x", "a b", "alice;bob", "--user", "a\nb"] {
        assert!(fake.gh.token(bad, &Cancel::new()).is_err(), "{bad:?}");
    }
    assert_eq!(fake.log().len(), before);
}

#[test]
fn get_returns_status_etag_and_json_for_the_account_asked() {
    let fake = Fake::standard();
    let alice = fake.get("alice", "user").unwrap();
    assert_eq!((alice.status, alice.etag.as_deref()), (200, Some("W/\"etag-alice\"")));
    assert_eq!(alice.json, json!({"login": "alice"}));
    assert_eq!((alice.pages, alice.truncated), (1, false));
    assert_eq!(fake.get("bob", "user").unwrap().json, json!({"login": "bob"}));
    let api: Vec<_> = fake.log().into_iter().filter(|c| args_of(c)[0] == "api").collect();
    assert_eq!(args_of(&api[0]), ["api", "--method", "GET", "-i", "-H", "Accept: application/vnd.github+json", "user"]);
    assert_eq!(api[0]["token_account"], "alice");
    assert_eq!(api[1]["token_account"], "bob");
}

#[test]
fn accounts_used_in_parallel_never_mix_tokens() {
    let fake = Arc::new(Fake::standard());
    let mut threads = Vec::new();
    for n in 0..8 {
        let fake = Arc::clone(&fake);
        threads.push(std::thread::spawn(move || {
            let (account, other) = if n % 2 == 0 { ("alice", "bob") } else { ("bob", "alice") };
            for _ in 0..4 {
                let response = fake.get(account, "user").unwrap();
                assert_eq!(response.json["login"], account);
                assert_eq!(response.etag.unwrap(), format!("W/\"etag-{account}\""));
                // The other account has its own list, and the memberships differ.
                let memberships = fake.get(account, "user/memberships/orgs").unwrap();
                assert_eq!(memberships.json.as_array().unwrap().len(), if account == "alice" { 2 } else { 0 }, "{other}");
            }
        }));
    }
    for thread in threads {
        thread.join().unwrap();
    }
    let log = fake.log();
    let (mut alice, mut bob) = (0, 0);
    for call in &log {
        let is_api = args_of(call)[0] == "api";
        assert_eq!(call["token_set"], is_api, "only api calls carry a token: {call}");
        if is_api {
            match call["token_account"].as_str() {
                Some("alice") => alice += 1,
                Some("bob") => bob += 1,
                other => panic!("token of nobody: {other:?}"),
            }
        }
    }
    assert_eq!((alice, bob), (32, 32));
    assert!(!fake.log_text().contains(ALICE_TOKEN) && !fake.log_text().contains(BOB_TOKEN));
}

#[test]
fn pages_are_followed_up_to_a_limit() {
    let fake = Fake::standard();
    let all = fake.gh.get("alice", "user/repos", &[("per_page", "2")], &Cancel::new()).unwrap();
    assert_eq!((all.pages, all.truncated, all.json.as_array().unwrap().len()), (3, false, 5));
    let names: Vec<_> = all.json.as_array().unwrap().iter().map(|r| r["full_name"].as_str().unwrap()).collect();
    assert_eq!(names, ["alice/notes", "acme/api", "acme/web", "globex/docs", "other/lib"]);
    let two = fake.gh.clone().with_max_pages(2).get("alice", "user/repos", &[("per_page", "2")], &Cancel::new()).unwrap();
    assert_eq!((two.pages, two.truncated, two.json.as_array().unwrap().len()), (2, true, 4));
    let endless = fake.get("alice", "repos/e/endless").unwrap();
    assert_eq!((endless.pages, endless.truncated), (10, true));
    assert_eq!(endless.json.as_array().unwrap().len(), 10);
}

#[test]
fn a_next_link_by_id_is_followed_and_a_foreign_one_marks_the_list_incomplete() {
    let fake = Fake::standard();
    let all = fake.gh.get("alice", "orgs/acme/repos", &[("per_page", "1")], &Cancel::new()).unwrap();
    assert_eq!((all.pages, all.truncated, all.json.as_array().unwrap().len()), (2, false, 2));
    let calls: Vec<_> = fake.log().iter().map(args_of).collect();
    assert_eq!(calls.last().unwrap().last().unwrap(), "orgs/acme/repos?per_page=1&page=2");
    let foreign = fake.get("alice", "repos/e/badnext").unwrap();
    assert_eq!((foreign.pages, foreign.truncated), (1, true));
}

#[test]
fn http_failures_become_errors_for_people() {
    let fake = Fake::standard();
    let case = |name: &str| fake.get("alice", &format!("repos/e/{name}")).unwrap_err();
    assert_eq!(case("401"), GhError::Expired);
    assert_eq!(case("403-plain"), GhError::NoAccess);
    assert_eq!(case("404"), GhError::NoAccess);
    assert_eq!(case("500"), GhError::Unreachable);
    assert_eq!(case("503"), GhError::Unreachable);
    assert_eq!(case("403-rate"), GhError::RateLimited { seconds: 30 });
    assert_eq!(case("invalid"), GhError::Unreadable);
    match case("403-oauth") {
        GhError::Restricted { message } => assert!(message.contains("OAuth App access restrictions"), "{message}"),
        other => panic!("{other:?}"),
    }
    match case("403-sso") {
        GhError::Restricted { message } => assert!(message.contains("SAML"), "{message}"),
        other => panic!("{other:?}"),
    }
    assert!(case("403-oauth").to_string().contains("restricts this sign-in"));
    assert!(case("403-rate").to_string().contains("30 seconds"));
    // Not found for an unknown path is the same as no access.
    assert_eq!(fake.get("alice", "repos/nobody/nothing").unwrap_err(), GhError::NoAccess);
}

#[test]
fn no_error_log_or_debug_output_holds_a_token() {
    let fake = Fake::standard();
    let error = fake.get("alice", "repos/e/403-echo").unwrap_err();
    let shown = format!("{error:?} | {error} | {error:#?}");
    assert!(!shown.contains(ALICE_TOKEN) && !shown.contains("ghp_"), "{shown}");
    assert!(matches!(&error, GhError::Restricted { message } if message.contains("***")), "{shown}");
    assert!(!fake.log_text().contains(ALICE_TOKEN));
    assert!(!format!("{:?}", fake.gh).contains("ghp_"));
    // The redaction itself, with a token of a shape it does not know.
    let clean = redact("Authorization: Bearer abc-123 and odd-secret-77", &["odd-secret-77"]);
    assert!(!clean.contains("abc-123") && !clean.contains("odd-secret-77"), "{clean}");
}

#[test]
fn huge_output_is_cut_off_and_refused() {
    let fake = Fake::standard();
    let started = Instant::now();
    let error = fake.gh.clone().with_max_output(64 * 1024).get("alice", "repos/e/huge", &[], &Cancel::new()).unwrap_err();
    assert_eq!(error, GhError::Unreadable);
    assert!(started.elapsed() < Duration::from_secs(10));
    // Under the default limit (4 MiB) the same 5 MB answer is also refused.
    assert_eq!(fake.get("alice", "repos/e/huge").unwrap_err(), GhError::Unreadable);
}

#[test]
fn a_slow_answer_times_out_and_the_process_is_killed() {
    let fake = Fake::standard();
    let started = Instant::now();
    let error = fake.gh.clone().with_timeout(Duration::from_millis(600)).get("alice", "repos/e/slow", &[], &Cancel::new()).unwrap_err();
    assert_eq!(error, GhError::TimedOut);
    assert!(started.elapsed() < Duration::from_millis(2500), "waited {:?}", started.elapsed());
    assert!(error.to_string().contains("did not answer"));
}

fn heartbeat(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join("fake-gh-heartbeat.txt")).ok()
}

#[cfg(windows)] // other targets have no job object yet
#[test]
fn a_timeout_ends_the_children_of_the_process_too() {
    let fake = Fake::standard();
    let error = fake.gh.clone().with_timeout(Duration::from_millis(1500)).get("alice", "repos/e/hang-child", &[], &Cancel::new()).unwrap_err();
    assert_eq!(error, GhError::TimedOut);
    // The child had started (it wrote its heartbeat) and stopped with the process.
    std::thread::sleep(Duration::from_millis(300));
    let last = heartbeat(fake.dir.path()).expect("the child never started");
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(heartbeat(fake.dir.path()).unwrap(), last, "the child is still running");
}

#[test]
fn cancelling_stops_a_running_call() {
    let fake = Fake::standard();
    let cancel = Cancel::new();
    let later = cancel.clone();
    let canceller = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        later.cancel();
    });
    let started = Instant::now();
    let error = fake.gh.get("alice", "repos/e/slow", &[], &cancel).unwrap_err();
    canceller.join().unwrap();
    assert_eq!(error, GhError::Cancelled);
    assert!(started.elapsed() < Duration::from_millis(2500));
    // Already cancelled: nothing is started.
    let before = fake.log().len();
    assert_eq!(fake.gh.version(&cancel).unwrap_err(), GhError::Cancelled);
    assert_eq!(fake.log().len(), before);
}

#[test]
fn only_reads_of_allowed_paths_reach_the_program() {
    let fake = Fake::standard();
    for bad in ["users", "users/alice/repos", "users/-alice", "users/a.b", "graphql", "../user", "user/../x", "https://evil.com/user", "-user", "repos", "user?x=1", ""] {
        assert!(fake.get("alice", bad).is_err(), "{bad:?}");
    }
    assert!(fake.gh.get("alice", "user", &[("a b", "1")], &Cancel::new()).is_err());
    assert!(fake.log().is_empty(), "{:?}", fake.log());
    fake.get("alice", "user").unwrap();
    fake.gh.accounts(&Cancel::new()).unwrap();
    fake.gh.version(&Cancel::new()).unwrap();
    assert!(fake.log().iter().all(|c| c["refused"] == false));
}

#[test]
fn roles_read_from_what_github_sends() {
    let fake = Fake::standard();
    let repos = fake.get("alice", "orgs/acme/repos").unwrap().json;
    let roles: Vec<_> = repos.as_array().unwrap().iter().map(RepositoryRole::from_repository).collect();
    assert_eq!(roles, [RepositoryRole::Admin, RepositoryRole::Write, RepositoryRole::Triage, RepositoryRole::Read]);
    let visible: Vec<_> = repos.as_array().unwrap().iter().map(visible_to_others).collect();
    assert_eq!(visible, [false, false, true, true]);
    let memberships = fake.get("alice", "user/memberships/orgs").unwrap().json;
    let org_roles: Vec<_> = memberships.as_array().unwrap().iter().map(|m| OrganizationRole::from_membership(m["role"].as_str().unwrap())).collect();
    assert_eq!(org_roles, [OrganizationRole::Owner, OrganizationRole::Member]);
    assert_eq!(fake.get("alice", "user/orgs").unwrap().json.as_array().unwrap().len(), 2);
}

#[test]
fn the_fake_reads_its_files_from_the_environment_and_refuses_other_verbs() {
    let fake = Fake::standard();
    let dir = tempfile::tempdir().unwrap();
    let scenario = dir.path().join("s.json");
    let log = dir.path().join("l.jsonl");
    std::fs::write(&scenario, scenarios::standard().to_string()).unwrap();
    let program = fake.gh.program().to_path_buf();
    let run = |args: &[&str]| {
        std::process::Command::new(&program)
            .args(args)
            .env("FAKE_GH_SCENARIO", &scenario)
            .env("FAKE_GH_LOG", &log)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap()
    };
    assert!(run(&["--version"]).status.success());
    for refused in [&["auth", "switch"][..], &["auth", "login"], &["auth", "logout"], &["auth", "refresh"], &["repo", "delete", "x"], &["api", "--method", "POST", "-i", "user"]] {
        assert_eq!(run(refused).status.code(), Some(2), "{refused:?}");
    }
    let lines = std::fs::read_to_string(&log).unwrap();
    assert_eq!(lines.lines().count(), 7);
    assert_eq!(lines.matches("\"refused\":true").count(), 6);
    // The call made through `Gh` above left its own log untouched by these.
    assert!(fake.log().is_empty());
}

#[test]
fn the_workbench_scenarios_are_named_and_differ_where_they_should() {
    for name in ["standard", "workbench", "not_signed_in", "restricted", "slow"] {
        assert!(scenarios::named(name).is_some(), "{name}");
    }
    assert!(scenarios::named("nope").is_none());
    assert_eq!(scenarios::slow()["routes"][0]["delay_ms"], 8000);
    assert_eq!(scenarios::restricted()["routes"][0]["status"], 403);
    assert_eq!(scenarios::workbench()["routes"][0]["path"], "orgs/acme/repos");
    // The program prints a scenario by name, for scripts that write it to a file.
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_commit-bird-fake-gh"))
        .args(["--dump-scenario", "restricted"])
        .output()
        .unwrap();
    let printed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(printed, scenarios::restricted());
    assert!(!std::process::Command::new(env!("CARGO_BIN_EXE_commit-bird-fake-gh")).args(["--dump-scenario", "nope"]).status().unwrap().success());
}
