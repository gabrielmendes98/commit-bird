//! The stateful issues mode of `commit-bird-fake-gh` (`FAKE_GH_STATE`). The real `gh` is never
//! started; the built fake runs with a temp scenario, state file and log.

use std::io::Write;
use std::process::{Command, Stdio};

use commit_bird_mock::gh::scenarios;
use serde_json::{Value, json};

const ACCEPT: &str = "Accept: application/vnd.github+json";

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

struct Resp {
    status: u16,
    headers: Vec<(String, String)>,
    body: Value,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

struct World {
    dir: tempfile::TempDir,
}

fn tokens() -> Value {
    json!({"alice": "ghp_alice_t", "bob": "ghp_bob_t", "carol": "ghp_carol_t", "dave": "ghp_dave_t"})
}

impl World {
    fn new() -> Self {
        Self::seeded(|_| {})
    }

    fn seeded(edit: impl FnOnce(&mut Value)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut scenario = scenarios::standard();
        scenario["tokens"] = tokens();
        std::fs::write(dir.path().join("scenario.json"), scenario.to_string()).unwrap();
        let example = Command::new(env!("CARGO_BIN_EXE_commit-bird-fake-gh")).arg("--dump-state-example").output().unwrap();
        let mut state: Value = serde_json::from_slice(&example.stdout).unwrap();
        edit(&mut state);
        std::fs::write(dir.path().join("state.json"), state.to_string()).unwrap();
        Self { dir }
    }

    fn file(&self, name: &str) -> String {
        self.dir.path().join(name).to_string_lossy().into_owned()
    }

