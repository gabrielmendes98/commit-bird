//! The pull request part of the stateful `commit-bird-fake-gh`, and the two pull request writes and
//! six reads of `commit_bird_platform::gh` through it. The real `gh` is never started: each test
//! copies the fake into its own folder, with its own scenario, state file and log.

use std::io::Write;
use std::process::{Command, Stdio};

use commit_bird_core::workbench::pulls::{self, Checks, ChecksState, FileContent, PullState, ReviewState};
use commit_bird_mock::gh::scenarios;
use commit_bird_platform::gh::{Cancel, Gh, GhError, IssueFields, IssueState, PullRead, Response, WriteRequest};
use serde_json::{Value, json};

const ACCEPT: &str = "Accept: application/vnd.github+json";
const REPO: &str = "acme/api";
const BRANCH: &str = "ticket-12-login";
const HEAD: &str = "1111111111111111111111111111111111111111";
const NEXT: &str = "2222222222222222222222222222222222222222";

struct Fake {
    dir: tempfile::TempDir,
    gh: Gh,
}

// The fake reads FAKE_GH_STATE from its environment, which the child inherits from the test
// process. Tests share one process, so each takes the lock while it sets its own path.
static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn with_state<T>(fake: &Fake, run: impl FnOnce() -> T) -> T {
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: serialised by ENV; no other thread of the test process reads the environment.
    unsafe {
        std::env::set_var("FAKE_GH_STATE", fake.file("state.json"));
    }
    let out = run();
    unsafe {
        std::env::remove_var("FAKE_GH_STATE");
    }
    out
}

fn seed() -> Value {
    json!({
        "clock": 0, "faults": [], "hooks": [],
        "repos": {
            REPO: {
                "private": true, "permissions": {"alice": "write", "bob": "read"}, "labels": [], "branches": ["main"], "heads": {BRANCH: HEAD}, "next_number": 7, "seq": 0,
                "issues": [{"number": 6, "title": "An issue", "body": "", "state": "open", "labels": [], "assignees": [], "user": {"login": "alice"}, "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z", "seq": 1}],
                "files": {BRANCH: [
                    {"sha": HEAD, "filename": "src/a.rs", "status": "modified", "additions": 1, "deletions": 1, "changes": 2, "patch": "@@ -1 +1 @@\n-old\n+new"},
                    {"sha": HEAD, "filename": "logo.png", "status": "added", "additions": 0, "deletions": 0, "changes": 0}
                ]},
                "checks": {HEAD: {"check_runs": [{"name": "build", "status": "completed", "conclusion": "success"}], "statuses": [{"context": "ci", "state": "pending"}]}}
            }
        }
    })
}

impl Fake {
    fn new() -> Self {
        Self::seeded(|_| {})
    }

    fn seeded(edit: impl FnOnce(&mut Value)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join(if cfg!(windows) { "gh.exe" } else { "gh" });
        std::fs::copy(env!("CARGO_BIN_EXE_commit-bird-fake-gh"), &program).unwrap();
        std::fs::write(dir.path().join("fake-gh-scenario.json"), scenarios::standard().to_string()).unwrap();
        let mut state = seed();
        edit(&mut state);
        std::fs::write(dir.path().join("state.json"), state.to_string()).unwrap();
        Self { gh: Gh::new(program), dir }
    }

    fn file(&self, name: &str) -> String {
        self.dir.path().join(name).to_string_lossy().into_owned()
    }

    fn state(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.file("state.json")).unwrap()).unwrap()
    }

    fn edit(&self, change: impl FnOnce(&mut Value)) {
        let mut state = self.state();
        change(&mut state);
        std::fs::write(self.file("state.json"), state.to_string()).unwrap();
    }

    fn log(&self) -> Vec<Value> {
        std::fs::read_to_string(self.file("fake-gh-log.jsonl")).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn writes(&self) -> Vec<Value> {
        self.log().into_iter().filter(|c| c["args"][0] == "api" && c["method"] != "GET").collect()
    }

    fn read(&self, account: &str, read: &PullRead) -> Result<Response, GhError> {
        self.gh.read_pull(account, read, None, &Cancel::new())
    }

    fn write(&self, account: &str, request: &WriteRequest) -> Result<(u16, Value), GhError> {
        self.gh.write(account, request, &Cancel::new()).map(|r| (r.status, r.json))
    }

    /// A raw call of the fake, not through `Gh`.
    fn raw(&self, args: &[&str], stdin: &str) -> i32 {
        let mut child = Command::new(self.gh.program())
            .args(args)
            .env("FAKE_GH_STATE", self.file("state.json"))
            .env("GH_TOKEN", scenarios::ALICE_TOKEN)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait().unwrap().code().unwrap()
    }
}

