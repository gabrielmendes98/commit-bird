// The marker tells the test that looks for process starts in the app that this is a test file.
#[cfg(test)]
use core::prelude::v1::test;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use commit_bird_core::workbench::reviews::{Finding, Review, Severity, Verdict, reviewer_for};
use commit_bird_core::workbench::sessions::PAIR_ROUNDS;
use commit_bird_core::workbench::{PullRef, PullState, new_id};

use super::pair::*;
use super::terminals::*;
use super::*;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Two or more repositories with a remote, a ticket that changes all of them, and the services
/// on a data folder of their own. Every git runs isolated in here.
struct Lab {
    root: PathBuf,
    w: WorkbenchServices,
    s: WorkbenchState,
    ticket: String,
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn direct_code_uses_the_chosen_folder_without_a_ticket_or_git() {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("Design files");
    std::fs::create_dir(&folder).unwrap();
    let mut w = WorkbenchServices::new(temp.path().join("data"));
    let mut state = WorkbenchState::default();
    let env = Env::new();
    w.perform(&mut state, &env, &WorkbenchAction::CreateFrom { owner: Workspace::personal(), source: ProjectSource::Local(folder.clone()) }).unwrap();
    let p = state.projects[0].clone();
    let repo = &p.repositories[0].id;
    assert!(w.choose_project(&mut state, &p.id, &new_id()).is_err());
    w.choose_project(&mut state, &p.id, repo).unwrap();
    let id = state.code.direct.clone().unwrap();
    assert_eq!(w.terminal_folder(&state.code, &id).unwrap().0, folder);
    assert!(state.code.ticket.is_none() && state.code.current().is_none() && state.code.setup.is_none());
    assert!(state.all_tickets.is_empty() && state.code.sessions.is_empty());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    w.perform(&mut state, &env, &WorkbenchAction::CreateFrom { owner: Workspace::personal(), source: ProjectSource::Github("acme/Remote".into()) }).unwrap();
    let remote = state.projects.iter().find(|x| x.id != p.id).unwrap().clone();
    assert!(w.choose_project(&mut state, &remote.id, &remote.repositories[0].id).is_err());
    assert!(w.choose_project(&mut state, &remote.id, repo).is_err());
    state.code.tabs.push(Tab {
        id: "tab".into(), session: id.clone(), name: "Codex".into(), title: "Codex".into(),
        kind: TabKind::Cli(CliKind::Codex), starting: false, running: true, program: true,
        exit: None, started_at: 1, bell: false,
    });
    assert!(w.perform(&mut state, &env, &WorkbenchAction::RemoveProject(p.id.clone())).is_err());
    w.choose_project(&mut state, &p.id, repo).unwrap();
    assert_eq!(state.code.active.as_deref(), Some("tab"));
    state.code.remove_tab("tab");
    w.perform(&mut state, &env, &WorkbenchAction::RemoveProject(p.id.clone())).unwrap();
    assert!(w.terminal_folder(&state.code, &id).is_err());
    assert!(state.code.direct.is_none() && folder.is_dir());
}

fn programs() -> Programs {
    Programs {
        clis: vec![CliInfo { kind: CliKind::Claude, path: Some("claude.exe".into()) }, CliInfo { kind: CliKind::Codex, path: Some("codex.exe".into()) }],
        shells: vec![ShellInfo { id: "powershell".into(), name: "Windows PowerShell".into() }, ShellInfo { id: "cmd".into(), name: "Command Prompt".into() }],
    }
}

fn run_git(root: &Path, home: &Path, folder: &Path, args: &[&str]) -> String {
    assert!(folder.starts_with(root), "a test left its folder: {folder:?}");
    let mut process = std::process::Command::new(Git::find().expect("these tests need git"));
    for (name, _) in std::env::vars_os().filter(|(name, _)| name.to_string_lossy().to_uppercase().starts_with("GIT_")) {
        process.env_remove(name);
    }
    let output = process
        .args(args)
        .current_dir(folder)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("XDG_CONFIG_HOME", home)
        .env("GIT_CONFIG_GLOBAL", home.join("gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CEILING_DIRECTORIES", root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "git {args:?}: {text}");
    text.trim_end().to_string()
}

impl Lab {
    fn new(names: &[&str]) -> Self {
        // A space and an accent in every path.
        let root = std::env::temp_dir().join(format!("code lab \u{e9} {}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("gitconfig"), "[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n[core]\n\tautocrlf = false\n").unwrap();
        let mut lab = Self { w: WorkbenchServices::new(data), s: WorkbenchState::default(), ticket: String::new(), root };
        lab.w.code.find = programs;
        lab.w.perform(&mut lab.s, &Env::new(), &WorkbenchAction::AddWorkspace { kind: WorkspaceKind::Organization, login: "acme".into(), account: "octo".into() }).unwrap();
        let mut project = Project::new("Checkout");
        project.workspace = lab.s.workspaces.iter().find(|w| w.name == "acme").unwrap().id.clone();
        for name in names {
            let mut repository = Repository::new(name);
            repository.path = Some(lab.clone_of(name));
            project.repositories.push(repository);
        }
        let project = lab.w.projects.save_in(project, &lab.w.workspaces).unwrap();
        lab.ticket = lab.add_ticket(&project, "Fix the date filter");
        lab.w.tickets.approve(&lab.ticket.clone()).unwrap();
        lab.w.publish(&mut lab.s);
        lab
    }

    fn add_ticket(&mut self, project: &Project, title: &str) -> String {
        let draft = DraftTicket { title: title.into(), excerpt: "We fix it today.".into(), repository_ids: project.repositories.iter().map(|r| r.id.clone()).collect(), ..Default::default() };
        let meeting = MeetingRef { id: new_id(), title: "Weekly product sync".into() };
        self.w.tickets.add_drafts_in(&meeting, Some(&project.id), &project.workspace, &[draft]).unwrap()[0].id.clone()
    }

    fn git(&self, folder: &Path, args: &[&str]) -> String {
        run_git(&self.root, &self.root.join("data"), folder, args)
    }

    fn commit(&self, folder: &Path, file: &str, text: &str) {
        std::fs::write(folder.join(file), text).unwrap();
        self.git(folder, &["add", "--", file]);
        self.git(folder, &["commit", "-q", "-m", "Change"]);
    }

    fn clone_of(&self, name: &str) -> PathBuf {
        let (seed, remote, path) = (self.root.join("seeds").join(name), self.root.join("remotes").join(format!("{name}.git")), self.root.join("code").join(name));
        std::fs::create_dir_all(&seed).unwrap();
        std::fs::create_dir_all(self.root.join("code")).unwrap();
        self.git(&seed, &["init", "-q", "-b", "main"]);
        self.commit(&seed, "a.txt", "one\n");
        self.git(&self.root, &["clone", "-q", "--bare", seed.to_str().unwrap(), remote.to_str().unwrap()]);
        self.git(&self.root, &["clone", "-q", remote.to_str().unwrap(), path.to_str().unwrap()]);
        path
    }

    /// A shell script that git runs after every checkout of this repository.
    fn after_checkout(&self, name: &str, script: &str) {
        let hook = self.root.join("code").join(name).join(".git").join("hooks").join("post-checkout");
        std::fs::write(&hook, format!("#!/bin/sh\n{script}\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(hook, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
    }

    /// The ticket on the page with its checked plan.
    fn choose(&mut self) {
        let job = self.w.begin_choose(&mut self.s, &self.ticket.clone()).unwrap().expect("a check");
        let checked = job.run();
        assert!(self.w.finish_check(&mut self.s, checked));
    }

    fn start(&mut self) -> StartDone {
        let job = self.w.begin_start(&mut self.s).unwrap();
        let result = job.run();
        self.w.finish_start(&mut self.s, &self.ticket.clone(), result)
    }

    /// The session after everything went well.
    fn started(names: &[&str]) -> (Self, CodeSession) {
        let mut lab = Self::new(names);
        lab.choose();
        let session = lab.start().session.expect("a session");
        (lab, session)
    }

    fn setup(&self) -> &Setup {
        self.s.code.setup.as_ref().expect("a setup")
    }

    fn status(&self) -> TicketStatus {
        ticket_in(&self.s, &self.ticket).unwrap().status
    }

    /// Makes the ticket a shared one of a workspace whose account is `octo`.
    fn share(&mut self, owner: Option<&str>) {
        self.w.tickets.link(&self.ticket.clone(), "acme/board", 7, "2026-01-01T00:00:01Z", owner.map(str::to_string)).unwrap();
        self.w.publish(&mut self.s);
    }

    fn read(&mut self, session: &str) {
        let job = self.w.begin_read(&mut self.s, session).unwrap().expect("a read");
        let result = job.run();
        assert!(!self.w.finish_read(&mut self.s, session, result));
    }

    fn ask_close(&mut self, session: &str) {
        let job = self.w.begin_ask_close(&mut self.s, session).unwrap();
        let result = job.run();
        assert_eq!(self.w.finish_ask_close(&mut self.s, session, result), None);
    }
}

#[test]
fn ticket_session_rename_is_local_persistent_and_reversible() {
    let (mut lab, session) = Lab::started(&["api"]);
    let original = lab.w.tickets.get(&lab.ticket).unwrap();
    let ticket_file = session.folder.join("TICKET.md");
    let before = std::fs::read(&ticket_file).unwrap();
    let id = &session.id;
    assert_eq!(session.label(&original), format!("#{} {}", original.number, original.title));
    lab.w.rename_ticket_session(&mut lab.s, id, "  Release QA  ").unwrap();
    lab.w.sessions.load().unwrap();
    let renamed = lab.w.sessions.get(id).unwrap();
    assert_eq!(renamed.label(&original), format!("#{} Release QA", original.number));
    assert_eq!(renamed.folder, session.folder);
    assert_eq!(renamed.worktrees, session.worktrees);
    assert_eq!(lab.w.tickets.get(&lab.ticket).unwrap(), original);
    assert_eq!(std::fs::read(&ticket_file).unwrap(), before);
    for invalid in ["two\nlines", &"a".repeat(61)] {
        assert!(lab.w.rename_ticket_session(&mut lab.s, id, invalid).is_err());
    }
    let owner = std::mem::take(&mut lab.s.active_workspace);
    assert!(lab.w.rename_ticket_session(&mut lab.s, id, "Wrong owner").is_err());
    lab.s.active_workspace = owner;
    assert_eq!(lab.w.sessions.get(id).unwrap().display_name.as_deref(), Some("Release QA"));
    lab.w.rename_ticket_session(&mut lab.s, id, "").unwrap();
    assert_eq!(lab.w.sessions.get(id).unwrap().display_name, None);
}

// ---------- the plan ----------

#[test]
fn choosing_a_ticket_shows_its_plan_and_makes_nothing() {
    let mut lab = Lab::new(&["api", "web"]);
    let job = lab.w.begin_choose(&mut lab.s, &lab.ticket.clone()).unwrap().unwrap();
    assert_eq!((lab.setup().phase, lab.setup().can_start()), (Phase::Checking, false));
    assert!(lab.w.begin_start(&mut lab.s).is_err_and(|e| e.contains("still being looked at")));
    let checked = job.run();
    assert!(lab.w.finish_check(&mut lab.s, checked));
    let setup = lab.setup();
    assert_eq!((setup.phase, setup.can_start(), setup.problems.len()), (Phase::Ready, true, 0));
    assert_eq!((setup.shell.as_deref(), setup.cli, setup.include_excerpt), (Some("powershell"), Some(CliKind::Claude), false));
    let plan = setup.plan.as_ref().unwrap();
    assert_eq!(plan.trees.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["api", "web"]);
    assert!(!plan.folder.exists() && lab.s.code.sessions.is_empty());
    assert_eq!(lab.status(), TicketStatus::Todo);
    assert_eq!(lab.git(&lab.root.join("code").join("api"), &["branch", "--list"]), "* main", "not even a branch");
}

#[test]
fn every_problem_has_its_fix_and_goes_away_with_it() {
    let mut lab = Lab::new(&["api"]);
    let mut project = lab.s.projects[0].clone();
    for (name, github) in [("web", Some("acme/web")), ("web", Some("acme/web-2")), ("tools", None)] {
        project.repositories.push(Repository { github: github.map(str::to_string), ..Repository::new(name) });
    }
    let project = lab.w.projects.save_in(project, &lab.w.workspaces).unwrap();
    lab.ticket = lab.add_ticket(&project, "Other work");
    lab.w.publish(&mut lab.s);
    lab.choose();
    let setup = lab.setup();
    assert_eq!((setup.phase, setup.can_start()), (Phase::Failed, false));
    let fixes: Vec<Fix> = setup.problems.iter().map(|p| p.fix.clone()).collect();
    let folder = |at: usize| Fix::ChooseFolder { project: project.id.clone(), repository: project.repositories[at].id.clone() };
    // Two repositories with one name: each problem has its own. One without an address has none.
    for fix in [Fix::ApproveTicket, folder(1), folder(2), Fix::None] {
        assert_eq!(fixes.iter().filter(|f| **f == fix).count(), 1, "{fix:?} in {:?}", setup.problems);
    }
    assert!(lab.w.begin_start(&mut lab.s).is_err_and(|e| e == "Fix what is missing first, then check again."));

    assert!(!lab.w.plan_is_old(&lab.s));
    lab.w.tickets.approve(&lab.ticket.clone()).unwrap();
    assert!(lab.w.plan_is_old(&lab.s), "the page checks again by itself");
    lab.choose();
    assert!(!lab.setup().problems.iter().any(|p| p.fix == Fix::ApproveTicket));

    // Without a project and repositories the ticket has to say them.
    let none = with_fixes(&[Problem::NoProject, Problem::NoChangeRepository, Problem::UnknownRepository, Problem::SameFolder { first: "api".into(), second: "web".into() }], &lab.w.tickets.get(&lab.ticket).unwrap(), None);
    assert_eq!(none.iter().map(|p| p.fix.clone()).collect::<Vec<_>>(), [Fix::AddRepository, Fix::AddRepository, Fix::AddRepository, Fix::None]);
}

#[test]
fn the_choices_of_the_setup_stay_and_an_older_check_is_dropped() {
    let mut lab = Lab::new(&["api"]);
    lab.w.settings.shell = Some("cmd".into());
    lab.w.settings.code_cli = Some("codex".into());
    let first = lab.w.begin_choose(&mut lab.s, &lab.ticket.clone()).unwrap().unwrap();
    let second = lab.w.begin_check(&mut lab.s).unwrap();
    let (first, second) = (first.run(), second.run());
    assert!(first.cancelled, "the newer check stopped it");
    assert!(!lab.w.finish_check(&mut lab.s, first));
    assert_eq!(lab.setup().phase, Phase::Checking);
    assert!(lab.w.finish_check(&mut lab.s, second));
    assert_eq!((lab.setup().shell.as_deref(), lab.setup().cli), (Some("cmd"), Some(CliKind::Codex)), "the settings are the defaults");
    let setup = lab.s.code.setup.as_mut().unwrap();
    (setup.shell, setup.cli, setup.include_excerpt) = (Some("powershell".into()), Some(CliKind::Claude), true);
    lab.choose();
    assert_eq!((lab.setup().shell.as_deref(), lab.setup().cli, lab.setup().include_excerpt), (Some("powershell"), Some(CliKind::Claude), true));
    // What is not installed is not chosen.
    let none = Programs { clis: vec![CliInfo { kind: CliKind::Claude, path: None }], shells: Vec::new() };
    assert_eq!((pick_cli(Some(CliKind::Claude), &none.clis), pick_shell(Some("cmd"), &none.shells)), (None, None));
    assert_eq!(pick_shell(Some("fish"), &programs().shells).as_deref(), Some("powershell"));
    let info = |kind, there: bool| CliInfo { kind, path: there.then(|| "x.exe".into()) };
    let (claude, codex) = (CliKind::Claude, CliKind::Codex);
    let pick = |wanted, claude_there, codex_there| pick_cli(wanted, &[info(claude, claude_there), info(codex, codex_there)]);
    // Only Codex, only Claude, both, neither. A wish is kept or not met, and never swapped.
    assert_eq!([pick(None, false, true), pick(None, true, false), pick(None, true, true), pick(None, false, false)], [Some(codex), Some(claude), Some(claude), None]);
    assert_eq!([pick(Some(codex), false, true), pick(Some(codex), true, false), pick(Some(codex), true, true), pick(Some(codex), false, false)], [Some(codex), None, Some(codex), None]);
    assert_eq!([pick(Some(claude), false, true), pick(Some(claude), true, true)], [None, Some(claude)]);
}

#[test]
fn a_chosen_tool_that_is_not_there_is_named_and_not_replaced() {
    let mut lab = Lab::new(&["api"]);
    lab.w.settings.code_cli = Some("codex".into());
    let with = |codex: bool| Programs { clis: vec![CliInfo { kind: CliKind::Claude, path: Some("claude.exe".into()) }, CliInfo { kind: CliKind::Codex, path: codex.then(|| "codex.exe".into()) }], shells: programs().shells };
    let check = |lab: &mut Lab, programs: Programs| {
        let run = lab.w.code.checks;
        lab.s.code.setup.as_mut().unwrap().phase = Phase::Checking;
        assert!(lab.w.finish_check(&mut lab.s, Checked { run, plan: Err(Vec::new()), programs, cancelled: true }));
        (lab.setup().cli, lab.setup().cli_missing)
    };
    lab.choose();
    assert_eq!(check(&mut lab, with(false)), (None, Some(CliKind::Codex)));
    // "Check again" after it was installed, without a new start of the app.
    assert_eq!(check(&mut lab, with(true)), (Some(CliKind::Codex), None));
}

#[test]
fn a_ticket_that_changed_is_checked_again_before_it_starts() {
    let mut lab = Lab::new(&["api"]);
    lab.choose();
    lab.w.tickets.edit(&lab.ticket.clone(), TicketEdit { title: Some("Something else".into()), ..Default::default() }).unwrap();
    assert!(lab.w.begin_start(&mut lab.s).is_err_and(|e| e == TICKET_CHANGED));
    assert!(!lab.w.session_locked(&lab.ticket));
    // Deleted: the page is empty.
    lab.w.tickets.delete(&lab.ticket.clone()).unwrap();
    assert!(lab.w.begin_check(&mut lab.s).is_err_and(|e| e == TICKET_GONE));
    lab.w.publish(&mut lab.s);
    assert!(lab.s.code.setup.is_none() && lab.s.code.ticket.is_none());
}

// ---------- the start ----------

#[test]
fn a_start_makes_the_session_and_then_the_ticket_may_move() {
    let mut lab = Lab::new(&["api", "web"]);
    lab.choose();
    let setup = lab.s.code.setup.as_mut().unwrap();
    (setup.shell, setup.include_excerpt) = (Some("cmd".into()), true);
    let ticket = lab.ticket.clone();
    assert_eq!(move_step(&mut lab.s, &ticket, false), MoveStep::Nothing, "never without a session");
    let job = lab.w.begin_start(&mut lab.s).unwrap();
    assert_eq!(lab.setup().phase, Phase::Creating);
    assert!(lab.w.session_locked(&ticket));
    let result = job.run();
    assert_eq!(move_step(&mut lab.s, &ticket, false), MoveStep::Nothing, "not before it is written down either");
    let done = lab.w.finish_start(&mut lab.s, &ticket, result);
    let session = done.session.unwrap();
    assert_eq!((done.message.text.as_str(), done.message.error, done.cli), ("The folders of ticket 1 are ready.", false, Some(CliKind::Claude)));
    assert!(lab.s.code.setup.is_none() && !lab.w.session_locked(&ticket));
    assert_eq!(lab.s.code.current().map(|s| (s.id.clone(), s.shell.clone(), s.worktrees.len())), Some((session.id.clone(), Some("cmd".into()), 2)));
    assert!(std::fs::read_to_string(session.folder.join("TICKET.md")).unwrap().contains("We fix it today."));
    assert_eq!(lab.status(), TicketStatus::Todo);
    assert_eq!(move_step(&mut lab.s, &ticket, false), MoveStep::Go);
    lab.w.perform(&mut lab.s, &Env::new(), &WorkbenchAction::MoveTicket { id: ticket.clone(), status: TicketStatus::InProgress }).unwrap();
    assert_eq!((lab.status(), settle_move(&mut lab.s, &ticket, "")), (TicketStatus::InProgress, None));
    assert_eq!(move_step(&mut lab.s, &ticket, false), MoveStep::Nothing, "once");
    // The ticket opens its session from now on.
    assert!(lab.w.begin_choose(&mut lab.s, &ticket).unwrap().is_none() && lab.s.code.setup.is_none());
}

#[test]
fn two_starts_at_once_give_one_session() {
    let mut lab = Lab::new(&["api"]);
    lab.choose();
    let first = lab.w.begin_start(&mut lab.s).unwrap();
    assert!(lab.w.begin_start(&mut lab.s).is_err_and(|e| e == LOCKED), "a second press");
    assert!(lab.w.begin_check(&mut lab.s).is_err_and(|e| e == LOCKED));
    // Another window of the app on the same data folder, at the same moment.
    let second = StartJob { plan: first.plan.clone(), store: SessionStore::new(lab.root.join("data")), place: first.place.clone(), cancel: Cancel::new() };
    let other = std::thread::spawn(move || second.run());
    let (mine, theirs) = (first.run(), other.join().unwrap());
    let made = [&mine, &theirs].iter().filter(|r| matches!(r, Ok(Started::New(_)))).count();
    assert_eq!(made, 1, "{mine:?} {theirs:?}");
    for result in [&mine, &theirs] {
        if let Err(error) = result {
            assert_eq!((error.message.as_str(), error.left.len()), ("This ticket is being started or closed already.", 0));
        }
    }
    lab.w.finish_start(&mut lab.s, &lab.ticket.clone(), mine);
    assert_eq!(lab.s.code.sessions.len(), 1);
}

#[test]
fn a_session_that_is_there_already_is_opened() {
    let mut lab = Lab::new(&["api"]);
    lab.choose();
    // The plan of another window that was open before the session was made.
    let plan = (**lab.setup().plan.as_ref().unwrap()).clone();
    let session = lab.start().session.unwrap();
    let job = StartJob { plan, store: SessionStore::new(lab.root.join("data")), place: lab.w.place(), cancel: Cancel::new() };
    let result = job.run();
    let done = lab.w.finish_start(&mut lab.s, &lab.ticket.clone(), result);
    assert_eq!(done.message.text, "This ticket had a code session already, so nothing was made. It is open now.");
    assert_eq!((done.session.map(|s| s.id), lab.s.code.sessions.len()), (Some(session.id), 1));
}

#[test]
fn a_cancelled_start_leaves_nothing_and_can_start_again() {
    let mut lab = Lab::new(&["api", "web"]);
    lab.choose();
    let folder = lab.setup().plan.as_ref().unwrap().folder.clone();
    let job = lab.w.begin_start(&mut lab.s).unwrap();
    lab.w.cancel_start(&mut lab.s);
    assert!(lab.setup().cancelling);
    let result = job.run();
    let done = lab.w.finish_start(&mut lab.s, &lab.ticket.clone(), result);
    assert_eq!((done.message.clone(), done.session), (Message::info("The start was cancelled."), None));
    let setup = lab.setup();
    assert_eq!((setup.phase, setup.error.as_deref(), setup.left.len(), setup.cancelling), (Phase::Failed, Some("The start was cancelled."), 0, false));
    assert!(setup.can_start() && !folder.exists());
    let ticket = lab.ticket.clone();
    assert_eq!((move_step(&mut lab.s, &ticket, false), lab.status()), (MoveStep::Nothing, TicketStatus::Todo));
    assert!(lab.start().session.is_some(), "the same plan works again");
}

#[test]
fn a_cancel_in_the_middle_stops_after_the_repository_it_is_at() {
    let mut lab = Lab::new(&["api", "web"]);
    // The first checkout takes a moment, so that the cancel comes while it runs.
    let mark = lab.root.join("in the middle");
    lab.after_checkout("api", &format!("echo x > \"{}\"; sleep 1", mark.display().to_string().replace('\\', "/")));
    lab.choose();
    let folder = lab.setup().plan.as_ref().unwrap().folder.clone();
    let job = lab.w.begin_start(&mut lab.s).unwrap();
    let running = std::thread::spawn(move || job.run());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !mark.exists() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    lab.w.cancel_start(&mut lab.s);
    let done = lab.w.finish_start(&mut lab.s, &lab.ticket.clone(), running.join().unwrap());
    assert!(done.session.is_none() && !done.message.error, "{:?}", done.message);
    assert!(!folder.exists() && lab.setup().left.is_empty() && lab.s.code.sessions.is_empty());
}

#[test]
fn a_failure_in_the_second_repository_names_what_is_left() {
    let mut lab = Lab::new(&["api", "web"]);
    // A hook of the first repository leaves a file, so its folder is not taken away again.
    lab.after_checkout("api", "echo made > generated.txt");
    lab.choose();
    let setup = lab.s.code.setup.as_mut().unwrap();
    let mut plan = (**setup.plan.as_ref().unwrap()).clone();
    plan.trees[1].base.as_mut().unwrap().commit = "0".repeat(40);
    let (folder, kept) = (plan.folder.clone(), plan.trees[0].path.clone());
    setup.plan = Some(Arc::new(plan));
    let done = lab.start();
    assert!(done.session.is_none() && done.message.error);
    let setup = lab.setup();
    assert_eq!((setup.phase, setup.left.as_slice()), (Phase::Failed, std::slice::from_ref(&kept)));
    let error = setup.error.as_deref().unwrap();
    assert!(error.starts_with("web could not be prepared. ") && error.ends_with(&format!("The folder {} is still there.", kept.display())), "{error}");
    assert_eq!(done.message.text, error, "the page and the message say the same");
    let ticket = lab.ticket.clone();
    assert_eq!((move_step(&mut lab.s, &ticket, false), lab.status(), lab.s.code.sessions.len()), (MoveStep::Nothing, TicketStatus::Todo, 0));
    // The next start says what is in the way instead of writing over it.
    let again = lab.start();
    assert!(again.message.error && again.message.text.contains(&folder.display().to_string()), "{:?}", again.message);
    assert!(kept.join("generated.txt").exists());
}

#[test]
fn another_ticket_waits_for_the_folders_that_are_being_made() {
    let mut lab = Lab::new(&["api"]);
    let other = lab.add_ticket(&lab.s.projects[0].clone(), "Another one");
    lab.w.tickets.approve(&other).unwrap();
    lab.w.publish(&mut lab.s);
    lab.choose();
    let job = lab.w.begin_start(&mut lab.s).unwrap();
    assert!(lab.w.begin_choose(&mut lab.s, &other).is_err_and(|e| e == "The folders of ticket 1 are being made. Start ticket 2 after that, or cancel it."));
    assert_eq!(lab.s.code.ticket.as_ref(), Some(&lab.ticket), "the page stays");
    lab.w.publish(&mut lab.s);
    assert_eq!(lab.setup().phase, Phase::Creating, "a change of other data does not lose it");
    let result = job.run();
    assert!(lab.w.finish_start(&mut lab.s, &lab.ticket.clone(), result).session.is_some());
    assert!(lab.w.begin_choose(&mut lab.s, &other).unwrap().is_some());
}

// ---------- the move of a shared ticket ----------

#[test]
fn a_shared_ticket_moves_after_the_github_call_that_runs() {
    let (mut lab, _) = Lab::started(&["api"]);
    lab.share(None);
    let ticket = lab.ticket.clone();
    lab.s.github.work = Some(Work::Board);
    assert_eq!(move_step(&mut lab.s, &ticket, false), MoveStep::Wait);
    assert_eq!((lab.s.code.moves.get(&ticket), waiting_move(&lab.s)), (Some(&TicketMove::Waiting), Some(ticket.clone())));
    lab.w.publish(&mut lab.s);
    assert_eq!(waiting_move(&lab.s), Some(ticket.clone()), "reading the board does not forget it");
    lab.s.github.work = None;
    assert_eq!(move_step(&mut lab.s, &ticket, false), MoveStep::Go);
    lab.s.code.moves.insert(ticket.clone(), TicketMove::Running);
    assert_eq!((running_move(&lab.s), waiting_move(&lab.s)), (Some(ticket.clone()), None));
    lab.w.tickets.after_move(&ticket, TicketStatus::InProgress, "2026-01-01T00:00:02Z", Some("Octo".into())).unwrap();
    lab.w.publish(&mut lab.s);
    assert!(lab.s.code.moves.is_empty() && settle_move(&mut lab.s, &ticket, "").is_none());
}

#[test]
fn a_move_that_fails_leaves_the_session_open_and_can_be_tried_again() {
    let (mut lab, session) = Lab::started(&["api"]);
    lab.share(None);
    let ticket = lab.ticket.clone();
    let message = settle_move(&mut lab.s, &ticket, "GitHub could not be reached.").unwrap();
    assert_eq!(message.text, "The code session of ticket 1 is open, but the ticket did not move. GitHub has the old state. GitHub could not be reached.");
    assert!(message.error && message.link == Some(Page::Code));
    assert_eq!(lab.s.code.moves.get(&ticket), Some(&TicketMove::Failed("GitHub could not be reached.".into())));
    assert!(lab.s.code.session(&session.id).is_some() && session.folder.exists());
    assert_eq!(move_step(&mut lab.s, &ticket, false), MoveStep::Go, "the button tries again");
    // No answer: nobody knows what GitHub has, so it is not said.
    let unknown = settle_move(&mut lab.s, &ticket, "The move got no answer, so it may have reached GitHub. Refresh to see.").unwrap();
    assert!(!unknown.text.contains("old state"), "{}", unknown.text);
    // Closing the session ends the story of its move.
    let mut closed = session.clone();
    closed.closed = true;
    lab.s.code.sessions = Arc::new(vec![closed]);
    prune(&mut lab.s);
    assert!(lab.s.code.moves.is_empty());
}

#[test]
fn a_ticket_that_someone_else_took_is_not_moved_over_them() {
    let (mut lab, session) = Lab::started(&["api"]);
    lab.share(Some("anna"));
    let ticket = lab.ticket.clone();
    lab.w.tickets.after_move(&ticket, TicketStatus::InProgress, "2026-01-01T00:00:02Z", Some("anna".into())).unwrap();
    lab.w.publish(&mut lab.s);
    assert_eq!(move_step(&mut lab.s, &ticket, false), MoveStep::Nothing);
    assert_eq!(lab.s.code.moves.get(&ticket), Some(&TicketMove::Failed("anna has this ticket now. Use Take over to start it anyway.".into())));
    assert_eq!(lab.s.shared.assigned_to.get(&ticket).map(String::as_str), Some("anna"), "the card offers Take over");
    assert!(lab.s.code.session(&session.id).is_some());
}

#[test]
fn a_move_that_waits_when_meeting_focus_starts_is_offered_again() {
    let (mut lab, _) = Lab::started(&["api"]);
    lab.share(None);
    let ticket = lab.ticket.clone();
    lab.s.github.work = Some(Work::Board);
    move_step(&mut lab.s, &ticket, false);
    let said = focus_started(&mut lab.s, Some(&mut lab.w));
    assert_eq!(said.len(), 1);
    assert!(said[0].text.ends_with("GitHub has the old state. Meeting focus started before the ticket could move."), "{}", said[0].text);
    assert_eq!(lab.s.code.moves.get(&ticket), Some(&TicketMove::Failed(MOVE_STOPPED.into())));
    assert_eq!(waiting_move(&lab.s), None, "no write follows by itself after the meeting");
}

// ---------- the work ----------

#[test]
fn the_work_of_every_repository_is_read_with_lines_and_open_files() {
    let (mut lab, session) = Lab::started(&["api", "web"]);
    let api = session.worktrees[0].path.clone();
    lab.commit(&api, "b.txt", "one\ntwo\n");
    std::fs::write(api.join("a.txt"), "other\n").unwrap();
    std::fs::write(api.join("new.txt"), "new\n").unwrap();
    lab.read(&session.id);
    let read = lab.s.code.work.get(&session.id).unwrap().clone();
    assert!(!read.loading && read.error.is_none() && read.at > 0);
    assert_eq!((read.trees[0].ahead, read.trees[0].branch.as_str()), (1, session.worktrees[0].branch.as_str()));
    assert_eq!(read.trees[0].files, [WorkFile { path: "b.txt".into(), added: Some(2), removed: Some(0) }]);
    assert_eq!(read.trees[0].open_files, ["a.txt", "new.txt"]);
    assert_eq!((read.trees[1].ahead, read.trees[1].files.len(), read.trees[1].open_files.len()), (0, 0, 0));

    let web = session.worktrees[1].repository_id.clone();
    lab.w.set_no_change(&mut lab.s, &session.id, &web, true).unwrap();
    assert!(lab.s.code.work[&session.id].trees[1].no_change && lab.s.code.session(&session.id).unwrap().worktrees[1].no_change);
    assert!(SessionStore::new(lab.root.join("data")).get(&session.id).is_err(), "a store that did not load");
    lab.read(&session.id);
    assert!(lab.s.code.work[&session.id].trees[1].no_change);

    // A folder that is gone says so, and the other one is still read.
    std::fs::rename(&session.worktrees[1].path, lab.root.join("moved away")).unwrap();
    lab.read(&session.id);
    let trees = &lab.s.code.work[&session.id].trees;
    assert!(trees[0].error.is_none() && trees[1].error.as_deref().is_some_and(|e| e.ends_with("is not there any more.")), "{trees:?}");
}

#[test]
fn a_read_that_is_asked_for_during_a_read_runs_once_after_it() {
    let (mut lab, session) = Lab::started(&["api"]);
    let job = lab.w.begin_read(&mut lab.s, &session.id).unwrap().unwrap();
    assert!(lab.s.code.work[&session.id].loading);
    for _ in 0..3 {
        assert!(lab.w.begin_read(&mut lab.s, &session.id).unwrap().is_none());
    }
    let result = job.run();
    assert!(lab.w.finish_read(&mut lab.s, &session.id, result), "once more");
    lab.read(&session.id);
    // Meeting focus stops it and keeps what was read before.
    let before = lab.s.code.work[&session.id].trees.clone();
    let job = lab.w.begin_read(&mut lab.s, &session.id).unwrap().unwrap();
    focus_started(&mut lab.s, Some(&mut lab.w));
    let result = job.run();
    assert!(result.is_none());
    assert!(!lab.w.finish_read(&mut lab.s, &session.id, result));
    assert_eq!((lab.s.code.work[&session.id].loading, &lab.s.code.work[&session.id].trees), (false, &before));
}

#[test]
fn both_clis_in_a_session_leave_no_reviewer() {
    let (mut lab, session) = Lab::started(&["api"]);
    let author = |lab: &Lab| lab.s.code.session(&session.id).unwrap().author_cli.clone();
    let installed = programs().clis.iter().map(|c| c.kind.id()).collect::<Vec<_>>();
    lab.w.remember_author(&mut lab.s, &session.id, CliKind::Claude).unwrap();
    lab.w.remember_author(&mut lab.s, &session.id, CliKind::Claude).unwrap();
    assert_eq!(author(&lab).as_deref(), Some("Claude Code"));
    assert_eq!(reviewer_for(author(&lab).as_deref(), &installed), Ok("codex"));
    lab.w.remember_author(&mut lab.s, &session.id, CliKind::Codex).unwrap();
    assert_eq!(author(&lab).as_deref(), Some("Claude Code, Codex"));
    assert!(reviewer_for(author(&lab).as_deref(), &installed).is_err_and(|e| e == "Claude Code and Codex worked on this code, so none of them can review it."));
}

// ---------- pair programming ----------

/// A review by Codex of what is committed now.
fn review_of(lab: &Lab, session: &CodeSession, verdict: Verdict, findings: usize) -> Review {
    let tree = &session.worktrees[0];
    let finding = Finding { repository: tree.name.clone(), path: "a.txt".into(), line: Some(1), severity: Severity::High, title: "No test".into(), detail: String::new() };
    Review {
        id: new_id(),
        ticket_id: session.ticket_id.clone(),
        reviewer: "codex".into(),
        author: Some("Claude Code".into()),
        heads: vec![(tree.name.clone(), lab.git(&tree.path, &["rev-parse", "HEAD"]))],
        verdict,
        summary: String::new(),
        findings: vec![finding; findings],
        created_at: 1,
        posted: Vec::new(),
    }
}

#[test]
fn the_findings_go_round_and_the_person_decides_after_three_rounds() {
    let (mut lab, session) = Lab::started(&["api"]);
    let folder = session.worktrees[0].path.clone();
    let mut at = 0;
    let mut keep = |lab: &mut Lab, review: &Review| {
        at += 1;
        lab.w.reviews.add(Review { created_at: at, ..review.clone() }).unwrap();
        lab.w.publish(&mut lab.s);
    };
    let now = |lab: &Lab| pair_of(&lab.s, lab.s.code.session(&session.id).unwrap());
    assert_eq!(now(&lab), None, "it is off at first");
    lab.w.settings.pair_programming = Some(true);
    lab.w.publish(&mut lab.s);
    lab.commit(&folder, "a.txt", "two\n");
    std::fs::write(folder.join("open.txt"), "x").unwrap();
    lab.read(&session.id);
    let pair = now(&lab).unwrap();
    assert_eq!((pair.step, pair.open_files, pair.unpushed), (PairStep::Ask { again: false }, 1, false));
    for round in 1..=PAIR_ROUNDS {
        let review = review_of(&lab, &session, Verdict::NeedsChanges, 2);
        keep(&mut lab, &review);
        let pair = now(&lab).unwrap();
        assert_eq!((pair.step, pair.sent, pair.findings, pair.author), (PairStep::Found, round - 1, 2, Some(CliKind::Claude)));
        lab.w.write_findings(&mut lab.s, &session.id, &review).unwrap();
        assert!(std::fs::read_to_string(session.folder.join("FINDINGS.md")).unwrap().contains("File: api/a.txt, line 1"));
        assert_eq!(now(&lab).unwrap().step, PairStep::Found, "writing the file alone is not delivery");
        assert_eq!(now(&lab).unwrap().sent, round - 1);
        lab.w.mark_sent(&mut lab.s, &session.id, &review.id).unwrap();
        assert_eq!(now(&lab).unwrap().step, PairStep::Sent);
        // Sending again is the same round.
        lab.w.write_findings(&mut lab.s, &session.id, &review).unwrap();
        lab.w.mark_sent(&mut lab.s, &session.id, &review.id).unwrap();
        assert_eq!(now(&lab).unwrap().sent, round);
        // The commit of the fix is seen with the next read of the folder.
        lab.commit(&folder, "a.txt", &format!("fix {round}\n"));
        lab.read(&session.id);
        assert_eq!(now(&lab).unwrap().step, PairStep::Ask { again: true });
    }
    let last = review_of(&lab, &session, Verdict::NeedsChanges, 1);
    keep(&mut lab, &last);
    assert_eq!(now(&lab).unwrap().step, PairStep::Enough);
    // What was sent is in the file of the session, so a restart does not start over.
    assert_eq!(lab.w.sessions.get(&session.id).unwrap().pair_sent.len(), PAIR_ROUNDS);
    lab.w.change_session(&mut lab.s, &session.id, |s| s.pair_sent.clear()).unwrap();
    assert_eq!(now(&lab).unwrap().step, PairStep::Found);
    // A clean review ends it, and the rounds before it do not count any more.
    let clean = review_of(&lab, &session, Verdict::Ready, 0);
    keep(&mut lab, &clean);
    let pair = now(&lab).unwrap();
    assert_eq!((pair.step, pair.sent), (PairStep::Ready, 0));
}

#[test]
fn nobody_gets_the_findings_unless_the_review_names_one_other_cli() {
    let (mut lab, session) = Lab::started(&["api"]);
    lab.s.settings.pair_programming = Some(true);
    lab.read(&session.id);
    for (author, gets) in [(Some("Claude Code"), Some(CliKind::Claude)), (Some("Codex"), None), (Some("Claude Code, Codex"), None), (Some("my tool"), None), (None, None)] {
        let review = Review { author: author.map(str::to_string), ..review_of(&lab, &session, Verdict::NeedsChanges, 1) };
        lab.s.pulls.reviews = Arc::new(vec![review]);
        assert_eq!(pair_of(&lab.s, &session).unwrap().author, gets, "{author:?}");
    }
}

#[test]
fn a_review_of_a_pull_request_is_compared_with_the_pull_request() {
    let (mut lab, mut session) = Lab::started(&["api"]);
    lab.s.settings.pair_programming = Some(true);
    let review = review_of(&lab, &session, Verdict::NeedsChanges, 1);
    let head = review.heads[0].1.clone();
    lab.s.pulls.reviews = Arc::new(vec![review]);
    session.worktrees[0].pull = Some(PullRef { repository: "acme/api".into(), number: 7, url_path: "acme/api/pull/7".into(), draft: false, state: PullState::Open, head_sha: head, checked_at: 1 });
    lab.commit(&session.worktrees[0].path.clone(), "a.txt", "two\n");
    lab.read(&session.id);
    // The fix is not there yet: another review would read the same again.
    let pair = pair_of(&lab.s, &session).unwrap();
    assert_eq!((pair.step, pair.unpushed), (PairStep::Found, true));
    session.worktrees[0].pull.as_mut().unwrap().head_sha = lab.git(&session.worktrees[0].path, &["rev-parse", "HEAD"]);
    let pair = pair_of(&lab.s, &session).unwrap();
    assert_eq!((pair.step, pair.unpushed), (PairStep::Ask { again: true }, false));
}

#[test]
fn only_an_open_cli_of_the_author_is_asked_about() {
    let cli = |id: &str, kind, program| Tab { kind: TabKind::Cli(kind), ..tab(id, "s1", program) };
    let code = CodeState {
        tabs: vec![
            cli("works", CliKind::Claude, true),
            cli("at the prompt", CliKind::Claude, false),
            Tab { running: false, ..cli("ended", CliKind::Claude, true) },
            cli("the reviewer", CliKind::Codex, true),
            tab("a shell", "s1", false),
            Tab { program: true, ..tab("a shell with a program", "s1", false) },
            Tab { session: "s2".into(), ..cli("another session", CliKind::Claude, true) },
            Tab { starting: true, ..cli("starts", CliKind::Claude, false) },
        ],
        ..Default::default()
    };
    assert_eq!(open_clis(&code, "s1", CliKind::Claude), ["works", "starts"]);
}

// ---------- closing ----------

#[test]
fn closing_removes_only_what_is_safe_and_says_the_rest() {
    let (mut lab, session) = Lab::started(&["api", "web"]);
    lab.commit(&session.worktrees[0].path, "b.txt", "two\n");
    assert!(lab.w.begin_close(&mut lab.s, &session.id).is_err_and(|e| e == "Look at what closing removes first."));
    lab.ask_close(&session.id);
    let question = lab.s.code.close.clone().unwrap();
    assert!(question.can_close() && !question.checking);
    assert!(matches!(&question.trees[0].state, TreeState::Stays { reason } if reason == "1 commit is not pushed." || reason == "The commits are not pushed."), "{:?}", question.trees);
    assert!(matches!(&question.trees[1].state, TreeState::Removable { ignored } if ignored.is_empty()));
    let job = lab.w.begin_close(&mut lab.s, &session.id).unwrap();
    assert!(lab.s.code.close.as_ref().unwrap().closing);
    // While it runs, nothing else changes the session.
    let web = session.worktrees[1].repository_id.clone();
    assert!(lab.w.set_no_change(&mut lab.s, &session.id, &web, true).is_err_and(|e| e == LOCKED));
    assert!(lab.w.begin_read(&mut lab.s, &session.id).is_err_and(|e| e == LOCKED));
    let result = job.run();
    let message = lab.w.finish_close(&mut lab.s, &session, result);
    assert!(message.error && message.text.starts_with("The code session of ticket 1 stays open. api stays in "), "{}", message.text);
    assert!(message.text.contains(&session.worktrees[0].path.display().to_string()));
    assert!(session.worktrees[0].path.exists() && !session.worktrees[1].path.exists());
    assert!(lab.s.code.session(&session.id).is_some() && lab.s.code.close.is_none() && lab.s.code.ticket.is_some());

    // Pushed: all of it goes, and the branch stays.
    lab.git(&session.worktrees[0].path, &["push", "-q", "origin", "HEAD"]);
    lab.ask_close(&session.id);
    let result = lab.w.begin_close(&mut lab.s, &session.id).unwrap().run();
    assert_eq!(lab.w.finish_close(&mut lab.s, &session, result), Message::info("The code session of ticket 1 is closed. Its branches stay."));
    assert!(!session.folder.exists() && lab.s.code.session(&session.id).is_none() && lab.s.code.ticket.is_none());
    assert!(lab.git(&lab.root.join("code").join("api"), &["branch", "--list"]).contains(&session.worktrees[0].branch));
}

#[test]
fn a_session_with_nothing_to_remove_is_not_closed_and_a_dismissed_question_is_gone() {
    let (mut lab, session) = Lab::started(&["api"]);
    std::fs::write(session.worktrees[0].path.join("open.txt"), "x").unwrap();
    lab.s.code.tabs = vec![tab("a", &session.id, true), tab("b", &session.id, false)];
    let job = lab.w.begin_ask_close(&mut lab.s, &session.id).unwrap();
    assert_eq!(lab.s.code.close.as_ref().map(|c| (c.checking, c.running, c.can_close())), Some((true, 1, false)));
    let result = job.run();
    lab.w.finish_ask_close(&mut lab.s, &session.id, result);
    assert!(!lab.s.code.close.as_ref().unwrap().can_close());
    assert!(lab.w.begin_close(&mut lab.s, &session.id).is_err_and(|e| e == NOTHING_TO_CLOSE));
    assert!(session.worktrees[0].path.join("open.txt").exists());

    let job = lab.w.begin_ask_close(&mut lab.s, &session.id).unwrap();
    lab.w.dismiss_close(&mut lab.s);
    let result = job.run();
    assert!(result.is_none(), "stopped");
    assert_eq!((lab.w.finish_ask_close(&mut lab.s, &session.id, result), lab.s.code.close.is_none()), (None, true));
}

// ---------- Meeting focus ----------

#[test]
fn meeting_focus_stops_a_check_and_lets_a_start_finish() {
    let mut lab = Lab::new(&["api"]);
    let job = lab.w.begin_choose(&mut lab.s, &lab.ticket.clone()).unwrap().unwrap();
    assert!(focus_started(&mut lab.s, Some(&mut lab.w)).is_empty());
    assert_eq!((lab.setup().phase, lab.setup().error.as_deref()), (Phase::Failed, Some(STOPPED_BY_FOCUS)));
    let checked = job.run();
    assert!(checked.cancelled && !lab.w.finish_check(&mut lab.s, checked), "its answer is not shown");
    lab.choose();
    let job = lab.w.begin_start(&mut lab.s).unwrap();
    focus_started(&mut lab.s, Some(&mut lab.w));
    assert_eq!(lab.setup().phase, Phase::Creating);
    let result = job.run();
    let done = lab.w.finish_start(&mut lab.s, &lab.ticket.clone(), result);
    assert!(done.session.is_some() && lab.s.code.sessions.len() == 1);
}

#[test]
fn a_replaced_session_folder_cannot_receive_a_restart() {
    let (mut lab, session) = Lab::started(&["api"]);
    assert_eq!(lab.w.terminal_folder(&lab.s.code, &session.id).unwrap().0, session.folder);
    let mut stale = (*lab.s.code.sessions).clone();
    stale[0].folder = session.folder.join("old");
    lab.s.code.sessions = std::sync::Arc::new(stale);
    assert!(lab.w.terminal_folder(&lab.s.code, &session.id).is_err());
}

#[test]
fn another_workspace_does_not_show_the_ticket_of_this_one() {
    let (mut lab, session) = Lab::started(&["api"]);
    assert!(lab.s.code.ticket.is_some());
    lab.s.active_workspace = "other".into();
    prune(&mut lab.s);
    assert!(lab.s.code.ticket.is_none() && lab.s.code.active.is_none());
    assert!(lab.s.code.session(&session.id).is_some(), "the session itself stays");
}

// ---------- texts ----------

#[test]
fn the_questions_say_what_ends() {
    assert_eq!(quit_lines(2, false), ["2 terminals are still running.", "Keep terminals running to reconnect when you reopen Commit Bird. Stop and quit ends all terminals and their programs."]);
    assert_eq!(close_tab_text(&tab("a", "s", true)), "Claude Code is still running. Closing the terminal ends it, also windows that were opened from it. The files stay.");
    let question = |running| CloseQuestion { session: "s".into(), trees: Vec::new(), running, checking: false, closing: false };
    assert_eq!(close_running_text(&question(1)).as_deref(), Some("1 terminal is still running. Closing the session ends what runs in it, also windows that were opened from it."));
    assert_eq!(close_running_text(&question(2)).as_deref(), Some("2 terminals are still running. Closing the session ends what runs in them, also windows that were opened from them."));
    assert_eq!(close_running_text(&question(0)), None);
    assert_eq!(quit_lines(1, true)[0], "1 terminal is still running.");
    assert_eq!(quit_lines(1, true)[1], "Keep terminals running to reconnect when you reopen Commit Bird. Stop and quit ends all terminals and their programs.");
    assert_eq!(quit_lines(1, true)[2], "The meeting ends too. What was said so far is saved.");
    assert_eq!(quit_lines(0, false), ["Nothing runs in the terminals any more."]);
}

#[test]
fn the_sources_keep_the_rules_of_the_workbench() {
    for (name, source) in [("code.rs", include_str!("../code.rs")), ("terminals.rs", include_str!("terminals.rs"))] {
        for needle in ["busy", "send_state", "overlay", "Overlay", "Status::Err", "svc()", "services.runtime", "s.runtime", "chat_cancel", "reset_provider", "dispose", "s.provider", "services.provider", "\u{2014}", "\u{2013}", "lease "] {
            assert!(!source.contains(needle), "{name} contains {needle}");
        }
    }
}

// ---------- the terminals ----------

#[derive(Default)]
struct Fake {
    count: AtomicUsize,
    killed: AtomicBool,
}

impl Terminal for Fake {
    fn kill(&self) {
        self.killed.store(true, Ordering::SeqCst);
        self.count.store(0, Ordering::SeqCst);
    }

    fn process_count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }

    fn is_running(&self) -> bool {
        !self.killed.load(Ordering::SeqCst)
    }
}

fn tab(id: &str, session: &str, program: bool) -> Tab {
    Tab {
        id: id.into(),
        session: session.into(),
        name: "Claude Code".into(),
        title: "Claude Code".into(),
        kind: if program { TabKind::Cli(CliKind::Claude) } else { TabKind::Shell },
        starting: false,
        running: true,
        program,
        exit: None,
        started_at: 1,
        bell: false,
    }
}

fn session(id: &str, ticket: &str, number: u64) -> CodeSession {
    CodeSession {
        id: id.into(),
        ticket_id: ticket.into(),
        ticket_number: number,
        workspace: "personal".into(),
        folder: PathBuf::from("C:/nowhere"),
        created_at: 1,
        updated_at: 1,
        worktrees: Vec::new(),
        display_name: None,
        author_cli: None,
        shell: None,
        closed: false,
        ticket_file_hash: None,
        pair_sent: Vec::new(),
        findings_hash: None,
    }
}

#[test]
fn history_returns_to_existing_tabs_without_replaying_a_terminal_action() {
    let (_terminals, mut code, _senders, _events) = three();
    let original = code.tabs.clone();
    let first = code.location();
    assert_eq!(first, CodeLocation::Session("s1".into()));
    code.select("c");
    let second = code.location();
    code.restore_location(&first, Some("b"));
    assert_eq!(code.ticket.as_deref(), Some("t1"));
    assert_eq!(code.active.as_deref(), Some("b"));
    code.restore_location(&second, Some("b"));
    assert_eq!(code.ticket.as_deref(), Some("t2"));
    assert_eq!(code.active.as_deref(), Some("c"));
    code.restore_location(&first, Some("no-longer-open"));
    assert_eq!(code.active.as_deref(), Some("b"));
    code.restore_location(&CodeLocation::Overview, None);
    assert_eq!(code.location(), CodeLocation::Overview);
    assert!(code.active.is_none());
    assert_eq!(code.tabs, original);
}

/// Two tabs of one session and one of another, with live fakes; "a" is on the page.
#[expect(clippy::type_complexity, reason = "a test helper")]
fn three() -> (Terminals<Fake>, CodeState, Vec<Box<dyn Fn(Signal)>>, async_channel::Receiver<Heard>) {
    let mut code = CodeState { sessions: Arc::new(vec![session("s1", "t1", 12), session("s2", "t2", 13)]), ticket: Some("t1".into()), ..Default::default() };
    code.tabs = vec![tab("a", "s1", true), tab("b", "s1", false), tab("c", "s2", false)];
    code.select("a");
    let mut terminals = Terminals::<Fake>::default();
    let mut senders: Vec<Box<dyn Fn(Signal)>> = Vec::new();
    for id in ["a", "b", "c"] {
        let (run, send) = terminals.begin(id);
        assert!(terminals.insert(id, run, Fake { count: 1.into(), ..Fake::default() }, 1).is_ok());
        senders.push(Box::new(send));
    }
    let events = terminals.take_events().unwrap();
    (terminals, code, senders, events)
}

#[test]
fn a_flood_of_output_leaves_the_state_alone_and_one_message_in_the_channel() {
    let (mut terminals, mut code, send, events) = three();
    let before = format!("{code:?}");
    let drawn = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = drawn.clone();
    let view = terminals.listen("a", std::rc::Rc::new(move |_| count.set(count.get() + 1)));
    for _ in 0..10_000 {
        send[0](Signal::Output);
        send[1](Signal::Output);
    }
    assert_eq!(events.len(), 2, "one for each terminal");
    let first = terminals.hear(&mut code, events.try_recv().unwrap(), true, false);
    assert!(first.views.len() == 1 && !first.changed && first.read.is_none() && !first.titles);
    drop(first);
    let second = terminals.hear(&mut code, events.try_recv().unwrap(), true, false);
    assert!(second.views.is_empty() && !second.changed, "a tab that is not on the page draws nothing");
    // The next output sends again.
    send[0](Signal::Output);
    let heard = events.try_recv().unwrap();
    assert!(terminals.hear(&mut code, heard.clone(), false, false).views.is_empty(), "another page is open");
    assert!(terminals.hear(&mut code, heard.clone(), true, true).views.is_empty(), "Meeting focus");
    drop(view);
    assert!(terminals.hear(&mut code, heard, true, false).views.is_empty(), "the view is gone");
    assert_eq!(format!("{code:?}"), before);
}

#[test]
fn titles_bells_and_exits_change_the_tab() {
    let (mut terminals, mut code, send, events) = three();
    let hear = |terminals: &mut Terminals<Fake>, code: &mut CodeState| terminals.hear(code, events.try_recv().unwrap(), true, false);
    send[0](Signal::Title("Reading TICKET.md".into()));
    assert!(hear(&mut terminals, &mut code).titles, "written in half a second");
    send[0](Signal::Title("Writing \u{1b} files".into()));
    assert!(!hear(&mut terminals, &mut code).titles, "that is waited for already");
    assert_eq!(code.tabs[0].title, "Claude Code");
    assert!(terminals.write_titles(&mut code));
    assert_eq!(code.tabs[0].title, "Writing files");
    for said in ["C:\\Windows\\System32\\cmd.exe", "  "] {
        send[0](Signal::Title(said.into()));
        hear(&mut terminals, &mut code);
        terminals.write_titles(&mut code);
        assert_eq!(code.tabs[0].title, "Claude Code", "{said}");
    }
    send[0](Signal::Bell);
    assert!(!hear(&mut terminals, &mut code).changed && !code.tabs[0].bell, "it is on the page");
    send[1](Signal::Bell);
    send[1](Signal::Bell);
    assert!(hear(&mut terminals, &mut code).changed && code.tabs[1].bell);
    assert!(!hear(&mut terminals, &mut code).changed, "a second bell draws nothing");
    code.select("b");
    assert!(!code.tabs[1].bell);
    send[1](Signal::Exited(Ended { code: 3, killed: false }));
    let answer = hear(&mut terminals, &mut code);
    assert_eq!((answer.changed, answer.read.as_deref()), (true, Some("s1")));
    assert_eq!((code.tabs[1].running, code.tabs[1].exit), (false, Some(Ended { code: 3, killed: false })));
}

#[test]
fn an_event_of_an_older_start_is_dropped_and_a_late_terminal_is_ended() {
    let (mut terminals, mut code, send, events) = three();
    send[0](Signal::Exited(Ended { code: 0, killed: true }));
    // The tab is started again before the event is read.
    let (run, _send) = terminals.begin("a");
    let answer = terminals.hear(&mut code, events.try_recv().unwrap(), true, false);
    assert!(!answer.changed && code.tabs[0].running);
    // Closed while the new shell was starting.
    let older = terminals.remove("a").unwrap();
    assert!(older.killed.load(Ordering::SeqCst));
    let late = terminals.insert("a", run, Fake::default(), 1).unwrap_err();
    assert!(late.killed.load(Ordering::SeqCst) && terminals.get("a").is_none());
}

#[test]
fn a_program_is_seen_by_its_processes_and_its_end_reads_the_work() {
    let (mut terminals, mut code, _send, _events) = three();
    let set = |terminals: &Terminals<Fake>, id: &str, n: usize| terminals.get(id).unwrap().count.store(n, Ordering::SeqCst);
    // The CLI was not seen yet: the shell is still starting it.
    let counts = count(terminals.running());
    assert_eq!(terminals.counted(&mut code, &counts, false), (false, Vec::new()));
    assert!(code.tabs[0].program && !code.tabs[1].program);
    set(&terminals, "a", 3);
    set(&terminals, "b", 2);
    let counts = count(terminals.running());
    assert_eq!(terminals.counted(&mut code, &counts, false), (true, Vec::new()));
    assert_eq!(open_programs(&code), 2);
    set(&terminals, "a", 1);
    let counts = count(terminals.running());
    assert_eq!(terminals.counted(&mut code, &counts, false), (true, vec!["s1".to_string()]), "seen once, so it ended now");
    assert_eq!(open_programs(&code), 1);
    // A count of an older start says nothing.
    assert_eq!(terminals.counted(&mut code, &[("b".into(), 0, 1)], false), (false, Vec::new()));
}

#[test]
fn a_cli_is_an_author_once_it_has_worked_for_a_moment() {
    let (mut terminals, mut code, _send, _events) = three();
    let kind = match code.tabs[0].kind {
        TabKind::Cli(kind) => kind,
        TabKind::Shell => panic!("the first tab has a CLI"),
    };
    let look = |terminals: &mut Terminals<Fake>, code: &mut CodeState, open: usize| {
        terminals.get("a").unwrap().count.store(open, Ordering::SeqCst);
        terminals.get("b").unwrap().count.store(3, Ordering::SeqCst);
        let counts = count(terminals.running());
        terminals.counted(code, &counts, false);
    };
    let none = std::time::Duration::ZERO;
    assert_eq!(terminals.authors(&code, none), [], "not seen yet");
    look(&mut terminals, &mut code, 3);
    assert_eq!(terminals.authors(&code, std::time::Duration::from_secs(60)), [], "only just open");
    look(&mut terminals, &mut code, 1);
    assert_eq!(terminals.authors(&code, none), [], "it ended at once, and the program in the shell tab is no CLI of ours");
    look(&mut terminals, &mut code, 3);
    assert_eq!(terminals.authors(&code, none), [("s1".to_string(), kind)]);
    look(&mut terminals, &mut code, 3);
    assert_eq!(terminals.authors(&code, none), [], "once for a start");
}

#[test]
fn meeting_focus_holds_everything_as_one_message() {
    let (mut terminals, mut code, send, events) = three();
    send[0](Signal::Exited(Ended { code: 0, killed: false }));
    send[2](Signal::Bell);
    for _ in 0..2 {
        let answer = terminals.hear(&mut code, events.try_recv().unwrap(), false, true);
        assert!(!answer.changed && answer.read.is_none() && answer.views.is_empty());
    }
    assert!(!code.tabs[0].running && code.tabs[2].bell, "the state is right all the time");
    let ended = terminals.focus_ended(&mut code);
    assert_eq!((ended.text.as_deref(), ended.read), (Some("2 terminals ended or ask for you."), vec!["s1".to_string()]));
    assert_eq!(terminals.focus_ended(&mut code), FocusEnded::default(), "once");

    let (mut terminals, mut code, _send, _events) = three();
    terminals.get("a").unwrap().count.store(2, Ordering::SeqCst);
    let counts = count(terminals.running());
    terminals.counted(&mut code, &counts, true);
    terminals.get("a").unwrap().count.store(1, Ordering::SeqCst);
    let counts = count(terminals.running());
    assert_eq!(terminals.counted(&mut code, &counts, true), (false, Vec::new()), "no draw and no read during it");
    assert_eq!(terminals.focus_ended(&mut code).text.as_deref(), Some("Claude Code for ticket 12 ended."));
}

#[test]
fn the_cursor_counts_only_in_the_grid_that_is_on_the_page() {
    let (mut terminals, mut code, _send, _events) = three();
    assert!(!terminals.has_cursor(&code));
    terminals.set_cursor(Some("a".into()));
    assert!(terminals.has_cursor(&code));
    code.select("b");
    assert!(!terminals.has_cursor(&code), "another tab is on the page");
    code.select("a");
    terminals.remove("a");
    assert!(!terminals.has_cursor(&code), "the tab was closed");
    terminals.set_cursor(Some("b".into()));
    code.remove_tab("a");
    assert_eq!(code.active.as_deref(), Some("b"));
    assert!(terminals.has_cursor(&code));
    code.remove_tab("b");
    assert!(!terminals.has_cursor(&code) && code.active.is_none(), "the tab of the other session does not come to the front");
}

#[test]
fn tabs_go_round_within_their_session() {
    let (_terminals, mut code, _send, _events) = three();
    assert_eq!((code.neighbour(1).as_deref(), code.neighbour(-1).as_deref()), (Some("b"), Some("b")));
    code.select("c");
    assert_eq!((code.ticket.as_deref(), code.neighbour(1).as_deref()), (Some("t2"), Some("c")));
    code.ticket = Some("t1".into());
    code.show_session("s1");
    assert_eq!(code.active.as_deref(), Some("a"), "the one that was open last");
}

#[test]
fn quitting_asks_once_and_only_with_terminals() {
    assert_eq!(quit_step(false, false, false), QuitStep::Quit, "as before there were terminals");
    assert_eq!(quit_step(false, false, true), QuitStep::Count);
    assert_eq!(quit_step(false, true, true), QuitStep::Nothing, "a second press while they are counted");
    assert_eq!(quit_step(true, false, true), QuitStep::ShowAgain, "a second Quit neither asks twice nor slips through");
    assert_eq!(quit_step(true, false, false), QuitStep::ShowAgain);
    let (mut terminals, _code, _send, _events) = three();
    let all: Vec<_> = ["a", "b", "c"].iter().map(|id| terminals.get(id).unwrap()).collect();
    terminals.end_all();
    assert!(all.iter().all(|t| t.killed.load(Ordering::SeqCst)) && terminals.running().is_empty());
}
