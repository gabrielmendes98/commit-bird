//! The way of a ticket with two Change repositories, through the real parsers and the real `Gh`
//! against the two fakes: one CLI writes, both drafts are opened, the other CLI reviews, a
//! person posts the comment, and only both merges finish the ticket. Git only sees
//! repositories, remotes and settings of a temp folder; nothing here reaches the network.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use commit_bird_core::workbench::pulls::{self, ChangeRepository, Progress, PullDetails, PullOptions, PullPlace, PullState, StatusStep, parse_diff, pull_text, status_step, ticket_progress, warnings};
use commit_bird_core::workbench::reviews::{self, Review, ReviewDiff, Verdict, parse_review, review_comment, review_files, reviewer_for};
use commit_bird_core::workbench::{Ticket, TicketStatus};
use commit_bird_mock::{cli, gh::scenarios};
use commit_bird_platform::gh::{Cancel, Gh, PullRead, WriteRequest};
use serde_json::{Value, json};

const BRANCH: &str = "ticket-12-repair-the-login";
const NAMES: [&str; 2] = ["api", "web"];

struct World {
    dir: tempfile::TempDir,
    gh: Gh,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let exe = std::env::consts::EXE_SUFFIX;
        for folder in ["gh", "author", "reviewer", "session", "review"] {
            std::fs::create_dir(dir.path().join(folder)).unwrap();
        }
        let program = dir.path().join("gh").join(format!("gh{exe}"));
        std::fs::copy(env!("CARGO_BIN_EXE_commit-bird-fake-gh"), &program).unwrap();
        std::fs::write(dir.path().join("gh").join("fake-gh-scenario.json"), scenarios::standard().to_string()).unwrap();
        for (folder, name, scenario) in [("author", "claude", cli::scenarios::work()), ("reviewer", "codex", cli::scenarios::review_findings())] {
            std::fs::copy(env!("CARGO_BIN_EXE_commit-bird-fake-cli"), dir.path().join(folder).join(format!("{name}{exe}"))).unwrap();
            std::fs::write(dir.path().join(folder).join("fake-cli-scenario.json"), scenario.to_string()).unwrap();
        }
        let world = Self { gh: Gh::new(program), dir };
        let mut repos = json!({});
        for name in NAMES {
            let (original, bare) = (world.path(name), world.path(&format!("{name}.git")));
            std::fs::create_dir(&original).unwrap();
            world.git(world.dir.path(), &["init", "--quiet", "--bare", "-b", "main", bare.to_str().unwrap()]);
            world.git(&original, &["init", "--quiet", "-b", "main"]);
            std::fs::write(original.join("README.md"), "x\n").unwrap();
            world.git(&original, &["add", "."]);
            world.git(&original, &["commit", "--quiet", "-m", "first"]);
            world.git(&original, &["remote", "add", "origin", bare.to_str().unwrap()]);
            world.git(&original, &["push", "--quiet", "origin", "main"]);
            world.git(&original, &["worktree", "add", "--quiet", "-b", BRANCH, world.path("session").join(name).to_str().unwrap()]);
            repos[format!("acme/{name}")] = json!({"private": name == "api", "permissions": {"alice": "write"}, "issues": [], "labels": [], "next_number": 4, "seq": 0, "git": bare.to_string_lossy()});
        }
        std::fs::write(world.path("state.json"), json!({"clock": 0, "faults": [], "hooks": [], "repos": repos}).to_string()).unwrap();
        world
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// git with nothing of the person: its own home and no settings.
    fn git(&self, dir: &Path, args: &[&str]) -> Vec<u8> {
        let out = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .env("HOME", self.dir.path())
            .env("USERPROFILE", self.dir.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.path("no-gitconfig"))
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        out.stdout
    }

    fn line(&self, name: &str, args: &[&str]) -> String {
        String::from_utf8_lossy(&self.git(&self.path("session").join(name), args)).trim().to_string()
    }

    /// Starts one of the fake CLIs in a folder and gives back what it wrote on stdout.
    fn cli(&self, folder: &str, name: &str, cwd: &str, args: &[&str], input: &str) -> String {
        use std::io::Write;
        let program = self.path(folder).join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        let mut child = Command::new(program).args(args).current_dir(self.path(cwd)).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    }