fn open(head: &str, base: &str) -> WriteRequest {
    WriteRequest::CreatePullRequest { repo: REPO.into(), title: "Repair the login".into(), body: "Text".into(), head: head.into(), base: base.into() }
}

fn comment(number: u64, commit: &str, body: &str) -> WriteRequest {
    WriteRequest::ReviewPullRequest { repo: REPO.into(), number, commit: commit.into(), body: body.into() }
}

fn refused(result: Result<(u16, Value), GhError>) -> String {
    match result {
        Err(GhError::Refused { message }) => message,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_pull_request_is_opened_as_a_draft_and_read_back() {
    let fake = Fake::new();
    with_state(&fake, || {
        let before = fake.read("alice", &PullRead::OfBranch { repo: REPO, branch: BRANCH }).unwrap();
        assert!(pulls::pulls_of_branch(&before.json, REPO, BRANCH, 1).unwrap().is_empty());
        let (status, made) = fake.write("alice", &open(BRANCH, "main")).unwrap();
        // Issues and pull requests share their numbers.
        assert_eq!((status, made["number"].as_u64(), made["draft"].as_bool()), (201, Some(7), Some(true)));
        let found = pulls::pulls_of_branch(&fake.read("alice", &PullRead::OfBranch { repo: REPO, branch: BRANCH }).unwrap().json, REPO, BRANCH, 5).unwrap();
        assert_eq!((found.len(), found[0].number, found[0].draft, found[0].state, found[0].head_sha.as_str()), (1, 7, true, PullState::Open, HEAD));
        assert_eq!(found[0].url_path, "acme/api/pull/7");
        // The checks, then the details with them.
        let runs = fake.read("bob", &PullRead::CheckRuns { repo: REPO, sha: HEAD }).unwrap().json;
        let status = fake.read("bob", &PullRead::Status { repo: REPO, sha: HEAD }).unwrap().json;
        let checks = pulls::parse_checks(Some(&runs), Some(&status));
        assert_eq!((checks.passed, checks.running, checks.state()), (1, 1, ChecksState::Running));
        let details = pulls::parse_pull(&fake.read("bob", &PullRead::One { repo: REPO, number: 7 }).unwrap().json, REPO, 7, checks, 5).unwrap();
        assert_eq!((details.title.as_str(), details.author.as_str(), details.base.as_str(), details.additions, details.deletions, details.changed_files), ("Repair the login", "alice", "main", 1, 1, 2));
        // The files.
        let files = fake.read("bob", &PullRead::Files { repo: REPO, number: 7 }).unwrap();
        let diff = pulls::parse_files(&files.json, !files.truncated).unwrap();
        assert_eq!(diff.paths(), ["logo.png", "src/a.rs"]);
        assert!(matches!(diff.files[0].content, FileContent::Text { cut: false, .. }) && diff.files[1].content == FileContent::Binary && !diff.cut);
        // What was sent: the one shape, and a body with the five fields.
        let sent = fake.writes();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["args"], json!(["api", "--method", "POST", "-i", "-H", ACCEPT, "--input", "-", "repos/acme/api/pulls"]));
        assert_eq!(serde_json::from_str::<Value>(sent[0]["body"].as_str().unwrap()).unwrap(), json!({"title": "Repair the login", "body": "Text", "head": BRANCH, "base": "main", "draft": true}));
        assert!(fake.log().iter().all(|c| c["refused"] == false));
    });
}

#[test]
fn a_second_click_and_wrong_branches_are_refused_by_github() {
    let fake = Fake::new();
    with_state(&fake, || {
        fake.write("alice", &open(BRANCH, "main")).unwrap();
        assert!(refused(fake.write("alice", &open(BRANCH, "main"))).contains("A pull request already exists for acme:ticket-12-login"));
        fake.write("alice", &open("ticket-99-not-pushed", "main")).unwrap_err();
        fake.write("alice", &open(BRANCH, "no-such-base")).unwrap_err();
        // A branch without a commit of its own.
        let base = commit_bird_mock::gh_pulls::made_up_sha(REPO, "main");
        fake.edit(|st| st["repos"][REPO]["heads"]["ticket-13"] = json!(base));
        assert!(refused(fake.write("alice", &open("ticket-13", "main"))).contains("No commits between main and ticket-13"));
        // Reading is not enough, and a private repository does not exist for a stranger.
        assert!(matches!(fake.write("bob", &open(BRANCH, "main")), Err(GhError::NoAccess)));
        assert_eq!(fake.state()["repos"][REPO]["pulls"].as_array().unwrap().len(), 1);
    });
}

#[test]
fn where_drafts_do_not_exist_nothing_is_opened() {
    let fake = Fake::seeded(|st| st["repos"][REPO]["no_drafts"] = json!(true));
    with_state(&fake, || {
        assert!(refused(fake.write("alice", &open(BRANCH, "main"))).contains("Draft pull requests are not supported"));
        // One try, and never again without the draft.
        assert_eq!((fake.writes().len(), fake.state()["repos"][REPO]["pulls"].is_null()), (1, true));
    });
}

#[test]
fn a_create_without_an_answer_is_found_by_the_read_and_not_repeated() {
    let fake = Fake::seeded(|st| st["faults"] = json!([{"method": "POST", "path": "repos/acme/api/pulls", "phase": "after", "kind": "unreachable", "times": 1}]));
    with_state(&fake, || {
        let error = fake.write("alice", &open(BRANCH, "main")).unwrap_err();
        assert!(error.write_unknown(), "{error:?}");
        let found = pulls::pulls_of_branch(&fake.read("alice", &PullRead::OfBranch { repo: REPO, branch: BRANCH }).unwrap().json, REPO, BRANCH, 5).unwrap();
        assert_eq!((found.len(), found[0].number, fake.writes().len()), (1, 7, 1));
    });
}

#[test]
fn a_review_is_a_comment_about_the_commit_that_was_read() {
    let fake = Fake::new();
    with_state(&fake, || {
        fake.write("alice", &open(BRANCH, "main")).unwrap();
        let (status, made) = fake.write("bob", &comment(7, HEAD, "One case is missing.")).unwrap();
        assert_eq!((status, made["state"].as_str()), (200, Some("COMMENTED")));
        let body = serde_json::from_str::<Value>(fake.writes()[1]["body"].as_str().unwrap()).unwrap();
        assert_eq!(body, json!({"commit_id": HEAD, "body": "One case is missing.", "event": "COMMENT"}));
        // After a new push the old commit is still part of it, a made-up one is not.
        fake.edit(|st| st["repos"][REPO]["heads"][BRANCH] = json!(NEXT));
        assert_eq!(fake.read("bob", &PullRead::One { repo: REPO, number: 7 }).unwrap().json["head"]["sha"], NEXT);
        fake.write("bob", &comment(7, HEAD, "Again about the first commit.")).unwrap();
        fake.write("bob", &comment(7, &"3".repeat(40), "x")).unwrap_err();
        assert!(matches!(fake.write("bob", &comment(8, HEAD, "x")), Err(GhError::NoAccess)));
        let reviews = pulls::parse_pull_reviews(&fake.read("alice", &PullRead::Reviews { repo: REPO, number: 7 }).unwrap().json).unwrap();
        assert_eq!(reviews.iter().map(|r| (r.author.as_str(), r.state)).collect::<Vec<_>>(), [("bob", ReviewState::Commented); 2]);
        assert!(pulls::already_posted(&reviews, HEAD, "One case is missing.") && !pulls::already_posted(&reviews, NEXT, "One case is missing."));
    });
}

#[test]
fn a_merge_on_github_is_seen_by_the_next_read() {
    let fake = Fake::seeded(|st| st["hooks"] = json!([{"method": "GET", "path": "repos/acme/api/pulls/7", "nth": 2, "mutate": {"repo": REPO, "pull": 7, "set": {"merged": true, "draft": false}}}]));
    with_state(&fake, || {
        fake.write("alice", &open(BRANCH, "main")).unwrap();
        let state = || pulls::parse_pull(&fake.read("alice", &PullRead::One { repo: REPO, number: 7 }).unwrap().json, REPO, 7, Checks::default(), 1).unwrap().pull;
        assert_eq!([state().state, state().state, state().state], [PullState::Open, PullState::Open, PullState::Merged]);
        assert!(!state().draft);
        // The list says it as well, without the field `merged`.
        let list = fake.read("alice", &PullRead::OfBranch { repo: REPO, branch: BRANCH }).unwrap().json;
        assert!(list[0].get("merged").is_none() && pulls::pulls_of_branch(&list, REPO, BRANCH, 1).unwrap()[0].state == PullState::Merged);
        // A closed one does not follow its branch any more.
        fake.edit(|st| st["repos"][REPO]["heads"][BRANCH] = json!(NEXT));
        assert_eq!(state().head_sha, HEAD);
    });
}

#[test]
fn an_unchanged_answer_is_a_304_and_the_list_has_pages() {
    let fake = Fake::seeded(|st| {
        st["repos"][REPO]["files"][BRANCH] = (0..130).map(|n| json!({"filename": format!("f{n}"), "status": "added", "additions": 1, "deletions": 0, "patch": "@@ -0,0 +1 @@\n+x"})).collect();
    });
    with_state(&fake, || {
        fake.write("alice", &open(BRANCH, "main")).unwrap();
        for read in [PullRead::OfBranch { repo: REPO, branch: BRANCH }, PullRead::One { repo: REPO, number: 7 }, PullRead::CheckRuns { repo: REPO, sha: HEAD }, PullRead::Status { repo: REPO, sha: HEAD }] {
            let first = fake.read("alice", &read).unwrap();
            let etag = first.etag.clone().unwrap();
            assert_eq!(fake.gh.read_pull("alice", &read, Some(&etag), &Cancel::new()).unwrap().status, 304, "{read:?}");
        }
        let files = fake.read("alice", &PullRead::Files { repo: REPO, number: 7 }).unwrap();
        assert_eq!((files.pages, files.truncated, pulls::parse_files(&files.json, true).unwrap().files.len()), (2, false, 130));
        let one = fake.gh.clone().with_max_pages(1).read_pull("alice", &PullRead::Files { repo: REPO, number: 7 }, None, &Cancel::new()).unwrap();
        assert!(one.truncated && pulls::parse_files(&one.json, !one.truncated).unwrap().cut);
        // After a push the same read is new.
        let read = PullRead::One { repo: REPO, number: 7 };
        let etag = fake.read("alice", &read).unwrap().etag.unwrap();
        fake.edit(|st| st["repos"][REPO]["heads"][BRANCH] = json!(NEXT));
        assert_eq!(fake.gh.read_pull("alice", &read, Some(&etag), &Cancel::new()).unwrap().status, 200);
    });
}

#[test]
fn the_head_can_come_from_a_bare_repository_on_disk() {
    let bare = tempfile::tempdir().unwrap();
    let refs = bare.path().join("refs").join("heads");
    std::fs::create_dir_all(&refs).unwrap();
    std::fs::write(refs.join(BRANCH), format!("{NEXT}\n")).unwrap();
    std::fs::write(bare.path().join("packed-refs"), format!("# pack-refs with: peeled\n{HEAD} refs/heads/main\n{HEAD} refs/heads/{BRANCH}\n")).unwrap();
    let fake = Fake::seeded(|st| {
        st["repos"][REPO]["git"] = json!(bare.path().to_string_lossy());
        st["repos"][REPO]["heads"] = json!({});
        st["repos"][REPO]["branches"] = json!([]);
    });
    with_state(&fake, || {
        assert_eq!(fake.write("alice", &open(BRANCH, "main")).unwrap().1["head"]["sha"], NEXT);
        // Another base name cannot leave the folder.
        fake.write("alice", &open(BRANCH, "x/../../packed-refs")).unwrap_err();
    });
}

#[test]
fn every_other_write_near_a_pull_request_is_refused_and_logged() {
    let fake = Fake::new();
    with_state(&fake, || fake.write("alice", &open(BRANCH, "main")).unwrap());
    let before = fake.state();
    let good = json!({"title": "t", "body": "b", "head": "ticket-13", "base": "main", "draft": true});
    let with = |key: &str, value: Value| {
        let mut body = good.clone();
        body[key] = value;
        body.to_string()
    };
    let review = |key: &str, value: Value| {
        let mut body = json!({"body": "b", "event": "COMMENT", "commit_id": HEAD});
        body[key] = value;
        body.to_string()
    };
    let without = |key: &str| {
        let mut body = good.clone();
        body.as_object_mut().unwrap().remove(key);
        body.to_string()
    };
    let (pulls, one, reviews) = ("repos/acme/api/pulls", "repos/acme/api/pulls/7", "repos/acme/api/pulls/7/reviews");
    let cases: Vec<(&str, &str, String)> = vec![
        ("POST", pulls, with("draft", json!(false))),
        ("POST", pulls, with("draft", json!("true"))),
        ("POST", pulls, without("draft")),
        ("POST", pulls, with("maintainer_can_modify", json!(true))),
        ("POST", pulls, with("head", json!("main"))),
        ("POST", pulls, with("head", json!("mallory:ticket-13"))),
        ("POST", pulls, with("title", json!(""))),
        ("POST", reviews, review("event", json!("APPROVE"))),
        ("POST", reviews, review("event", json!("REQUEST_CHANGES"))),
        ("POST", reviews, review("event", Value::Null)),
        ("POST", reviews, review("commit_id", json!("main"))),
        ("POST", reviews, review("body", json!(" "))),
        ("POST", reviews, review("comments", json!([]))),
        ("PUT", "repos/acme/api/pulls/7/merge", "{}".into()),
        ("PUT", "repos/acme/api/pulls/7/update-branch", "{}".into()),
        ("PATCH", one, json!({"state": "closed"}).to_string()),
        ("PATCH", one, json!({"draft": false}).to_string()),
        ("POST", "repos/acme/api/pulls/7/reviews/8001/events", json!({"event": "APPROVE"}).to_string()),
        ("PUT", "repos/acme/api/pulls/7/reviews/8001", json!({"body": "x"}).to_string()),
        ("POST", "repos/acme/api/pulls/7/requested_reviewers", json!({"reviewers": ["bob"]}).to_string()),
        ("POST", "repos/acme/api/pulls/7/comments", json!({"body": "x"}).to_string()),
        ("POST", "repos/acme/api/issues/7/comments", json!({"body": "x"}).to_string()),
        ("POST", "graphql", json!({"query": "mutation { mergePullRequest }"}).to_string()),
        // GitHub counts a pull request as an issue, so this one would close it.
        ("PATCH", "repos/acme/api/issues/7", json!({"state": "closed"}).to_string()),
        ("PATCH", "repos/ACME/api/issues/7", json!({"title": "x"}).to_string()),
    ];
    for (method, path, body) in &cases {
        assert_eq!(fake.raw(&["api", "--method", method, "-i", "-H", ACCEPT, "--input", "-", path], body), 2, "{method} {path} {body}");
    }
    let deletes = [one, "repos/acme/api/pulls/7/reviews/8001", "repos/acme/api/git/refs/heads/ticket-12-login"];
    for path in deletes {
        assert_eq!(fake.raw(&["api", "--method", "DELETE", "-i", "-H", ACCEPT, path], ""), 2, "{path}");
    }
    for args in [&["pr", "merge", "7"][..], &["pr", "create"], &["pr", "ready", "7"], &["pr", "review", "7", "--approve"]] {
        assert_eq!(fake.raw(args, ""), 2, "{args:?}");
    }
    assert_eq!(fake.state(), before);
    assert_eq!(fake.log().iter().filter(|c| c["refused"] == true).count(), cases.len() + deletes.len() + 4);
}

/// The one write that could reach a pull request is the update of an issue. The fake answers it
/// with an error, so an app that mixed the two up would fail its tests.
#[test]
fn an_update_of_an_issue_never_changes_a_pull_request() {
    let fake = Fake::new();
    with_state(&fake, || {
        fake.write("alice", &open(BRANCH, "main")).unwrap();
        let close = |number: u64| WriteRequest::UpdateIssue { repo: REPO.into(), number, fields: IssueFields { state: Some(IssueState::Closed), ..Default::default() } };
        assert_eq!(fake.write("alice", &close(6)).unwrap().1["state"], "closed");
        fake.write("alice", &close(7)).unwrap_err();
        assert_eq!(fake.state()["repos"][REPO]["pulls"][0]["state"], "open");
        // It is in the list of issues, with the mark that the app looks for.
        let issues = fake.gh.get("alice", "repos/acme/api/issues", &[("state", "all")], &Cancel::new()).unwrap().json;
        assert_eq!(issues.as_array().unwrap().iter().map(|i| (i["number"].as_u64().unwrap(), i["pull_request"].is_object())).collect::<std::collections::BTreeMap<_, _>>(), [(6, false), (7, true)].into());
    });
}
