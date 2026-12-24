//! The people part of the stateful `commit-bird-fake-gh`, and the four people writes of
//! `commit_bird_platform::gh` through it. The real `gh` is never started: each test copies the
//! fake into its own folder, with its own scenario, state file and log.

use std::io::Write;
use std::process::{Command, Stdio};

use commit_bird_mock::gh::scenarios;
use commit_bird_platform::gh::{Cancel, Gh, GhError, Invitee, Permission, WriteRequest};
use serde_json::{Value, json};

const ACCEPT: &str = "Accept: application/vnd.github+json";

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
        "clock": 0, "faults": [], "hooks": [], "next_invitation": 501,
        "users": {"alice": {"id": 101}, "bob": {"id": 102}, "carol": {"id": 103}, "dave": {"id": 104}, "erin": {"id": 105}, "globex": {"id": 900, "type": "Organization"}},
        "orgs": {"acme": {
            "members": {"alice": "admin", "bob": "member", "carol": "admin"},
            "teams": [{"id": 7, "name": "Platform", "slug": "platform"}],
            "plan": {"name": "team", "seats": 10, "filled_seats": 7},
            "invitations": [{"id": 500, "login": "erin", "email": null, "role": "direct_member", "inviter": "carol", "created_at": "2026-01-01T00:00:00Z", "team_ids": []}]
        }},
        "repos": {
            "acme/board": {"private": true, "permissions": {"alice": "admin", "bob": "write"}, "labels": [], "issues": [], "next_number": 1, "seq": 0, "branches": ["main"]},
            "alice/notes": {"private": false, "permissions": {"alice": "admin"}, "labels": [], "issues": [], "next_number": 1, "seq": 0, "branches": ["main"]}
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

    fn log(&self) -> Vec<Value> {
        std::fs::read_to_string(self.file("fake-gh-log.jsonl")).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn writes(&self) -> Vec<Value> {
        self.log().into_iter().filter(|c| c["args"][0] == "api" && c["method"] != "GET").collect()
    }

    fn get(&self, account: &str, path: &str) -> Result<Value, GhError> {
        self.gh.get(account, path, &[("per_page", "100")], &Cancel::new()).map(|r| r.json)
    }

    fn write(&self, account: &str, request: &WriteRequest) -> Result<(u16, Value), GhError> {
        self.gh.write(account, request, &Cancel::new()).map(|r| (r.status, r.json))
    }

    fn invite(&self, account: &str, invitee: Invitee, team: Option<u64>) -> Result<(u16, Value), GhError> {
        self.write(account, &WriteRequest::InviteToOrganization { org: "acme".into(), invitee, team })
    }

    fn add(&self, account: &str, repo: &str, login: &str, permission: Permission) -> Result<(u16, Value), GhError> {
        self.write(account, &WriteRequest::InviteToRepository { repo: repo.into(), login: login.into(), permission })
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

fn logins(list: &Value) -> Vec<&str> {
    list.as_array().unwrap().iter().filter_map(|p| p["login"].as_str()).collect()
}

#[test]
fn the_reads_follow_what_the_account_may_see() {
    let fake = Fake::new();
    with_state(&fake, || {
        assert_eq!(fake.get("alice", "user/memberships/orgs/acme").unwrap()["role"], "admin");
        assert_eq!(fake.get("bob", "user/memberships/orgs/ACME").unwrap()["role"], "member");
        assert_eq!(fake.get("alice", "user/memberships/orgs/other"), Err(GhError::NoAccess));
        let by_role = |role: &str| fake.gh.get("bob", "orgs/acme/members", &[("role", role), ("per_page", "100")], &Cancel::new()).unwrap().json;
        assert_eq!(logins(&by_role("admin")), ["alice", "carol"]);
        assert_eq!(logins(&by_role("member")), ["bob"]);
        // One person: 204 without a body is an answer, 404 is none.
        assert_eq!(fake.get("alice", "orgs/acme/members/BOB"), Ok(Value::Null));
        assert_eq!(fake.get("alice", "orgs/acme/members/dave"), Err(GhError::NoAccess));
        assert_eq!(fake.get("alice", "users/Dave").unwrap()["id"], 104);
        assert_eq!(fake.get("alice", "users/globex").unwrap()["type"], "Organization");
        assert_eq!(fake.get("alice", "users/nobody"), Err(GhError::NoAccess));
        // Pending invitations, and the plan, are for owners.
        assert_eq!(logins(&fake.get("alice", "orgs/acme/invitations").unwrap()), ["erin"]);
        assert_eq!(fake.get("bob", "orgs/acme/invitations"), Err(GhError::NoAccess));
        assert_eq!(fake.get("alice", "orgs/acme").unwrap()["plan"]["seats"], 10);
        assert!(fake.get("bob", "orgs/acme").unwrap().get("plan").is_none());
        assert_eq!(fake.get("alice", "orgs/acme/teams").unwrap()[0]["name"], "Platform");
        // Repositories.
        let people = fake.get("bob", "repos/acme/board/collaborators").unwrap();
        assert_eq!(people.as_array().unwrap().iter().map(|p| (p["login"].as_str().unwrap(), p["role_name"].as_str().unwrap())).collect::<Vec<_>>(), [("alice", "admin"), ("bob", "write")]);
        assert_eq!(fake.get("bob", "repos/alice/notes/collaborators"), Err(GhError::NoAccess));
        assert_eq!(fake.get("bob", "repos/acme/board/invitations"), Err(GhError::NoAccess));
        assert_eq!(fake.get("alice", "repos/acme/board/invitations"), Ok(json!([])));
        assert_eq!(fake.get("alice", "repos/acme/board").unwrap()["owner"]["type"], "Organization");
        assert_eq!(fake.get("alice", "repos/alice/notes").unwrap()["owner"]["type"], "User");
    });
}

#[test]
fn an_owner_invites_by_login_and_by_e_mail_and_cancels() {
    let fake = Fake::new();
    with_state(&fake, || {
        let (status, made) = fake.invite("alice", Invitee::Id(104), None).unwrap();
        assert_eq!((status, made["login"].as_str(), made["role"].as_str(), made["id"].as_u64()), (201, Some("dave"), Some("direct_member"), Some(501)));
        assert_eq!(fake.invite("carol", Invitee::Id(104), None), Err(GhError::NotSignedIn), "carol is not signed in on this PC");
        let (_, made) = fake.invite("alice", Invitee::Email("frank@example.com".into()), Some(7)).unwrap();
        assert_eq!((made["email"].as_str(), made["login"].is_null(), made["team_count"].as_u64()), (Some("frank@example.com"), true, Some(1)));
        // The bodies went through stdin and hold the fixed role.
        let writes = fake.writes();
        let body = |n: usize| serde_json::from_str::<Value>(writes[n]["body"].as_str().unwrap()).unwrap();
        assert_eq!(body(0), json!({"invitee_id": 104, "role": "direct_member", "team_ids": []}));
        assert_eq!(body(1), json!({"email": "frank@example.com", "role": "direct_member", "team_ids": [7]}));
        assert!(writes.iter().all(|c| c["token_set"] == true && c["refused"] == false && c["args"].as_array().unwrap().iter().any(|a| a == "--input")));
        // Cancel: no body, no `--input`, and the answer without a body is a success.
        let done = fake.write("alice", &WriteRequest::CancelOrganizationInvitation { org: "acme".into(), id: 501 }).unwrap();
        assert_eq!(done, (204, Value::Null));
        let last = fake.writes().pop().unwrap();
        assert_eq!(last["args"], json!(["api", "--method", "DELETE", "-i", "-H", ACCEPT, "orgs/acme/invitations/501"]));
        assert!(last["body"].is_null());
        assert_eq!(fake.write("alice", &WriteRequest::CancelOrganizationInvitation { org: "acme".into(), id: 501 }), Err(GhError::NoAccess));
        let pending = fake.state()["orgs"]["acme"]["invitations"].clone();
        assert_eq!(pending.as_array().unwrap().iter().map(|i| i["id"].as_u64().unwrap()).collect::<Vec<_>>(), [500, 502]);
        // Nobody was added, removed or changed.
        assert_eq!(fake.state()["orgs"]["acme"]["members"], seed()["orgs"]["acme"]["members"]);
    });
}

#[test]
fn a_refusal_is_an_answer_with_githubs_reason() {
    let fake = Fake::new();
    with_state(&fake, || {
        let refused = fake.invite("alice", Invitee::Id(102), None).unwrap_err();
        assert!(matches!(&refused, GhError::Refused { message } if message.contains("already a part of this organization")), "{refused:?}");
        assert!(!refused.write_unknown());
        assert!(!fake.invite("alice", Invitee::Id(105), None).unwrap_err().write_unknown(), "already invited");
        assert!(!fake.invite("alice", Invitee::Id(104), Some(99)).unwrap_err().write_unknown(), "no such team");
        // A member may not invite or cancel.
        for request in [
            WriteRequest::InviteToOrganization { org: "acme".into(), invitee: Invitee::Id(104), team: None },
            WriteRequest::CancelOrganizationInvitation { org: "acme".into(), id: 500 },
            WriteRequest::InviteToRepository { repo: "acme/board".into(), login: "dave".into(), permission: Permission::Read },
            WriteRequest::CancelRepositoryInvitation { repo: "acme/board".into(), id: 500 },
        ] {
            assert_eq!(fake.write("bob", &request), Err(GhError::NoAccess), "{request:?}");
        }
        let (now, before) = (fake.state(), seed());
        assert_eq!((&now["orgs"], &now["repos"]), (&before["orgs"], &before["repos"]));
        assert_eq!(now["next_invitation"], 501);
    });
}

#[test]
fn a_sign_in_without_the_scope_is_told_apart() {
    let fake = Fake::seeded(|s| s["scopes"] = json!({"alice": "gist, read:org, repo"}));
    with_state(&fake, || {
        assert_eq!(fake.get("alice", "orgs/acme/invitations"), Err(GhError::MissingScope));
        assert_eq!(fake.invite("alice", Invitee::Id(104), None), Err(GhError::MissingScope));
        assert_eq!(fake.write("alice", &WriteRequest::CancelOrganizationInvitation { org: "acme".into(), id: 500 }), Err(GhError::MissingScope));
        // Reading the members needs no more than before.
        assert_eq!(logins(&fake.get("alice", "orgs/acme/members").unwrap()), ["alice", "bob", "carol"]);
        assert_eq!(fake.state()["orgs"], seed()["orgs"]);
    });
    // As a fault of one call, too.
    let fake = Fake::seeded(|s| s["faults"] = json!([{"method": "POST", "path": "orgs/acme/invitations", "phase": "before", "kind": "scope", "times": 1}, {"method": "POST", "path": "orgs/acme/invitations", "phase": "before", "kind": "http403", "times": 1}]));
    with_state(&fake, || {
        assert_eq!(fake.invite("alice", Invitee::Id(104), None), Err(GhError::MissingScope));
        assert_eq!(fake.invite("alice", Invitee::Id(104), None), Err(GhError::NoAccess));
        assert_eq!(fake.invite("alice", Invitee::Id(104), None).unwrap().0, 201);
    });
}

#[test]
fn a_repository_invitation_and_what_a_put_does_to_someone_with_access() {
    let fake = Fake::new();
    with_state(&fake, || {
        let (status, made) = fake.add("alice", "acme/board", "dave", Permission::Triage).unwrap();
        assert_eq!((status, made["permissions"].as_str(), made["invitee"]["login"].as_str()), (201, Some("triage"), Some("dave")));
        assert_eq!(serde_json::from_str::<Value>(fake.writes()[0]["body"].as_str().unwrap()).unwrap(), json!({"permission": "triage"}));
        // A member of the organization is added at once, without an invitation and without a body.
        assert_eq!(fake.add("alice", "acme/board", "carol", Permission::Read).unwrap(), (204, Value::Null));
        assert_eq!(fake.state()["repos"]["acme/board"]["permissions"]["carol"], "read");
        // This is why the app checks first: on someone with access it changes the permission.
        assert_eq!(fake.add("alice", "acme/board", "bob", Permission::Read).unwrap(), (204, Value::Null));
        assert_eq!(fake.state()["repos"]["acme/board"]["permissions"]["bob"], "read");
        assert_eq!(fake.add("alice", "acme/board", "nobody", Permission::Read), Err(GhError::NoAccess));
        assert!(matches!(fake.add("alice", "alice/notes", "alice", Permission::Read), Err(GhError::Refused { .. })));
        let id = made["id"].as_u64().unwrap();
        assert_eq!(fake.write("alice", &WriteRequest::CancelRepositoryInvitation { repo: "acme/board".into(), id }).unwrap(), (204, Value::Null));
        assert_eq!(fake.state()["repos"]["acme/board"]["invitations"], json!([]));
    });
}

#[test]
fn no_answer_before_and_after_the_write_and_the_rate_limit() {
    let fault = |phase: &str, kind: &str| json!({"method": "POST", "path": "orgs/acme/invitations", "phase": phase, "kind": kind, "times": 1});
    let fake = Fake::seeded(|s| s["faults"] = json!([fault("before", "unreachable"), fault("after", "unreachable"), fault("before", "rate_limit")]));
    with_state(&fake, || {
        let count = || fake.state()["orgs"]["acme"]["invitations"].as_array().unwrap().len();
        let first = fake.invite("alice", Invitee::Id(104), None).unwrap_err();
        assert!(first.write_unknown() && count() == 1);
        let second = fake.invite("alice", Invitee::Id(104), None).unwrap_err();
        assert!(second.write_unknown() && count() == 2, "no answer, but it was sent");
        let third = fake.invite("alice", Invitee::Id(104), None).unwrap_err();
        assert!(matches!(third, GhError::RateLimited { .. }) && !third.write_unknown());
        assert_eq!(fake.writes().len(), 3, "nothing repeats a call by itself");
    });
}

#[test]
fn every_other_shape_or_body_is_refused_and_logged() {
    let fake = Fake::new();
    let body = r#"{"invitee_id":104,"role":"direct_member","team_ids":[]}"#;
    let post = |path: &'static str| vec!["api", "--method", "POST", "-i", "-H", ACCEPT, "--input", "-", path];
    let with = |method: &'static str, path: &'static str| vec!["api", "--method", method, "-i", "-H", ACCEPT, "--input", "-", path];
    let bare = |method: &'static str, path: &'static str| vec!["api", "--method", method, "-i", "-H", ACCEPT, path];
    let cases: Vec<(Vec<&str>, &str)> = vec![
        // Members, memberships, collaborators and teams cannot be removed or changed.
        (bare("DELETE", "orgs/acme/members/bob"), ""),
        (bare("DELETE", "orgs/acme/memberships/bob"), ""),
        (bare("DELETE", "repos/acme/board/collaborators/bob"), ""),
        (bare("DELETE", "repos/acme/board"), ""),
        (bare("DELETE", "orgs/acme/invitations"), ""),
        (bare("DELETE", "orgs/acme/invitations/0"), ""),
        (bare("DELETE", "orgs/acme/invitations/x"), ""),
        (bare("DELETE", "orgs/acme/invitations/1/teams"), ""),
        (bare("DELETE", "orgs/acme/outside_collaborators/bob"), ""),
        (bare("DELETE", "orgs/acme/teams/platform/memberships/bob"), ""),
        (with("DELETE", "orgs/acme/invitations/500"), "{}"),
        (with("PUT", "orgs/acme/memberships/bob"), r#"{"role":"admin"}"#),
        (with("PUT", "orgs/acme/outside_collaborators/bob"), "{}"),
        (with("PUT", "orgs/acme/teams/platform/memberships/bob"), "{}"),
        (with("PUT", "repos/acme/board/collaborators/a.b"), r#"{"permission":"pull"}"#),
        (bare("PUT", "repos/acme/board/collaborators/dave"), ""),
        (with("PATCH", "orgs/acme"), "{}"),
        (post("orgs/acme/invitations/500"), body),
        (post("orgs/acme/teams"), "{}"),
        // Bodies: another role, two people, two teams, a field more, a permission above Write.
        (post("orgs/acme/invitations"), r#"{"invitee_id":104,"role":"admin","team_ids":[]}"#),
        (post("orgs/acme/invitations"), r#"{"invitee_id":104,"role":"billing_manager","team_ids":[]}"#),
        (post("orgs/acme/invitations"), r#"{"invitee_id":104,"role":"reinstate","team_ids":[]}"#),
        (post("orgs/acme/invitations"), r#"{"invitee_id":104,"team_ids":[]}"#),
        (post("orgs/acme/invitations"), r#"{"invitee_id":104,"email":"a@b.co","role":"direct_member","team_ids":[]}"#),
        (post("orgs/acme/invitations"), r#"{"invitee_id":0,"role":"direct_member","team_ids":[]}"#),
        (post("orgs/acme/invitations"), r#"{"invitee_id":104,"role":"direct_member","team_ids":[7,8]}"#),
        (post("orgs/acme/invitations"), r#"{"invitee_id":104,"role":"direct_member","team_ids":[],"x":1}"#),
        (post("orgs/acme/invitations"), "not json"),
        (with("PUT", "repos/acme/board/collaborators/dave"), r#"{"permission":"admin"}"#),
        (with("PUT", "repos/acme/board/collaborators/dave"), r#"{"permission":"maintain"}"#),
        (with("PUT", "repos/acme/board/collaborators/dave"), "{}"),
        (with("PUT", "repos/acme/board/collaborators/dave"), r#"{"permission":"pull","role_name":"admin"}"#),
        (vec!["auth", "refresh", "-h", "github.com", "-s", "admin:org"], ""),
        (vec!["auth", "switch", "--user", "bob"], ""),
    ];
    for (args, stdin) in &cases {
        assert_eq!(fake.raw(args, stdin), 2, "{args:?} {stdin}");
    }
    let log = fake.log();
    assert_eq!(log.len(), cases.len());
    assert!(log.iter().all(|c| c["refused"] == true));
    assert_eq!(fake.state(), seed());
    // The same with the allowed shape and body is not refused.
    assert_eq!(fake.raw(&post("orgs/acme/invitations"), body), 0);
    assert_eq!(fake.raw(&bare("DELETE", "orgs/acme/invitations/500"), ""), 0);
    assert_eq!(fake.raw(&with("PUT", "repos/acme/board/collaborators/dave"), r#"{"permission":"pull"}"#), 0);
    // Without the state mode no write is taken at all.
    let mut child = Command::new(fake.gh.program()).args(post("orgs/acme/invitations")).env_remove("FAKE_GH_STATE").env("GH_TOKEN", scenarios::ALICE_TOKEN).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let _ = child.stdin.take().unwrap().write_all(body.as_bytes());
    assert_eq!(child.wait().unwrap().code(), Some(2));
}

#[test]
fn several_processes_share_one_state_file() {
    let fake = Fake::seeded(|s| {
        for n in 0..8 {
            s["users"][format!("u{n}")] = json!({"id": 200 + n});
        }
    });
    with_state(&fake, || {
        let fake = &fake;
        std::thread::scope(|scope| {
            for n in 0..8u64 {
                scope.spawn(move || assert_eq!(fake.add("alice", "acme/board", &format!("u{n}"), Permission::Write).unwrap().0, 201));
            }
        });
        let state = fake.state();
        let mut ids: Vec<u64> = state["repos"]["acme/board"]["invitations"].as_array().unwrap().iter().map(|i| i["id"].as_u64().unwrap()).collect();
        ids.sort();
        assert_eq!(ids, (501..=508).collect::<Vec<_>>());
        assert!(!std::path::Path::new(&fake.file("state.json.lock")).exists());
        let log = fake.log();
        assert!(log.iter().all(|c| c["refused"] == false));
        assert!(!serde_json::to_string(&log).unwrap().contains(scenarios::ALICE_TOKEN));
    });
}