    /// What the app does when it refreshes: the pull request of the branch, its checks and details.
    fn read(&self, name: &str) -> Option<PullDetails> {
        let repo = format!("acme/{name}");
        let get = |read: &PullRead| self.gh.read_pull("alice", read, None, &Cancel::new()).unwrap().json;
        let found = pulls::pulls_of_branch(&get(&PullRead::OfBranch { repo: &repo, branch: BRANCH }), &repo, BRANCH, 1).unwrap().into_iter().next()?;
        let checks = pulls::parse_checks(Some(&get(&PullRead::CheckRuns { repo: &repo, sha: &found.head_sha })), Some(&get(&PullRead::Status { repo: &repo, sha: &found.head_sha })));
        Some(pulls::parse_pull(&get(&PullRead::One { repo: &repo, number: found.number }), &repo, found.number, checks, 1).unwrap())
    }

    fn changes(&self) -> Vec<ChangeRepository> {
        let of = |name: &&str| ChangeRepository { repository: name.to_string(), github: Some(format!("acme/{name}")), branch: BRANCH.into(), no_change: false, pull: self.read(name).map(|d| d.pull) };
        NAMES.iter().map(of).collect()
    }

    /// Somebody merges on GitHub.
    fn merge(&self, name: &str) {
        let mut state: Value = serde_json::from_str(&std::fs::read_to_string(self.path("state.json")).unwrap()).unwrap();
        let pull = &mut state["repos"][format!("acme/{name}")]["pulls"][0];
        (pull["state"], pull["merged_at"]) = (json!("closed"), json!("2026-01-02T00:00:00Z"));
        std::fs::write(self.path("state.json"), state.to_string()).unwrap();
    }
}

fn ticket() -> Ticket {
    serde_json::from_value(json!({
        "id": commit_bird_core::workbench::new_id(), "number": 3, "title": "Repair the login", "description": "Users cannot sign in.", "acceptance": ["Sign in works"],
        "questions": [], "excerpt": "EXCERPT-MARKER", "status": "inProgress", "workspace": "personal", "meetingTitle": "MEETING-TITLE-MARKER", "createdAt": 1, "updatedAt": 1, "revision": 1,
        "remote": {"repository": "acme/board", "number": 12, "syncedRevision": 1}
    }))
    .unwrap()
}

