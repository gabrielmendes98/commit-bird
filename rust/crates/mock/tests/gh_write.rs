//! The writes and the conditional read of `commit_bird_platform::gh` against the stateful
//! `commit-bird-fake-gh`. The real `gh` is never started: each test copies the fake into its own
//! folder, with its own scenario, state file and log.

use commit_bird_mock::gh::scenarios;
use commit_bird_platform::gh::{Cancel, Gh, GhError, IssueFields, IssueState, LabelFields, WriteRequest};
use serde_json::{Value, json};

struct Fake {
    dir: tempfile::TempDir,
    gh: Gh,
}

impl Fake {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join(if cfg!(windows) { "gh.exe" } else { "gh" });
        std::fs::copy(env!("CARGO_BIN_EXE_commit-bird-fake-gh"), &program).unwrap();
        std::fs::write(dir.path().join("fake-gh-scenario.json"), scenarios::standard().to_string()).unwrap();
        let repo = |private: bool, perms: Value| json!({"private": private, "permissions": perms, "labels": [], "issues": [], "next_number": 1, "seq": 0, "branches": ["main"]});
        let state = json!({"clock": 0, "faults": [], "hooks": [], "repos": {
            "acme/board": repo(true, json!({"alice": "write", "bob": "read"})),
        }});
        std::fs::write(dir.path().join("state.json"), state.to_string()).unwrap();
        Self { gh: Gh::new(program), dir }
    }

    fn state(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.dir.path().join("state.json")).unwrap()).unwrap()
    }

    fn log(&self) -> Vec<Value> {
        std::fs::read_to_string(self.dir.path().join("fake-gh-log.jsonl")).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }
}

fn fields(title: &str) -> IssueFields {
    IssueFields { title: Some(title.into()), body: Some("body".into()), labels: Some(vec!["meeting-copilot".into()]), ..Default::default() }
}

// The fake reads FAKE_GH_STATE from its environment, which the child inherits from the test
// process. Tests share one process, so each takes the lock while it sets its own path.
static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn with_state<T>(fake: &Fake, run: impl FnOnce() -> T) -> T {
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: serialised by ENV; no other thread of the test process reads the environment.
    unsafe {
        std::env::set_var("FAKE_GH_STATE", fake.dir.path().join("state.json"));
    }
    let out = run();
    unsafe {
        std::env::remove_var("FAKE_GH_STATE");
    }
    out
}

#[test]
fn a_write_creates_updates_and_labels_through_stdin() {
    let fake = Fake::new();
    with_state(&fake, || {
        let cancel = Cancel::new();
        let label = LabelFields { name: "copilot: todo".into(), color: "ededed".into(), description: "d".into() };
        fake.gh.write("alice", &WriteRequest::CreateLabel { repo: "acme/board".into(), label }, &cancel).unwrap();
        let made = fake.gh.write("alice", &WriteRequest::CreateIssue { repo: "acme/board".into(), fields: fields("First") }, &cancel).unwrap();
        assert_eq!((made.status, made.json["number"].as_u64()), (201, Some(1)));
        let patch = IssueFields { state: Some(IssueState::Closed), assignees: Some(vec!["alice".into()]), ..Default::default() };
        let done = fake.gh.write("alice", &WriteRequest::UpdateIssue { repo: "acme/board".into(), number: 1, fields: patch }, &cancel).unwrap();
        assert_eq!(done.json["state"], "closed");
        let issue = &fake.state()["repos"]["acme/board"]["issues"][0];
        assert_eq!((issue["title"].as_str(), issue["state"].as_str(), issue["assignees"][0].as_str()), (Some("First"), Some("closed"), Some("alice")));
        // The body went through stdin, the token went through the environment and was not logged.
        let log = fake.log();
        let writes: Vec<&Value> = log.iter().filter(|c| c["method"] == "POST" || c["method"] == "PATCH").collect();
        assert_eq!(writes.len(), 3);
        assert!(writes.iter().all(|c| c["args"].as_array().unwrap().iter().any(|a| a == "--input") && c["token_set"] == true && !c["refused"].as_bool().unwrap()));
        assert!(writes[1]["body"].as_str().unwrap().contains("First"));
        assert!(!serde_json::to_string(&log).unwrap().contains(scenarios::ALICE_TOKEN));
    });
}