    fn state(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.file("state.json")).unwrap()).unwrap()
    }

    fn command(&self, account: Option<&str>) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_commit-bird-fake-gh"));
        cmd.env("FAKE_GH_SCENARIO", self.file("scenario.json"))
            .env("FAKE_GH_STATE", self.file("state.json"))
            .env("FAKE_GH_LOG", self.file("log.jsonl"))
            .env_remove("GH_TOKEN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(a) = account {
            cmd.env("GH_TOKEN", tokens()[a].as_str().unwrap());
        }
        cmd
    }

    fn run(&self, account: Option<&str>, args: &[&str], stdin: &str) -> Out {
        let mut child = self.command(account).args(args).spawn().unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        let out = child.wait_with_output().unwrap();
        Out {
            code: out.status.code().unwrap(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    fn get_h(&self, account: &str, path: &str, inm: Option<&str>) -> Resp {
        let mut args = vec!["api", "--method", "GET", "-i", "-H", ACCEPT];
        let header = inm.map(|e| format!("If-None-Match: {e}"));
        if let Some(h) = &header {
            args.extend(["-H", h]);
        }
        args.push(path);
        parse(&self.run(Some(account), &args, ""))
    }

    fn get(&self, account: &str, path: &str) -> Resp {
        self.get_h(account, path, None)
    }

    fn write(&self, account: &str, method: &str, path: &str, body: Value) -> Resp {
        parse(&self.run(Some(account), &["api", "--method", method, "-i", "-H", ACCEPT, "--input", "-", path], &body.to_string()))
    }

    fn post(&self, account: &str, path: &str, body: Value) -> Resp {
        self.write(account, "POST", path, body)
    }

    fn patch(&self, account: &str, path: &str, body: Value) -> Resp {
        self.write(account, "PATCH", path, body)
    }

    fn log(&self) -> Vec<Value> {
        std::fs::read_to_string(self.file("log.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }
}

fn parse(out: &Out) -> Resp {
    let (head, body) = out.stdout.split_once("\r\n\r\n").unwrap_or_else(|| panic!("no response: {:?} {:?}", out.stdout, out.stderr));
    let mut lines = head.lines();
    let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
    let headers = lines.filter_map(|l| l.split_once(": ")).map(|(k, v)| (k.to_string(), v.to_string())).collect();
    Resp { status, headers, body: serde_json::from_str(body).unwrap_or(Value::Null) }
}

const ISSUES: &str = "repos/acme/board/issues";

#[test]
fn example_state_and_time_format() {
    let w = World::new();
    let s = w.state();
    assert_eq!(s["repos"]["acme/board"]["private"], true);
    assert_eq!(s["repos"]["acme/board"]["permissions"], json!({"alice": "write", "bob": "write", "carol": "read"}));
    assert_eq!(s["repos"]["acme/open"]["private"], false);
    assert_eq!(s["repos"]["acme/board"]["issues"].as_array().unwrap().len(), 1);
    let r = w.post("alice", ISSUES, json!({"title": "t"}));
    assert_eq!(r.body["created_at"], "2026-01-01T00:00:01Z");
    assert_eq!(w.state()["clock"], 1);
    // a clock far enough to cross the minute, the day and the year
    let w = World::seeded(|s| s["clock"] = json!(365 * 86_400 - 1));
    assert_eq!(w.post("alice", ISSUES, json!({"title": "t"})).body["updated_at"], "2027-01-01T00:00:00Z");
}

#[test]
fn permission_matrix() {
    let w = World::new();
    // private: no entry is a 404 for every route
    for p in ["repos/acme/board", ISSUES, "repos/acme/board/issues/1", "repos/acme/board/labels", "repos/acme/board/branches/main"] {
        let r = w.get("dave", p);
        assert_eq!((r.status, &r.body["message"]), (404, &json!("Not Found")), "{p}");
    }
    assert_eq!(w.post("dave", ISSUES, json!({"title": "x"})).status, 404);
    assert_eq!(w.patch("dave", &format!("{ISSUES}/1"), json!({"title": "x"})).status, 404);
    assert_eq!(w.post("dave", "repos/acme/board/labels", json!({"name": "x"})).status, 404);
    assert_eq!(w.get("alice", "repos/acme/nope").status, 404);
    // roles
    let role = |who: &str, path: &str| w.get(who, path).body;
    assert_eq!(role("carol", "repos/acme/board")["role_name"], "read");
    assert_eq!(role("carol", "repos/acme/board")["permissions"], json!({"admin": false, "maintain": false, "push": false, "triage": false, "pull": true}));
    let alice = role("alice", "repos/acme/board");
    assert_eq!((alice["role_name"].as_str(), alice["permissions"]["push"].as_bool(), alice["permissions"]["triage"].as_bool()), (Some("write"), Some(true), Some(true)));
    assert_eq!(alice["full_name"], "acme/board");
    assert_eq!(alice["default_branch"], "main");
    // public: no entry reads as read; case-insensitive lookup
    let open = role("dave", "repos/ACME/Open");
    assert_eq!((open["role_name"].as_str(), open["private"].as_bool(), open["visibility"].as_str()), (Some("read"), Some(false), Some("public")));
    assert_eq!(w.get("dave", "repos/acme/open/issues").status, 200);
    assert_eq!(w.get("dave", "repos/ACME/BOARD/issues").status, 404);
    assert_eq!(w.get("carol", "repos/acme/BOARD/issues").status, 200);
    // writes by role
    let patch = |who: &str| w.patch(who, &format!("{ISSUES}/1"), json!({"title": "by ".to_string() + who}));
    let denied = patch("carol");
    assert_eq!((denied.status, &denied.body["message"]), (403, &json!("Must have triage access")));
    assert_eq!(w.post("carol", "repos/acme/board/labels", json!({"name": "x"})).status, 403);
    assert_eq!(patch("bob").status, 200);
    assert_eq!(w.post("bob", "repos/acme/board/labels", json!({"name": "x"})).status, 201);
    assert_eq!(w.post("dave", "repos/acme/open/issues", json!({"title": "from a stranger"})).status, 201);
    // the carol patch changed nothing
    assert_eq!(w.get("alice", &format!("{ISSUES}/1")).body["title"], "by bob");
}

#[test]
fn two_accounts_in_turn_and_in_parallel() {
    let w = World::new();
    assert_eq!(w.post("alice", ISSUES, json!({"title": "a1"})).body["number"], 2);
    assert_eq!(w.post("bob", ISSUES, json!({"title": "b1"})).body["number"], 3);
    assert_eq!(w.get("bob", "repos/acme/board/issues/2").body["user"]["login"], "alice");
    assert_eq!(w.get("alice", "repos/acme/board/issues/3").body["user"]["login"], "bob");
    let w = &w;
    std::thread::scope(|s| {
        for i in 0..8 {
            s.spawn(move || {
                let who = if i % 2 == 0 { "alice" } else { "bob" };
                assert_eq!(w.post(who, ISSUES, json!({"title": format!("p{i}")})).status, 201);
            });
        }
    });
    let st = w.state();
    let mut numbers: Vec<i64> = st["repos"]["acme/board"]["issues"].as_array().unwrap().iter().map(|i| i["number"].as_i64().unwrap()).collect();
    numbers.sort();
    assert_eq!(numbers, (1..=11).collect::<Vec<_>>());
    assert_eq!(st["clock"], 10);
    assert!(!std::path::Path::new(&w.file("state.json.lock")).exists());
}

#[test]
fn list_filters_order_and_pagination() {
    let w = World::new();
    for (t, l) in [("one", json!(["bug"])), ("two", json!(["bug", "ui"])), ("three", json!([]))] {
        assert_eq!(w.post("alice", ISSUES, json!({"title": t, "labels": l})).status, 201);
    }
    w.patch("alice", &format!("{ISSUES}/4"), json!({"state": "closed"}));
    let titles = |q: &str| -> Vec<String> {
        let r = w.get("carol", &format!("{ISSUES}{q}"));
        assert_eq!(r.status, 200);
        r.body.as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(titles(""), ["two", "one", "First issue"]);
    assert_eq!(titles("?state=closed"), ["three"]);
    assert_eq!(titles("?state=all"), ["three", "two", "one", "First issue"]);
    assert_eq!(titles("?labels=bug"), ["two", "one"]);
    assert_eq!(titles("?labels=bug,ui"), ["two"]);
    assert_eq!(titles("?labels=bug%2Cui&state=all"), ["two"]);
    assert_eq!(titles("?labels=nope"), Vec::<String>::new());
    // pagination
    let r = w.get("carol", &format!("{ISSUES}?state=all&per_page=2"));
    assert_eq!(r.body.as_array().unwrap().len(), 2);
    assert_eq!(r.header("Link"), Some("<https://api.github.com/repositories/1/issues?per_page=2&page=2>; rel=\"next\""));
    let r = w.get("carol", &format!("{ISSUES}?state=all&per_page=2&page=2"));
    assert_eq!(r.body.as_array().unwrap().len(), 2);
    assert_eq!(r.header("Link"), None);
    // issue shape
    let one = w.get("carol", &format!("{ISSUES}?labels=bug,ui")).body[0].clone();
    assert_eq!(one["labels"], json!([{"name": "bug", "color": "d73a4a"}, {"name": "ui", "color": "ededed"}]));
    assert_eq!(one["user"], json!({"login": "alice"}));
    assert_eq!(one["html_url"], "https://github.com/acme/board/issues/3");
    assert_eq!(one["assignee"], Value::Null);
}

#[test]
fn pull_requests_are_listed_like_github_does() {
    let w = World::seeded(|s| {
        let issues = s["repos"]["acme/board"]["issues"].as_array_mut().unwrap();
        let mut pr = issues[0].clone();
        pr["number"] = json!(2);
        pr["pull_request"] = json!({"url": "https://api.github.com/repos/acme/board/pulls/2"});
        issues.push(pr);
    });
    let r = w.get("alice", ISSUES);
    assert_eq!(r.body.as_array().unwrap().len(), 2);
    assert!(r.body.as_array().unwrap().iter().any(|i| i["pull_request"]["url"].is_string()));
    assert!(r.body.as_array().unwrap().iter().any(|i| i.get("pull_request").is_none()));
}

#[test]
fn etags_and_not_modified() {
    let w = World::new();
    let list = format!("{ISSUES}?state=open&per_page=30");
    let first = w.get("alice", &list);
    let etag = first.header("ETag").unwrap().to_string();
    assert!(etag.starts_with("W/\"i-acme/board-1-"), "{etag}");
    let same = w.get_h("alice", &list, Some(&etag));
    assert_eq!(same.status, 304);
    assert_eq!(same.header("ETag"), Some(etag.as_str()));
    // another query, another etag; a stale one is a full answer
    assert_ne!(w.get("alice", ISSUES).header("ETag"), Some(etag.as_str()));
    assert_eq!(w.get_h("alice", ISSUES, Some(&etag)).status, 200);
    // the single issue
    let one = w.get("alice", &format!("{ISSUES}/1"));
    let one_tag = one.header("ETag").unwrap().to_string();
    assert_eq!(one_tag, "W/\"issue-acme/board-1-1\"");
    assert_eq!(w.get_h("alice", &format!("{ISSUES}/1"), Some(&one_tag)).status, 304);
    // any change moves both
    w.patch("bob", &format!("{ISSUES}/1"), json!({"body": "changed"}));
    assert_eq!(w.get_h("alice", &list, Some(&etag)).status, 200);
    assert_ne!(w.get("alice", &list).header("ETag"), Some(etag.as_str()));
    assert_eq!(w.get_h("alice", &format!("{ISSUES}/1"), Some(&one_tag)).status, 200);
    // creating an issue moves the list tag
    let tag = w.get("alice", &list).header("ETag").unwrap().to_string();
    w.post("bob", ISSUES, json!({"title": "n"}));
    assert_eq!(w.get_h("alice", &list, Some(&tag)).status, 200);
    assert_eq!(w.get("alice", &format!("{ISSUES}/99")).status, 404);
    assert_eq!(w.get("alice", &format!("{ISSUES}/abc")).status, 404);
}

#[test]
fn create_patch_and_label_shapes() {
    let w = World::new();
    let made = w.post("alice", ISSUES, json!({"title": "Fix", "body": "text", "labels": ["bug", "new"], "assignees": ["bob", "carol"]}));
    assert_eq!(made.status, 201);
    let b = &made.body;
    assert_eq!((b["number"].as_i64(), b["state"].as_str(), b["body"].as_str()), (Some(2), Some("open"), Some("text")));
    assert_eq!(b["labels"], json!([{"name": "bug", "color": "d73a4a"}, {"name": "new", "color": "ededed"}]));
    assert_eq!(b["assignee"], json!({"login": "bob"}));
    assert_eq!(b["assignees"], json!([{"login": "bob"}, {"login": "carol"}]));
    assert_eq!(b["user"], json!({"login": "alice"}));
    assert_eq!(b["html_url"], "https://github.com/acme/board/issues/2");
    // the unknown label was created
    let labels = w.get("carol", "repos/acme/board/labels").body;
    assert_eq!(labels.as_array().unwrap().len(), 2);
    // validation
    for bad in [json!({}), json!({"title": ""}), json!({"title": 5}), json!({"title": "x".repeat(257)}), json!({"title": "t", "body": "y".repeat(65_537)}), json!({"title": "t", "labels": "bug"})] {
        let r = w.post("alice", ISSUES, bad);
        assert_eq!((r.status, &r.body["message"]), (422, &json!("Validation Failed")));
    }
    assert_eq!(w.post("alice", ISSUES, json!({"title": "x".repeat(256), "body": "y".repeat(65_536)})).status, 201);
    // patch: replaces labels and assignees, unknown fields are ignored, always touches
    let before = w.get("alice", &format!("{ISSUES}/2")).body;
    let p = w.patch("bob", &format!("{ISSUES}/2"), json!({"title": "Fixed", "state": "closed", "labels": ["ui"], "assignees": [], "zzz": 1}));
    assert_eq!(p.status, 200);
    assert_eq!((p.body["title"].as_str(), p.body["state"].as_str()), (Some("Fixed"), Some("closed")));
    assert_eq!(p.body["labels"], json!([{"name": "ui", "color": "ededed"}]));
    assert_eq!(p.body["assignees"], json!([]));
    assert_ne!(p.body["updated_at"], before["updated_at"]);
    assert_eq!(p.body["created_at"], before["created_at"]);
    let empty = w.patch("bob", &format!("{ISSUES}/2"), json!({}));
    assert_eq!(empty.status, 200);
    assert_ne!(empty.body["updated_at"], p.body["updated_at"]);
    assert_eq!(w.patch("bob", &format!("{ISSUES}/2"), json!({"state": "weird"})).status, 422);
    assert_eq!(w.patch("bob", &format!("{ISSUES}/77"), json!({"title": "x"})).status, 404);
    // labels
    let l = w.post("bob", "repos/acme/board/labels", json!({"name": "Docs", "color": "0075ca", "description": "Docs"}));
    assert_eq!((l.status, l.body), (201, json!({"name": "Docs", "color": "0075ca", "description": "Docs"})));
    for dup in ["docs", "DOCS", "bug"] {
        assert_eq!(w.post("bob", "repos/acme/board/labels", json!({"name": dup})).status, 422);
    }
    assert_eq!(w.post("bob", "repos/acme/board/labels", json!({})).status, 422);
    assert!(w.get("bob", "repos/acme/board/labels?per_page=1").header("Link").is_some());
    // branches
    assert_eq!(w.get("bob", "repos/acme/board/branches/main").body["name"], "main");
    assert_eq!(w.get("bob", "repos/acme/board/branches/dev").status, 404);
}

#[test]
fn read_role_drops_labels_and_assignees() {
    let w = World::new();
    for (who, repo) in [("carol", "acme/board"), ("dave", "acme/open")] {
        let r = w.post(who, &format!("repos/{repo}/issues"), json!({"title": "q", "labels": ["bug", "zzz"], "assignees": ["alice"]}));
        assert_eq!(r.status, 201, "{who}");
        assert_eq!((r.body["labels"].clone(), r.body["assignees"].clone()), (json!([]), json!([])), "{who}");
    }
    let labels = w.get("alice", "repos/acme/board/labels").body;
    assert_eq!(labels.as_array().unwrap().len(), 1);
    assert_eq!(w.state()["repos"]["acme/open"]["labels"], json!([]));
}

fn refused_case(w: &World, account: &str, args: &[&str], stdin: &str) {
    let before = std::fs::read_to_string(w.file("state.json")).unwrap();
    let n = w.log().len();
    let out = w.run(Some(account), args, stdin);
    assert_eq!(out.code, 2, "{args:?}: {}", out.stderr);
    assert_eq!(out.stdout, "");
    assert_eq!(std::fs::read_to_string(w.file("state.json")).unwrap(), before, "{args:?}");
    let log = w.log();
    assert_eq!(log.len(), n + 1);
    assert_eq!(log[n]["refused"], true, "{args:?}");
}

#[test]
fn refused_commands_change_nothing() {
    let w = World::new();
    let i = "repos/acme/board/issues";
    let body = r#"{"title":"x"}"#;
    let w = &w;
    let w_ = |args: &[&str], stdin: &str| refused_case(w, "alice", args, stdin);
    w_(&["api", "--method", "DELETE", "-i", "-H", ACCEPT, "--input", "-", "repos/acme/board/labels/bug"], "");
    w_(&["api", "--method", "DELETE", "-i", "-H", ACCEPT, "--input", "-", i], body);
    w_(&["api", "--method", "PUT", "-i", "-H", ACCEPT, "--input", "-", "repos/acme/board/issues/1"], body);
    w_(&["api", "--method", "PUT", "-i", "-H", ACCEPT, "--input", "-", "repos/acme/board/issues/1/labels"], "{}");
    w_(&["api", "--method", "POST", "-i", "-H", ACCEPT, "--input", "-", "repos/acme/board/issues/1/comments"], r#"{"body":"hi"}"#);
    w_(&["api", "--method", "POST", "-i", "-H", ACCEPT, "--input", "-", "repos/acme/board/issues/1/labels"], r#"{"labels":["bug"]}"#);
    w_(&["api", "--method", "PATCH", "-i", "-H", ACCEPT, "--input", "-", "repos/acme/board/issues/x"], body);
    w_(&["api", "--method", "PATCH", "-i", "-H", ACCEPT, "--input", "-", "repos/acme/board/issues"], body);
    w_(&["api", "--method", "PATCH", "-i", "-H", ACCEPT, "--input", "-", "repos/acme/board/labels/bug"], body);
    w_(&["api", "--method", "POST", "-i", "-H", ACCEPT, "--input", "-", "repos/acme/board/issues", "extra"], body);
    w_(&["api", "--method", "POST", "-i", "-H", ACCEPT, "--input", "-", "-X", "DELETE", i], body);
    w_(&["api", "--method", "POST", "-i", "-H", ACCEPT, "--input", "body.json", i], body);
    w_(&["api", "--method", "POST", "-i", "-H", ACCEPT, "-f", "title=x", i], "");
    w_(&["api", "--method", "POST", "-i", "-H", ACCEPT, "-F", "title=x", i], "");
    w_(&["api", "--method", "POST", "-i", "-H", ACCEPT, "--paginate", "--input", "-", i], body);
    w_(&["api", "--method", "POST", "-i", "--input", "-", i], body);
    w_(&["api", "--method", "GET", "-i", "--paginate", i], "");
    w_(&["api", "--method", "GET", "-i", "-f", "a=b", i], "");
    w_(&["api", "--method", "POST", "-i", "-H", ACCEPT, "--input", "-", i], "not json");
    w_(&["api", "--method", "POST", "-i", "-H", ACCEPT, "--input", "-", i], r#"["x"]"#);
    w_(&["api", "--method", "POST", "-i", "-H", ACCEPT, "--input", "-", i], &format!("{{\"title\":\"{}\"}}", "x".repeat(1 << 20)));
    // a refused body is in the log too, and every call is logged as refused
    let log = w.log();
    assert!(log.iter().any(|e| e["body"] == "not json" && e["method"] == "POST" && e["path"] == i));
    assert!(log.iter().all(|e| e["refused"] == true));
    assert_eq!(w.state()["clock"], 0);
}

#[test]
fn writes_are_refused_without_the_state_mode() {
    let w = World::new();
    let mut cmd = w.command(Some("alice"));
    cmd.env_remove("FAKE_GH_STATE").args(["api", "--method", "POST", "-i", "-H", ACCEPT, "--input", "-", ISSUES]);
    let mut child = cmd.spawn().unwrap();
    let _ = child.stdin.take().unwrap().write_all(br#"{"title":"x"}"#);
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(w.log()[0]["refused"], true);
    assert_eq!(w.state()["clock"], 0);
}

#[test]
fn scenario_routes_still_answer_and_the_log_has_no_token() {
    let w = World::new();
    let r = w.get("alice", "user");
    assert_eq!((r.status, r.body["login"].as_str()), (200, Some("alice")));
    // a call without a token keeps the old behaviour
    let out = w.run(None, &["api", "--method", "GET", "-i", "-H", ACCEPT, ISSUES], "");
    assert_eq!(out.code, 4);
    w.post("alice", ISSUES, json!({"title": "secret check"}));
    let log = w.log();
    let post = log.iter().find(|e| e["method"] == "POST").unwrap();
    assert_eq!(post["path"], ISSUES);
    assert_eq!(post["account"], "alice");
    assert_eq!(post["body"], r#"{"title":"secret check"}"#);
    assert_eq!(post["refused"], false);
    let get = log.iter().find(|e| e["path"] == "user").unwrap();
    assert_eq!((get["method"].as_str(), get["account"].as_str()), (Some("GET"), Some("alice")));
    assert!(get.get("body").is_none());
    let everything = std::fs::read_to_string(w.file("log.jsonl")).unwrap() + &std::fs::read_to_string(w.file("state.json")).unwrap();
    for t in tokens().as_object().unwrap().values() {
        assert!(!everything.contains(t.as_str().unwrap()));
    }
}

fn fault(method: &str, path: &str, phase: &str, kind: &str, times: i64) -> Value {
    json!({"method": method, "path": path, "phase": phase, "kind": kind, "times": times})
}

/// The Python test scripts read the state while the app works, and Windows does not replace a file
/// that somebody opened like that.
#[test]
#[cfg(windows)]
fn a_change_survives_a_reader_or_is_reported_as_lost() {
    use std::os::windows::fs::OpenOptionsExt;
    const READ_AND_WRITE_BUT_NOT_DELETE: u32 = 1 | 2;
    let w = World::seeded(|s| s["faults"] = json!([fault("GET", ISSUES, "before", "http500", 1)]));
    let read_for = |ms| {
        let file = std::fs::OpenOptions::new().read(true).share_mode(READ_AND_WRITE_BUT_NOT_DELETE).open(w.file("state.json")).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(ms));
            drop(file);
        })
    };
    let count = || w.state()["repos"]["acme/board"]["issues"].as_array().unwrap().len();
    let before = count();

    let reader = read_for(400);
    assert_eq!(w.get("alice", ISSUES).status, 500);
    reader.join().unwrap();
    assert_eq!(w.state()["faults"][0]["times"], 0, "the fault is used up");

    let reader = read_for(400);
    assert_eq!(w.post("alice", ISSUES, json!({"title": "kept"})).status, 201);
    reader.join().unwrap();
    assert_eq!(count(), before + 1);

    // Longer than the fake waits: the change is lost, and the answer says so.
    let reader = read_for(4000);
    let r = w.post("alice", ISSUES, json!({"title": "lost"}));
    assert_eq!((r.status, &r.body["message"]), (500, &json!("fake gh: the state was not saved")));
    reader.join().unwrap();
    assert_eq!(count(), before + 1);
    assert!(std::fs::read_dir(w.dir.path()).unwrap().all(|f| !f.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
}

#[test]
fn faults_before_and_after() {
    let w = World::seeded(|s| {
        s["faults"] = json!([
            fault("POST", ISSUES, "before", "http500", 1),
            fault("POST", ISSUES, "after", "unreachable", 1),
            fault("PATCH", "repos/acme/board/issues/1", "after", "rate_limit", 1),
            fault("GET", "repos/ACME/board/issues", "before", "http500", 2),
        ]);
        s["faults"][3]["account"] = json!("bob");
    });
    let count = || w.state()["repos"]["acme/board"]["issues"].as_array().unwrap().len();
    // before: nothing applied, the fault is used up
    let r = w.post("alice", ISSUES, json!({"title": "one"}));
    assert_eq!((r.status, &r.body["message"]), (500, &json!("Server Error")));
    assert_eq!((count(), w.state()["faults"][0]["times"].clone()), (1, json!(0)));
    // after + unreachable: applied, and nothing on stdout
    let out = w.run(Some("alice"), &["api", "--method", "POST", "-i", "-H", ACCEPT, "--input", "-", ISSUES], r#"{"title":"two"}"#);
    assert_eq!((out.code, out.stdout.as_str(), out.stderr.trim()), (1, "", "error connecting to api.github.com: i/o timeout"));
    assert_eq!(count(), 2);
    // the third try goes through
    assert_eq!(w.post("alice", ISSUES, json!({"title": "three"})).body["number"], 3);
    // after + rate limit on a patch
    let r = w.patch("alice", &format!("{ISSUES}/1"), json!({"title": "changed"}));
    assert_eq!(r.status, 403);
    assert_eq!((r.header("Retry-After"), r.header("X-RateLimit-Remaining")), (Some("30"), Some("0")));
    assert_eq!(r.body["message"], "You have exceeded a secondary rate limit.");
    assert_eq!(w.state()["repos"]["acme/board"]["issues"][0]["title"], "changed");
    // an account filter and `times`
    assert_eq!(w.get("alice", ISSUES).status, 200);
    assert_eq!(w.get("bob", ISSUES).status, 500);
    assert_eq!(w.get("bob", ISSUES).status, 500);
    assert_eq!(w.get("bob", ISSUES).status, 200);
}

#[test]
fn a_hanging_call_does_not_hold_the_lock() {
    let w = World::seeded(|s| s["faults"] = json!([fault("GET", "repos/acme/board/issues/1", "before", "hang", 1)]));
    let mut child = w.command(Some("alice")).args(["api", "--method", "GET", "-i", "-H", ACCEPT, "repos/acme/board/issues/1"]).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(child.try_wait().unwrap().is_none());
    let start = std::time::Instant::now();
    assert_eq!(w.get("alice", "repos/acme/board/issues/1").status, 200);
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
    child.kill().unwrap();
    let _ = child.wait();
}

#[test]
fn hooks_change_the_issue_after_the_nth_call() {
    let path = "repos/acme/board/issues/1";
    let w = World::seeded(|s| {
        s["hooks"] = json!([{"method": "GET", "path": path, "nth": 2, "fired": false,
            "mutate": {"repo": "acme/board", "number": 1, "set": {"title": "raced", "labels": ["bug"], "assignees": ["bob"], "state": "closed"}}}]);
    });
    let first = w.get("alice", path);
    assert_eq!(first.body["title"], "First issue");
    let tag = first.header("ETag").unwrap().to_string();
    assert_eq!(w.state()["hooks"][0]["fired"], false);
    // the second call still sees the old issue, and then the issue changes
    let second = w.get_h("alice", path, Some(&tag));
    assert_eq!(second.status, 304);
    let st = w.state();
    assert_eq!(st["hooks"][0]["fired"], true);
    assert_eq!(st["clock"], 1);
    let issue = &st["repos"]["acme/board"]["issues"][0];
    assert_eq!((issue["title"].as_str(), issue["state"].as_str(), issue["seq"].as_i64()), (Some("raced"), Some("closed"), Some(2)));
    assert_eq!(issue["updated_at"], "2026-01-01T00:00:01Z");
    assert_eq!(st["repos"]["acme/board"]["seq"], 2);
    let third = w.get_h("alice", path, Some(&tag));
    assert_eq!(third.status, 200);
    assert_eq!(third.body["title"], "raced");
    assert_eq!(third.body["labels"], json!([{"name": "bug", "color": "d73a4a"}]));
    // fired once only
    w.get("alice", path);
    assert_eq!(w.state()["clock"], 1);
}

#[test]
fn rate_limit_runs_out() {
    let w = World::seeded(|s| s["rate_limit"] = json!({"remaining": 2, "retry_after": 45}));
    assert_eq!(w.get("alice", ISSUES).status, 200);
    assert_eq!(w.get("alice", "user").status, 200);
    let r = w.get("alice", ISSUES);
    assert_eq!((r.status, r.header("Retry-After"), r.header("X-RateLimit-Remaining")), (403, Some("45"), Some("0")));
    let w2 = w.post("alice", ISSUES, json!({"title": "late"}));
    assert_eq!(w2.status, 403);
    assert_eq!(w.state()["repos"]["acme/board"]["issues"].as_array().unwrap().len(), 1);
    // removing the key lifts it
    let mut s = w.state();
    s.as_object_mut().unwrap().remove("rate_limit");
    std::fs::write(w.file("state.json"), s.to_string()).unwrap();
    assert_eq!(w.get("alice", ISSUES).status, 200);
}

#[test]
fn a_stale_lock_is_broken() {
    let w = World::new();
    let lock = w.file("state.json.lock");
    std::fs::write(&lock, "").unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    std::fs::File::options().write(true).open(&lock).unwrap().set_modified(old).unwrap();
    assert_eq!(w.get("alice", ISSUES).status, 200);
    assert!(!std::path::Path::new(&lock).exists());
}