/// One test, because the fake reads the path of its state from the environment of the process.
#[test]
fn a_ticket_goes_from_two_branches_to_done() {
    let world = World::new();
    // SAFETY: this is the only test of the program, and no other thread reads the environment.
    unsafe {
        std::env::set_var("FAKE_GH_STATE", world.path("state.json"));
    }
    let ticket = ticket();

    // Claude Code asks, gets its yes, and commits in both worktrees.
    let said = world.cli("author", "claude", "session", &[], "y\n");
    assert!(said.contains("Tests passed") && said.contains("Done"));
    assert_eq!(ticket_progress(&world.changes()).progress, Progress::Working);

    // A push to the bare repositories, then one draft each.
    for name in NAMES {
        let messages: Vec<String> = world.line(name, &["log", "--format=%B%x00", "main..HEAD"]).split('\0').map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect();
        assert_eq!(messages, ["Repair the sign-in form"]);
        world.git(&world.path("session").join(name), &["push", "--quiet", "origin", BRANCH]);
        // `web` is public and the board is not: it is not named there.
        let place = PullPlace { repository: format!("acme/{name}"), public: Some(name == "web"), board_public: Some(false) };
        let options = PullOptions::suggested(&ticket, &place);
        let text = pull_text(&ticket, &messages, &options);
        assert_eq!((text.body.contains("Refs acme/board#12"), warnings(&ticket, &messages, &place, &options).len()), (name == "api", usize::from(name == "web")));
        assert!(!text.body.contains("MARKER") && !text.body.contains("Users cannot sign in"));
        let request = WriteRequest::CreatePullRequest { repo: place.repository.clone(), title: text.title, body: text.body, head: BRANCH.into(), base: "main".into() };
        assert_eq!(world.gh.write("alice", &request, &Cancel::new()).unwrap().status, 201);
        if name == "api" {
            assert_eq!(ticket_progress(&world.changes()).progress, Progress::Working);
        }
    }
    let progress = ticket_progress(&world.changes());
    assert_eq!((progress.progress, status_step(ticket.status, true, progress.progress)), (Progress::Review, Some(StatusStep::Offer(TicketStatus::Review))));
    assert!(NAMES.iter().all(|name| world.read(name).unwrap().pull.draft));

    // The review is by the other CLI, and it only gets files.
    let reviewer = reviewer_for(Some("claude"), &["claude", "codex"]).unwrap();
    assert_eq!(reviewer, "codex");
    let diffs: Vec<ReviewDiff> = NAMES
        .iter()
        .map(|name| ReviewDiff { repository: name.to_string(), head_sha: world.line(name, &["rev-parse", "HEAD"]), patch: world.git(&world.path("session").join(name), &["diff", "--no-ext-diff", "--no-textconv", "--no-color", "main...HEAD"]) })
        .collect();
    assert_eq!(parse_diff(&diffs[0].patch).paths(), ["login.txt"]);
    let input = review_files(&ticket, &diffs).unwrap();
    for (path, text) in &input.files {
        let file = world.path("review").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let answer = world.cli("reviewer", "codex", "review", &["exec", "--sandbox", "read-only", "--skip-git-repo-check", "Read REVIEW.md and answer."], "");
    let review = Review::new(&ticket.id, reviewer, Some("claude"), &input.scope, parse_review(&answer, &input.scope).unwrap());
    assert_eq!((review.verdict, review.findings.len(), review.findings[0].path.as_str()), (Verdict::NeedsChanges, 1, "login.txt"));
    // The events of `codex exec --json` are not an answer: the text has to be taken out first.
    let envelope = world.cli("reviewer", "codex", "review", &["exec", "--json", "x"], "");
    assert!(parse_review(&envelope, &input.scope).is_err());

    // A person posts it on the first pull request, about the commit that was reviewed.
    let pull = world.read("api").unwrap().pull;
    let comment = review_comment(&review, "api").unwrap();
    let head = review.head_of("api").unwrap().to_string();
    assert_eq!(pull.head_sha, head);
    let request = WriteRequest::ReviewPullRequest { repo: pull.repository.clone(), number: pull.number, commit: head.clone(), body: comment.clone() };
    assert_eq!(world.gh.write("alice", &request, &Cancel::new()).unwrap().status, 200);
    let posted = world.gh.read_pull("alice", &PullRead::Reviews { repo: &pull.repository, number: pull.number }, None, &Cancel::new()).unwrap().json;
    assert!(pulls::already_posted(&pulls::parse_pull_reviews(&posted).unwrap(), &head, &comment));
    let mut store = reviews::ReviewStore::new(world.path("data"));
    store.add(review.clone()).unwrap();
    assert_eq!(store.mark_posted(&review.id, &pull.repository, pull.number).unwrap().posted, [("acme/api".to_string(), pull.number)]);

    // One more commit: the review is about something else now.
    let heads = || -> Vec<(String, String)> { NAMES.iter().map(|name| (name.to_string(), world.line(name, &["rev-parse", "HEAD"]))).collect() };
    assert!(!review.out_of_date(&heads()));
    std::fs::write(world.path("session").join("web").join("login.txt"), "fixed twice\n").unwrap();
    world.git(&world.path("session").join("web"), &["commit", "--quiet", "-am", "Again"]);
    assert!(review.out_of_date(&heads()));

    // The merges. After the first one the ticket is not done.
    world.merge("api");
    let progress = ticket_progress(&world.changes());
    assert_eq!((progress.progress, progress.notes.len()), (Progress::Review, 1));
    world.merge("web");
    let changes = world.changes();
    assert!(changes.iter().all(|c| c.pull.as_ref().unwrap().state == PullState::Merged));
    let progress = ticket_progress(&changes);
    assert_eq!((progress.progress, status_step(TicketStatus::Review, true, progress.progress)), (Progress::Done, Some(StatusStep::Offer(TicketStatus::Done))));

    // All that was ever written to GitHub: two drafts and one comment.
    let log = std::fs::read_to_string(world.path("gh").join("fake-gh-log.jsonl")).unwrap();
    let writes: Vec<Value> = log.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).filter(|c| c["args"][0] == "api" && c["method"] != "GET").collect();
    assert_eq!(writes.iter().map(|c| c["path"].as_str().unwrap()).collect::<Vec<_>>(), ["repos/acme/api/pulls", "repos/acme/web/pulls", "repos/acme/api/pulls/4/reviews"]);
    assert!(!log.contains("\"refused\":true"));
    unsafe {
        std::env::remove_var("FAKE_GH_STATE");
    }
}