#[test]
fn a_refused_write_is_an_answer_and_not_unknown() {
    let fake = Fake::new();
    with_state(&fake, || {
        let cancel = Cancel::new();
        // Bob can only read: GitHub answers 403 and nothing changed.
        fake.gh.write("alice", &WriteRequest::CreateIssue { repo: "acme/board".into(), fields: fields("One") }, &cancel).unwrap();
        let error = fake.gh.write("bob", &WriteRequest::UpdateIssue { repo: "acme/board".into(), number: 1, fields: fields("Changed") }, &cancel).unwrap_err();
        assert_eq!(error, GhError::NoAccess);
        assert!(!error.write_unknown());
        assert_eq!(fake.state()["repos"]["acme/board"]["issues"][0]["title"], "One");
        // A repository or number that is not valid never reaches the process.
        for bad in ["acme", "../x/y", "a/b/c"] {
            assert!(fake.gh.write("alice", &WriteRequest::CreateIssue { repo: bad.into(), fields: fields("x") }, &cancel).is_err());
        }
        assert!(fake.gh.write("alice", &WriteRequest::UpdateIssue { repo: "acme/board".into(), number: 0, fields: fields("x") }, &cancel).is_err());
        let bad_login = IssueFields { assignees: Some(vec!["a b".into()]), ..Default::default() };
        assert!(fake.gh.write("alice", &WriteRequest::UpdateIssue { repo: "acme/board".into(), number: 1, fields: bad_login }, &cancel).is_err());
        assert_eq!(fake.log().iter().filter(|c| c["method"] == "PATCH" || c["method"] == "POST").count(), 2, "only the two valid calls started a process");
    });
}

#[test]
fn a_failure_after_the_write_is_unknown_and_nothing_retries() {
    let fake = Fake::new();
    with_state(&fake, || {
        let mut state = fake.state();
        state["faults"] = json!([{"method": "POST", "path": "repos/acme/board/issues", "phase": "after", "kind": "unreachable", "times": 1}]);
        std::fs::write(fake.dir.path().join("state.json"), state.to_string()).unwrap();
        let error = fake.gh.write("alice", &WriteRequest::CreateIssue { repo: "acme/board".into(), fields: fields("Sent") }, &Cancel::new()).unwrap_err();
        assert_eq!(error, GhError::Unreachable);
        assert!(error.write_unknown(), "no answer: the issue may exist");
        // It does exist, and it was sent exactly once.
        assert_eq!(fake.state()["repos"]["acme/board"]["issues"].as_array().unwrap().len(), 1);
        assert_eq!(fake.log().iter().filter(|c| c["method"] == "POST").count(), 1);
    });
}

#[test]
fn a_conditional_read_costs_nothing_when_nothing_changed() {
    let fake = Fake::new();
    with_state(&fake, || {
        let cancel = Cancel::new();
        fake.gh.write("alice", &WriteRequest::CreateIssue { repo: "acme/board".into(), fields: fields("A") }, &cancel).unwrap();
        let query = [("state", "all"), ("per_page", "100")];
        let first = fake.gh.get_if("alice", "repos/acme/board/issues", &query, None, &cancel).unwrap();
        let etag = first.etag.clone().expect("an etag");
        assert_eq!(first.json.as_array().unwrap().len(), 1);
        let again = fake.gh.get_if("alice", "repos/acme/board/issues", &query, Some(&etag), &cancel).unwrap();
        assert_eq!((again.status, again.json.is_null()), (304, true));
        // A change makes the same tag stale: the full answer comes back.
        fake.gh.write("alice", &WriteRequest::CreateIssue { repo: "acme/board".into(), fields: fields("B") }, &cancel).unwrap();
        let changed = fake.gh.get_if("alice", "repos/acme/board/issues", &query, Some(&etag), &cancel).unwrap();
        assert_eq!((changed.status, changed.json.as_array().unwrap().len()), (200, 2));
        assert_eq!(fake.log().iter().filter(|c| c["args"].to_string().contains("If-None-Match")).count(), 2);
        // A tag that is not a tag is not sent at all.
        fake.gh.get_if("alice", "repos/acme/board/issues", &query, Some("bad tag\nx"), &cancel).unwrap();
        assert_eq!(fake.log().iter().filter(|c| c["args"].to_string().contains("If-None-Match")).count(), 2);
    });
}
