// GPUI has a `test` attribute of its own, and the glob import brings it along.
use core::prelude::v1::test;
use std::time::{Duration, Instant};

use super::*;
use commit_bird_core::workbench::{RepoPurpose, TicketRepository, is_id, new_id};
use crate::github::RepoRow;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("commit-bird-workbench-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn app() -> AppState {
    crate::shots::base_state()
}

fn services(dir: &TempDir, state: &mut WorkbenchState) -> WorkbenchServices {
    let services = WorkbenchServices::new(dir.0.clone());
    services.publish(state);
    services
}

/// An environment with an agent key and an address nothing listens on.
fn env() -> Env {
    [("AGENT_PROVIDER", "openai"), ("AGENT_API_KEY", "test"), ("AGENT_MODEL", "gpt-6.2-sol"), ("COMMIT_BIRD_OPENAI_BASE_URL", "http://127.0.0.1:9/v1")]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn meeting() -> Meeting {
    Meeting { id: new_id(), title: "Weekly product sync".into(), started_at: 1, ended_at: 2, transcript: "We ship on Friday.".into(), notes: String::new() }
}

fn draft(title: &str, repositories: &[String]) -> DraftTicket {
    DraftTicket { title: title.into(), repository_ids: repositories.to_vec(), ..Default::default() }
}

fn at(meeting: &Meeting) -> MeetingRef {
    MeetingRef { id: meeting.id.clone(), title: meeting.title.clone() }
}

/// A project with one repository, and tickets `titles` made from one meeting in it.
fn board(dir: &TempDir, state: &mut WorkbenchState, titles: &[&str]) -> (WorkbenchServices, Meeting) {
    let mut w = services(dir, state);
    w.perform(state, &env(), &WorkbenchAction::CreateProject("Checkout".into())).unwrap();
    let project = state.projects[0].id.clone();
    w.perform(state, &env(), &WorkbenchAction::AddAddress { project: project.clone(), address: "acme/checkout-api".into() }).unwrap();
    let repository = state.projects[0].repositories[0].id.clone();
    let meeting = meeting();
    let drafts: Vec<DraftTicket> = titles.iter().map(|t| draft(t, std::slice::from_ref(&repository))).collect();
    w.finish_tickets(state, &at(&meeting), Some(&project), false, Ok(drafts));
    (w, meeting)
}

fn numbers(tickets: Vec<&Ticket>) -> Vec<u64> {
    tickets.iter().map(|t| t.number).collect()
}

// ---------- Meeting focus ----------

#[test]
fn focus_is_on_while_listening_while_paused_or_when_switched_on() {
    let mut s = app();
    assert!(!s.focus_active());
    s.listening = true;
    assert!(s.focus_active());
    s.session_started_at = Some(Instant::now());
    s.listening = false;
    assert!(s.focus_active(), "a paused session keeps it on");
    s.session_started_at = None;
    assert!(!s.focus_active());
    s.workbench.focus = true;
    assert!(s.focus_active());
}

#[test]
fn the_shortcut_switches_focus_only_without_a_session() {
    let mut s = app();
    assert_eq!(toggle_focus(&mut s), Ok(()));
    assert!(s.workbench.focus);
    assert_eq!(toggle_focus(&mut s), Ok(()));
    assert!(!s.workbench.focus);
    s.session_started_at = Some(Instant::now());
    s.listening = true;
    assert_eq!(toggle_focus(&mut s), Err(FOCUS_LISTENING));
    s.listening = false;
    assert_eq!(toggle_focus(&mut s), Err(FOCUS_SESSION));
    assert!(!s.workbench.focus && s.focus_active());
    // Switched on before the session, it is still on after it.
    s.session_started_at = None;
    s.workbench.focus = true;
    s.listening = true;
    let _ = toggle_focus(&mut s);
    s.listening = false;
    assert!(s.focus_active());
}

#[test]
fn focus_leaves_the_work_pages_and_nothing_else() {
    for (page, after) in [(Page::Board, Page::Meeting), (Page::Projects, Page::Meeting), (Page::History, Page::History), (Page::Settings, Page::Settings)] {
        let mut s = app();
        s.page = page;
        assert!(sync_focus(&mut s).is_none(), "nothing changed");
        s.listening = true;
        assert_eq!(sync_focus(&mut s), Some(FocusChange { started: true, closed_page: page != after, summary: None }));
        assert_eq!(s.page, after);
        assert!(sync_focus(&mut s).is_none(), "reported once");
        // It does not come back by itself.
        s.listening = false;
        assert_eq!(sync_focus(&mut s), Some(FocusChange::default()));
        assert_eq!(s.page, after);
    }
}

#[test]
fn messages_are_held_during_focus_and_shown_as_one_summary() {
    let mut s = app();
    let first = Message::info("3 tickets created from “Weekly product sync”.");
    assert_eq!(hold(&mut s, first.clone()), Some(first.clone()), "shown at once without focus");
    s.listening = true;
    sync_focus(&mut s);
    assert_eq!(hold(&mut s, Message { link: Some(Page::Board), ..first.clone() }), None);
    assert_eq!(hold(&mut s, Message::error("Could not create tickets. Request timed out.")), None);
    assert_eq!(s.workbench.held.len(), 2);
    assert!(s.notice.is_none());
    // Paused: still held.
    s.session_started_at = Some(Instant::now());
    s.listening = false;
    assert!(sync_focus(&mut s).is_none());
    s.session_started_at = None;
    let shown = sync_focus(&mut s).unwrap().summary.unwrap();
    assert_eq!(shown.text, "While Meeting focus was on: 3 tickets created from “Weekly product sync”. Could not create tickets. Request timed out.");
    assert!(shown.error);
    assert_eq!(shown.link, Some(Page::Board));
    assert!(s.workbench.held.is_empty());
}

#[test]
fn the_summary_names_three_messages_and_counts_the_rest() {
    assert_eq!(summary(Vec::new()), None);
    let held: Vec<Message> = (1..=5).map(|n| Message::info(format!("Message {n}."))).collect();
    assert_eq!(summary(held[..1].to_vec()).unwrap().text, "While Meeting focus was on: Message 1.");
    assert_eq!(summary(held[..4].to_vec()).unwrap().text, "While Meeting focus was on: Message 1. Message 2. Message 3. And 1 more message.");
    let all = summary(held).unwrap();
    assert_eq!(all.text, "While Meeting focus was on: Message 1. Message 2. Message 3. And 2 more messages.");
    assert!(!all.error);
}

// ---------- shortcut ----------

#[test]
fn the_focus_shortcut_has_its_own_name_and_action() {
    assert!(!SHORTCUT_KEYS.contains(&FOCUS_HOTKEY) && !shortcuts::SHORTCUT_KEYS.contains(&FOCUS_HOTKEY));
    assert!(setting_default(FOCUS_HOTKEY).is_none(), "not a key of the main settings");
    assert!(matches!(hotkey_action(FOCUS_HOTKEY), Some(Action::Workbench(WorkbenchAction::ToggleFocus))));
    for key in SHORTCUT_KEYS {
        assert!(hotkey_action(key).is_none());
    }
    // Its default can be registered, and is not one of the everyday Ctrl combinations.
    assert!(commit_bird_platform::hotkeys::parse_accelerator("Alt+Shift+M").is_ok());
    assert!(!shortcuts::is_contextual("Alt+Shift+M"));
}

fn store_with(dir: &TempDir) -> Store {
    let mut store = Store::new(app());
    store.workbench = Some(services(dir, &mut store.state.workbench));
    store
}

#[test]
fn the_main_settings_refuse_the_focus_shortcut_and_the_other_way_round() {
    let dir = TempDir::new();
    let store = store_with(&dir);
    let main = |hotkey: &str| Env::from_iter([("HOTKEY".to_string(), hotkey.to_string())]);
    let focus = |hotkey: &str| Some(WorkbenchSettings { focus_hotkey: hotkey.into(), ..WorkbenchSettings::default() });
    // Only main settings: the focus shortcut in use is taken, in any spelling.
    assert_eq!(store.check_workbench_settings(None, &main("Alt+Shift+K")), Ok(None));
    for hotkey in ["Alt+Shift+M", "shift+alt+m", " Alt+Shift+M "] {
        assert_eq!(store.check_workbench_settings(None, &main(hotkey)), Err(SHORTCUT_TAKEN.into()), "{hotkey}");
    }
    // The other way round, against the new main settings and against the defaults.
    assert_eq!(store.check_workbench_settings(focus("Alt+Shift+K"), &main("Alt+Shift+K")), Err(SHORTCUT_TAKEN.into()));
    assert_eq!(store.check_workbench_settings(focus("Alt+Shift+S"), &main("Alt+Shift+K")), Err(SHORTCUT_TAKEN.into()));
    // Both change at once: swapping is fine.
    assert!(store.check_workbench_settings(focus("Alt+Shift+K"), &main("Alt+Shift+M")).is_ok());
    // Switched off, or not a shortcut.
    assert_eq!(store.check_workbench_settings(focus(""), &main("Alt+Shift+M")).unwrap().unwrap().focus_hotkey, "");
    assert!(store.check_workbench_settings(focus("Nonsense"), &main("Alt+Shift+K")).is_err());
    assert!(!taken_by_main("", &main("")));
}

#[test]
fn without_hotkeys_registering_is_not_an_error() {
    let dir = TempDir::new();
    let mut store = store_with(&dir);
    assert_eq!(store.register_focus_hotkey(), Ok(()));
    assert!(!store.state.workbench.focus_registered);
    store.register_focus_hotkey_at_startup();
    assert!(store.workbench.as_ref().unwrap().problems.is_empty());
    assert!(store.state.notice.is_none());
}

// ---------- board ----------

#[test]
fn columns_and_the_filter_show_the_right_tickets() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &["One", "Two", "Three"]);
    let project = s.projects[0].id.clone();
    w.finish_tickets(&mut s, &at(&meeting()), None, false, Ok(vec![draft("Four", &[])]));
    assert_eq!(numbers(s.column(TicketStatus::Todo)), [4, 3, 2, 1], "newest number first");
    assert_eq!(s.open_count(), 4);
    assert_eq!(numbers(s.tickets.iter().collect()), [1, 2, 3, 4], "the stored list stays by number");
    let first = s.tickets[0].id.clone();
    w.perform(&mut s, &env(), &WorkbenchAction::ApproveTicket(first.clone())).unwrap();
    w.perform(&mut s, &env(), &WorkbenchAction::MoveTicket { id: first, status: TicketStatus::Done }).unwrap();
    assert_eq!(numbers(s.column(TicketStatus::Todo)), [4, 3, 2]);
    assert_eq!(numbers(s.column(TicketStatus::Done)), [1]);
    assert_eq!(s.open_count(), 3, "Done is not counted");
    s.filter = Filter::Project(project.clone());
    assert_eq!(numbers(s.column(TicketStatus::Todo)), [3, 2]);
    s.filter = Filter::NoProject;
    assert_eq!(numbers(s.column(TicketStatus::Todo)), [4]);
    assert_eq!(s.open_count(), 3, "the filter does not change the count");
    // The project goes away: its tickets have none, and its filter is dropped.
    s.filter = Filter::Project(project.clone());
    w.perform(&mut s, &env(), &WorkbenchAction::RemoveProject(project)).unwrap();
    assert_eq!(s.filter, Filter::All);
    s.filter = Filter::NoProject;
    assert_eq!(numbers(s.column(TicketStatus::Todo)), [4, 3, 2]);
    assert_eq!(s.repository_name(&s.tickets[1].repositories[0].repository_id), None);
}

#[test]
fn tickets_move_between_neighbouring_columns() {
    use TicketStatus::*;
    assert_eq!(neighbours(Todo), (None, Some(InProgress)));
    assert_eq!(neighbours(InProgress), (Some(Todo), Some(Review)));
    assert_eq!(neighbours(Review), (Some(InProgress), Some(Done)));
    assert_eq!(neighbours(Done), (Some(Review), None));
}

#[test]
fn a_ticket_leaves_todo_only_with_an_approval_of_what_it_says_now() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &["One"]);
    let id = s.tickets[0].id.clone();
    let go = WorkbenchAction::MoveTicket { id: id.clone(), status: TicketStatus::InProgress };
    assert_eq!(w.perform(&mut s, &env(), &go).unwrap_err(), "Approve the ticket before moving it out of TODO.");
    w.perform(&mut s, &env(), &WorkbenchAction::ApproveTicket(id.clone())).unwrap();
    let edit = TicketEdit { title: Some("Another".into()), ..Default::default() };
    let done = w.perform(&mut s, &env(), &WorkbenchAction::EditTicket { id: id.clone(), edit: edit.clone() }).unwrap();
    assert_eq!(done.notice.as_deref(), Some("Ticket saved. It needs approval again."));
    assert!(!s.tickets[0].approved());
    assert!(w.perform(&mut s, &env(), &go).is_err());
    // Nothing changed: no new revision.
    assert_eq!(w.perform(&mut s, &env(), &WorkbenchAction::EditTicket { id: id.clone(), edit }).unwrap().notice.as_deref(), Some("Ticket saved."));
    // Reference repositories alone cannot be approved.
    let repository_id = s.tickets[0].repositories[0].repository_id.clone();
    let reference = TicketEdit { repositories: Some(vec![TicketRepository { repository_id, purpose: RepoPurpose::Reference }]), ..Default::default() };
    w.perform(&mut s, &env(), &WorkbenchAction::EditTicket { id: id.clone(), edit: reference }).unwrap();
    assert!(w.perform(&mut s, &env(), &WorkbenchAction::ApproveTicket(id.clone())).is_err());
    w.perform(&mut s, &env(), &WorkbenchAction::DeleteTicket(id)).unwrap();
    assert!(s.tickets.is_empty());
}

// ---------- creating tickets ----------

#[test]
fn creating_tickets_never_starts_in_focus_twice_or_over_existing_ones() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, first) = board(&dir, &mut s, &["One", "Two"]);
    let project = s.projects[0].id.clone();
    // Meeting focus.
    let new = meeting();
    assert!(w.begin_tickets(&mut s, true, &env(), &new, None, false).unwrap().is_none());
    assert!(s.working.is_none());
    // The meeting already has tickets.
    let refused = w.begin_tickets(&mut s, false, &env(), &first, None, false).err().unwrap();
    assert!(refused.contains("already has 2 tickets"), "{refused}");
    assert!(s.working.is_none());
    // Without a key.
    assert!(w.begin_tickets(&mut s, false, &Env::new(), &new, None, false).is_err());
    assert!(s.working.is_none());
    // Confirmed, with the project's repositories as hints.
    let job = w.begin_tickets(&mut s, false, &env(), &first, Some(&project), true).unwrap().unwrap();
    assert_eq!(job.input.repositories.iter().map(|r| r.github.clone().unwrap()).collect::<Vec<_>>(), ["acme/checkout-api"]);
    assert_eq!(s.working.as_ref().unwrap().meeting_id, first.id);
    // One at a time.
    assert!(w.begin_tickets(&mut s, false, &env(), &new, None, false).is_err());
    // Stopping cancels this request.
    w.cancel_tickets();
    assert!(job.cancel.is_cancelled());
    let message = w.finish_tickets(&mut s, &job.meeting, job.project.as_deref(), true, Ok(vec![draft("Late", &[])]));
    assert_eq!(message, Message::info("Ticket creation stopped."));
    assert!(s.working.is_none());
    assert_eq!(s.tickets.len(), 2, "what arrived after stopping is dropped");
}

#[test]
fn finished_drafts_are_stored_counted_and_tied_to_what_still_exists() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &["One"]);
    let project = s.projects[0].id.clone();
    let repository = s.projects[0].repositories[0].id.clone();
    let m = meeting();
    let message = w.finish_tickets(&mut s, &at(&m), Some(&project), false, Ok(vec![draft("A", &[repository.clone(), new_id()]), draft("B", &[])]));
    assert_eq!(message.text, "2 tickets created from “Weekly product sync”.");
    assert_eq!(message.link, Some(Page::Board));
    assert_eq!(s.meeting_count(&m.id), 2);
    assert_eq!(s.tickets[1].repositories.len(), 1, "a repository that is not in the project is dropped");
    // The project was removed while the request ran.
    w.perform(&mut s, &env(), &WorkbenchAction::RemoveProject(project.clone())).unwrap();
    let count = s.all_tickets.len();
    let lost = w.finish_tickets(&mut s, &at(&meeting()), Some(&project), false, Ok(vec![draft("C", &[repository])]));
    assert!(lost.error && lost.text.contains("Choose another project"));
    assert_eq!(s.all_tickets.len(), count);
    // Nothing to do, and an error.
    assert!(w.finish_tickets(&mut s, &at(&m), None, false, Ok(Vec::new())).text.starts_with("No work to turn into tickets"));
    let failed = w.finish_tickets(&mut s, &at(&m), None, false, Err("Request timed out.".into()));
    assert!(failed.error && failed.text == "Could not create tickets. Request timed out.");
}

#[test]
fn the_last_project_is_the_default_for_new_tickets() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, first) = board(&dir, &mut s, &["One"]);
    let project = s.projects[0].id.clone();
    assert_eq!(s.default_project(), Some(project.clone()), "from the newest ticket, so it survives a restart");
    let mut again = WorkbenchState::default();
    let _second = services(&dir, &mut again);
    assert_eq!(again.default_project(), Some(project.clone()));
    // Choosing No project is remembered too.
    w.begin_tickets(&mut s, false, &env(), &first, None, true).unwrap();
    assert_eq!(s.default_project(), None);
    s.working = None;
    w.begin_tickets(&mut s, false, &env(), &first, Some(&project), true).unwrap();
    assert_eq!(s.default_project(), Some(project.clone()));
    w.perform(&mut s, &env(), &WorkbenchAction::RemoveProject(project)).unwrap();
    assert_eq!(s.default_project(), None);
}

#[test]
fn the_provider_is_the_workbenchs_own_and_is_built_again_after_a_save() {
    let dir = TempDir::new();
    let mut store = store_with(&dir);
    let w = store.workbench.as_mut().unwrap();
    let a = w.provider(&env()).unwrap();
    assert!(Arc::ptr_eq(&a, &w.provider(&env()).unwrap()), "kept between requests");
    let mut changed = env();
    changed.insert("AGENT_MODEL".into(), "gpt-6-luna".into());
    assert!(Arc::ptr_eq(&a, &w.provider(&changed).unwrap()), "kept until a save");
    w.provider = None;
    let b = w.provider(&changed).unwrap();
    // A request that is running keeps its own.
    assert!(!Arc::ptr_eq(&a, &b) && Arc::ptr_eq(&b, &w.provider(&changed).unwrap()));
    // It is built from what was saved.
    w.provider = None;
    changed.insert("AGENT_API_KEY".into(), " ".into());
    assert!(w.provider(&changed).is_err_and(|e| e.contains("AGENT_API_KEY")));
    changed.insert("AGENT_PROVIDER".into(), "cursor".into());
    assert!(w.provider(&changed).is_err_and(|e| e.contains("AGENT_API_KEY")));
    changed.insert("AGENT_API_KEY".into(), "mock".into());
    let cursor = w.provider(&changed).unwrap();
    assert!(!Arc::ptr_eq(&b, &cursor) && Arc::ptr_eq(&cursor, &w.provider(&changed).unwrap()));
    w.provider = None;
    // Codex has its own sign-in: no key is asked for, and none is needed to create tickets.
    changed.insert("AGENT_PROVIDER".into(), "codex".into());
    changed.remove("AGENT_API_KEY");
    assert!(w.provider(&changed).is_ok());
    assert!(commit_bird_core::config::missing_agent_keys(&changed).unwrap().is_empty());
}

// ---------- projects ----------

#[test]
fn addresses_are_read_and_credentials_dropped() {
    for text in ["acme/api", " acme/api ", "https://github.com/acme/api.git", "git@github.com:acme/api.git", "github.com/acme/api", "https://user:secret@github.com/acme/api"] {
        assert_eq!(parse_address(text), "acme/api", "{text}");
    }
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &[]);
    let project = s.projects[0].id.clone();
    let add = |address: &str| WorkbenchAction::AddAddress { project: project.clone(), address: address.into() };
    for bad in ["not an address", "https://user:secret@example.com/acme/api", "acme"] {
        assert_eq!(w.perform(&mut s, &env(), &add(bad)).unwrap_err(), "A GitHub address must look like owner/name.", "{bad}");
    }
    assert_eq!(w.perform(&mut s, &env(), &add("ACME/checkout-api")).unwrap_err(), "That repository is already in this project.");
    assert_eq!(s.projects[0].repositories.len(), 1);
    assert!(!std::fs::read_to_string(dir.0.join("projects.json")).unwrap().contains("secret"));
}

#[test]
fn found_repositories_are_added_once_and_fill_in_a_known_address() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &[]);
    let project = s.projects[0].id.clone();
    assert_eq!(s.repository_status(&s.projects[0].repositories[0]), Some(Readiness::NotOnThisPc), "no folder, no check needed");
    let found = |name: &str, github: Option<&str>| {
        let path = dir.0.join(name);
        std::fs::create_dir_all(path.join(".git")).unwrap();
        std::fs::write(path.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        FoundRepository { name: name.into(), path, github: github.map(Into::into), branch: Some("feature/x".into()) }
    };
    let api = found("checkout-api", Some("Acme/Checkout-API"));
    let web = found("web", None);
    let add = WorkbenchAction::AddFound { project: project.clone(), found: vec![api.clone(), web] };
    assert_eq!(w.perform(&mut s, &env(), &add).unwrap().notice.as_deref(), Some("2 repositories added."));
    let repositories = s.projects[0].repositories.clone();
    assert_eq!(repositories.len(), 2);
    assert_eq!(repositories[0].path.as_ref(), Some(&api.path));
    assert_eq!(repositories[1].default_branch, None, "the checked-out branch is not the default branch");
    assert!(repositories.iter().all(|r| is_id(&r.id)));
    assert!(readiness(&s.projects).values().all(|ready| *ready == Readiness::Ready));
    assert_eq!(s.repository_status(&repositories[0]), None, "not known before the check");
    s.readiness = Arc::new(readiness(&s.projects));
    assert_eq!(s.repository_status(&repositories[0]), Some(Readiness::Ready));
    assert!(w.perform(&mut s, &env(), &add).is_err(), "already there");
    // The board repository is a repository of its own. It is not one of the project's and
    // removing a repository does not touch it.
    let set = |text: &str| WorkbenchAction::SetBoardRepository { project: project.clone(), repository: Some(text.into()) };
    assert!(w.perform(&mut s, &env(), &set(&new_id())).is_err());
    assert!(w.perform(&mut s, &env(), &set("not a repository")).is_err());
    assert_eq!(s.projects[0].board_repository, None, "a refused save changes nothing");
    w.perform(&mut s, &env(), &set("https://octo:secret@github.com/acme/team-board.git")).unwrap();
    assert_eq!(s.projects[0].board_repository.as_deref(), Some("acme/team-board"));
    w.perform(&mut s, &env(), &WorkbenchAction::RemoveRepository { project: project.clone(), repository: repositories[0].id.clone() }).unwrap();
    assert_eq!(s.projects[0].board_repository.as_deref(), Some("acme/team-board"));
    w.perform(&mut s, &env(), &WorkbenchAction::SetBoardRepository { project, repository: None }).unwrap();
    assert_eq!(s.projects[0].board_repository, None);
}

#[test]
fn what_is_typed_for_the_board_repository_is_compared_as_it_will_be_stored() {
    assert_eq!(board_address("  acme/board "), Some("acme/board".into()));
    assert_eq!(board_address("https://github.com/acme/board.git"), Some("acme/board".into()));
    assert_eq!(board_address("   "), None);
    assert_eq!(board_address("nonsense"), Some("nonsense".into()), "refused when saved");
}

/// A clone of `github` in `dir/name`, as files only.
fn clone_of(dir: &TempDir, name: &str, origin: &str) -> PathBuf {
    let git = dir.0.join(name).join(".git");
    std::fs::create_dir_all(&git).unwrap();
    std::fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(git.join("config"), format!("[remote \"origin\"]\n\turl = {origin}\n")).unwrap();
    dir.0.join(name)
}

#[test]
fn a_folder_is_tied_to_a_missing_repository_only_when_it_is_a_clone_of_it() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &[]);
    let project = s.projects[0].id.clone();
    let repository = s.projects[0].repositories[0].id.clone();
    assert_eq!(s.projects[0].repositories[0].github.as_deref(), Some("acme/checkout-api"));
    let set = |folder: PathBuf| WorkbenchAction::SetRepositoryFolder { project: project.clone(), repository: repository.clone(), folder };
    let stored = |s: &WorkbenchState| s.projects[0].repositories[0].path.clone();

    let plain = dir.0.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    assert_eq!(w.perform(&mut s, &env(), &set(plain)).unwrap_err(), "That folder is not a git repository.");
    let other = clone_of(&dir, "other", "https://github.com/acme/other.git");
    assert_eq!(w.perform(&mut s, &env(), &set(other)).unwrap_err(), "That folder is not a clone of acme/checkout-api.");
    assert_eq!(w.perform(&mut s, &env(), &set(dir.0.join("gone"))).unwrap_err(), "That folder is not a git repository.");
    assert_eq!(stored(&s), None, "nothing changed");

    // The address is compared without case, and credentials in the origin do not matter.
    let api = clone_of(&dir, "api", "https://octo:secret@github.com/Acme/Checkout-API.git");
    let done = w.perform(&mut s, &env(), &set(api.clone())).unwrap();
    assert_eq!(done.notice.as_deref(), Some("Folder set. The repository is ready."));
    assert_eq!(stored(&s), Some(api));
    assert_eq!(s.projects[0].repositories[0].default_branch, None);
    assert!(readiness(&s.projects).values().all(|ready| *ready == Readiness::Ready));

    // A repository that is not in the project any more, or has no address to compare.
    let gone = WorkbenchAction::SetRepositoryFolder { project: project.clone(), repository: new_id(), folder: dir.0.clone() };
    assert!(w.perform(&mut s, &env(), &gone).is_err());
    w.perform(&mut s, &env(), &WorkbenchAction::AddFound { project: project.clone(), found: vec![FoundRepository { name: "web".into(), path: dir.0.join("web"), github: None, branch: None }] }).unwrap();
    let web = s.projects[0].repositories[1].id.clone();
    let action = WorkbenchAction::SetRepositoryFolder { project, repository: web, folder: clone_of(&dir, "web2", "https://github.com/acme/web.git") };
    assert!(w.perform(&mut s, &env(), &action).unwrap_err().contains("no GitHub address"));
}

#[test]
fn one_source_creates_a_complete_personal_project_or_nothing() {
    let dir = TempDir::new();
    let mut s = app().workbench;
    let mut w = services(&dir, &mut s);
    let missing = ProjectSource::Local(dir.0.join("gone"));
    assert!(w.perform(&mut s, &env(), &WorkbenchAction::CreateFrom { owner: Workspace::personal(), source: missing }).is_err());
    assert!(s.projects.is_empty());
    let path = clone_of(&dir, "My Checkout", "https://github.com/another/ignored.git");
    let local = ProjectSource::local(&format!("\"{}\"", path.display())).unwrap();
    w.perform(&mut s, &env(), &WorkbenchAction::CreateFrom { owner: Workspace::personal(), source: local }).unwrap();
    let remote = ProjectSource::github("https://github.com/Acme/Checkout.git?ref=test").unwrap();
    w.perform(&mut s, &env(), &WorkbenchAction::CreateFrom { owner: Workspace::personal(), source: remote }).unwrap();
    let _reloaded = services(&dir, &mut s);
    assert_eq!(s.projects.len(), 2);
    let local = s.projects.iter().find(|p| p.name == "My Checkout").unwrap();
    assert_eq!(local.workspace, PERSONAL_WORKSPACE);
    assert_eq!(local.board_repository, None);
    assert_eq!(local.repositories[0].path.as_ref(), Some(&path));
    assert_eq!(local.repositories[0].github, None);
    let remote = s.projects.iter().find(|p| p.name == "Checkout").unwrap();
    assert_eq!(remote.board_repository.as_deref(), Some("Acme/Checkout"));
    assert_eq!(remote.repositories[0].name, "Checkout");
    assert_eq!(remote.repositories[0].github, remote.board_repository);
    assert_eq!(remote.repositories[0].path, None);
}

#[test]
fn optional_project_tickets_only_go_to_the_selected_workspace() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &[]);
    let project = s.projects[0].id.clone();
    let card = w.new_ticket(&mut s, &project, "Fix tabs", "Keep focus").unwrap();
    assert_eq!(s.filter, Filter::Project(project.clone()));
    assert_eq!(card.repositories[0].repository_id, s.projects[0].repositories[0].id);
    assert!(card.meeting_id.is_none() && !card.approved());
    w.perform(&mut s, &env(), &WorkbenchAction::AddAddress { project: project.clone(), address: "acme/docs".into() }).unwrap();
    let another = w.new_ticket(&mut s, &project, "Pick folders later", "").unwrap();
    assert!(another.repositories.is_empty());
    let team = add_org(&mut w, &mut s, "acme", "alice");
    select(&mut w, &mut s, &team);
    assert!(w.new_ticket(&mut s, &project, "Wrong workspace", "").is_err());
    assert_eq!(s.all_tickets.len(), 2);
    assert!(s.tickets.is_empty());
}

#[test]
fn only_repository_links_are_valid_project_sources() {
    for address in ["https://github.com/Acme/API.git", "git@github.com:Acme/API.git", "github.com/Acme/API/", "Acme/API"] {
        assert_eq!(ProjectSource::github(address), Some(ProjectSource::Github("Acme/API".into())));
    }
    for address in ["", "https://gitlab.com/acme/wrong", "https://github.com/acme", "github.com/acme", "acme/API/issues", "file:///checkout"] {
        assert_eq!(ProjectSource::github(address), None, "{address}");
    }
    assert_eq!(ProjectSource::local("acme/checkout"), None);
}

#[test]
fn projects_that_could_not_be_read_are_one_notice_at_start_and_stay_in_the_file() {
    assert_eq!(unreadable_projects(1), "One project could not be read and was left as it is.");
    assert_eq!(unreadable_projects(3), "3 projects could not be read and were left as they are.");
    let dir = TempDir::new();
    let strange = serde_json::json!({ "id": "not-an-id", "name": 5, "kept": [1, 2] });
    let good = Project::new("Checkout");
    std::fs::write(dir.0.join("projects.json"), serde_json::json!({ "projects": [strange, good.clone(), good.clone()] }).to_string()).unwrap();
    let mut s = WorkbenchState::default();
    let mut w = services(&dir, &mut s);
    assert_eq!(w.problems, [unreadable_projects(2)]);
    assert_eq!(s.projects.len(), 1);
    // Changing the good one does not lose the others.
    w.perform(&mut s, &env(), &WorkbenchAction::RenameProject { id: good.id.clone(), name: "Renamed".into() }).unwrap();
    let file: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.0.join("projects.json")).unwrap()).unwrap();
    let projects = file["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 3);
    assert_eq!(projects[0]["name"], "Renamed");
    assert!(projects.iter().any(|p| p["kept"] == serde_json::json!([1, 2])));
    assert!(projects.iter().any(|p| p["name"] == "Checkout"), "the duplicate as it was read");
}

#[test]
fn a_card_can_be_approved_only_with_a_title_and_a_change_repository() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, m) = board(&dir, &mut s, &["With repository"]);
    w.finish_tickets(&mut s, &at(&m), None, false, Ok(vec![draft("Without", &[])]));
    let by = |s: &WorkbenchState, number: u64| s.tickets.iter().find(|t| t.number == number).unwrap().clone();
    assert!(by(&s, 1).can_approve());
    assert!(!by(&s, 2).can_approve(), "a card like this says Review and opens the ticket");
}

#[test]
fn projects_are_renamed_and_folders_saved_in_their_own_file() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &[]);
    let id = s.projects[0].id.clone();
    w.perform(&mut s, &env(), &WorkbenchAction::RenameProject { id: id.clone(), name: "Payments".into() }).unwrap();
    assert_eq!(s.projects[0].name, "Payments");
    assert!(w.perform(&mut s, &env(), &WorkbenchAction::RenameProject { id, name: "  ".into() }).is_err());
    assert_eq!(s.projects[0].name, "Payments");
    w.perform(&mut s, &env(), &WorkbenchAction::AddFolders(vec![dir.0.clone(), dir.0.clone()])).unwrap();
    assert_eq!(s.repo_folders, std::slice::from_ref(&dir.0));
    assert!(!dir.0.join("settings.json").exists(), "the main settings are not touched");
    // A shortcut the main settings took is named instead of a puzzling error.
    let clash = Env::from_iter([("HOTKEY".to_string(), "Alt+Shift+M".to_string())]);
    let e = w.perform(&mut s, &clash, &WorkbenchAction::AddFolders(vec![dir.0.join("more")])).unwrap_err();
    assert!(e.starts_with("The Meeting focus shortcut is already used"), "{e}");
}

// ---------- isolation ----------

/// Everything of the meeting assistant in the state, as text.
fn assistant(s: &AppState) -> String {
    format!(
        "{} {:?} {} {} {} {:?} {} {} {:?} {:?} {:?} {:?}",
        s.busy, s.overlay, s.overlay_visible, s.overlay_opacity, s.latest_reply, s.conversation, s.transcript, s.listening, s.session_started_at, s.chat_active, s.meetings, s.settings
    )
}

#[test]
fn no_workbench_action_changes_the_meeting_assistant() {
    let dir = TempDir::new();
    let mut s = app();
    s.busy = true;
    s.overlay.text = "Listening…".into();
    s.overlay_visible = true;
    s.session_started_at = Some(Instant::now() - Duration::from_secs(5));
    let before = assistant(&s);
    let (mut w, first) = board(&dir, &mut s.workbench, &["One", "Two"]);
    let project = s.workbench.projects[0].id.clone();
    let repository = s.workbench.projects[0].repositories[0].id.clone();
    let id = s.workbench.tickets[0].id.clone();
    let actions = [
        WorkbenchAction::ToggleFocus,
        WorkbenchAction::LeaveFocus,
        WorkbenchAction::SetFilter(Filter::NoProject),
        WorkbenchAction::CreateTickets { meeting: first.id.clone(), project: None, again: true },
        WorkbenchAction::CancelTickets,
        WorkbenchAction::EditTicket { id: id.clone(), edit: TicketEdit { title: Some("New".into()), ..Default::default() } },
        WorkbenchAction::ApproveTicket(id.clone()),
        WorkbenchAction::MoveTicket { id: id.clone(), status: TicketStatus::Review },
        WorkbenchAction::MoveTicket { id: id.clone(), status: TicketStatus::Todo },
        WorkbenchAction::DeleteTicket(id),
        WorkbenchAction::CreateProject("Other".into()),
        WorkbenchAction::RenameProject { id: project.clone(), name: "Renamed".into() },
        WorkbenchAction::SetBoardRepository { project: project.clone(), repository: None },
        WorkbenchAction::AddFound { project: project.clone(), found: vec![FoundRepository { name: "web".into(), path: dir.0.join("web"), github: None, branch: None }] },
        WorkbenchAction::AddAddress { project: project.clone(), address: "acme/more".into() },
        WorkbenchAction::RemoveRepository { project: project.clone(), repository },
        WorkbenchAction::RemoveProject(project),
        WorkbenchAction::FindRepositories,
        WorkbenchAction::ChooseFolder,
        WorkbenchAction::AddFolders(vec![dir.0.clone()]),
    ];
    for action in actions {
        let _ = w.perform(&mut s.workbench, &env(), &action);
        assert_eq!(assistant(&s), before, "{action:?}");
    }
    // Starting, stopping and finishing a ticket creation, and Meeting focus.
    let job = w.begin_tickets(&mut s.workbench, false, &env(), &first, None, true).unwrap().unwrap();
    assert_eq!(assistant(&s), before);
    w.cancel_tickets();
    w.finish_tickets(&mut s.workbench, &job.meeting, None, false, Ok(vec![draft("Three", &[])]));
    let _ = toggle_focus(&mut s);
    let _ = sync_focus(&mut s);
    let _ = hold(&mut s, Message::info("Held."));
    assert_eq!(assistant(&s), before);
}

/// The rules of `docs/WORKBENCH.md`, on the sources: workbench code has no way to the
/// assistant's working flag, its overlay, its runtime or its provider.
#[test]
fn workbench_sources_never_name_the_assistants_flag_overlay_or_runtime() {
    let sources = [("workbench.rs", include_str!("../workbench.rs")), ("board/mod.rs", include_str!("../ui/board/mod.rs")), ("board/card.rs", include_str!("../ui/board/card.rs")), ("board/conflict.rs", include_str!("../ui/board/conflict.rs")), ("board/near.rs", include_str!("../ui/board/near.rs")), ("board/owners.rs", include_str!("../ui/board/owners.rs")), ("board/publish.rs", include_str!("../ui/board/publish.rs")), ("board/ticket.rs", include_str!("../ui/board/ticket.rs")), ("projects.rs", include_str!("../ui/projects.rs")), ("github.rs", include_str!("../github.rs")), ("ui/github.rs", include_str!("../ui/github.rs"))];
    for (name, source) in sources {
        for needle in ["busy", "send_state", "overlay", "Overlay", "Status::Err", "svc()", "services.runtime", "s.runtime", "chat_cancel", "reset_provider", "dispose", "s.provider", "services.provider"] {
            assert!(!source.contains(needle), "{name} contains {needle}");
        }
    }
}

#[test]
fn titles_from_an_ai_become_one_plain_line() {
    assert_eq!(one_line("  Fix\r\n the\t\u{7}  bug "), "Fix the bug");
    let long = "word ".repeat(40);
    assert!(quoted(&long).chars().count() <= 63 && quoted(&long).ends_with("…”"));
}

#[test]
fn the_workbench_pages_have_no_em_dashes() {
    let sources = [include_str!("../workbench.rs"), include_str!("../ui/projects.rs"), include_str!("../github.rs"), include_str!("../ui/github.rs")];
    for source in sources {
        assert!(!source.contains(['\u{2014}', '\u{2013}']));
    }
    // And everything the new frame and its kit are made of.
    let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
    for folder in ["board", "kit", "shell"] {
        for file in std::fs::read_dir(ui.join(folder)).unwrap() {
            let path = file.unwrap().path();
            assert!(!std::fs::read_to_string(&path).unwrap().contains(['\u{2014}', '\u{2013}']), "{}", path.display());
        }
    }
}

// ---------- workspaces (step 2, part B) ----------

fn add_org(w: &mut WorkbenchServices, s: &mut WorkbenchState, login: &str, account: &str) -> String {
    w.perform(s, &env(), &WorkbenchAction::AddWorkspace { kind: WorkspaceKind::Organization, account: account.into(), login: login.into() }).unwrap();
    s.active_workspace.clone()
}

fn select(w: &mut WorkbenchServices, s: &mut WorkbenchState, id: &str) {
    w.perform(s, &env(), &WorkbenchAction::SelectWorkspace(id.into())).unwrap();
}

#[test]
fn a_first_project_binds_to_the_chosen_connection_even_when_another_is_active() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let mut w = services(&dir, &mut s);
    let acme = add_org(&mut w, &mut s, "acme", "alice");
    let other = add_org(&mut w, &mut s, "other", "bob");
    let owner = s.project_owner(&acme).unwrap();
    let create = |owner, url: &str| WorkbenchAction::CreateFrom {
        owner, source: ProjectSource::github(url).unwrap(),
    };
    assert!(w.perform(&mut s, &env(), &create(owner.clone(), "other/wrong")).is_err());
    let mut changed = owner.clone();
    changed.account = Some("bob".into());
    assert!(w.perform(&mut s, &env(), &create(changed, "acme/wrong")).is_err());
    assert!(s.all_projects.is_empty());
    assert_eq!(s.active_workspace, other);
    let action = create(owner.clone(), "Acme/Checkout");
    let file = w.workspaces.file();
    let original = std::fs::read(&file).unwrap();
    std::fs::write(&file, b"{}").unwrap();
    assert!(w.perform(&mut s, &env(), &action).is_err());
    assert!(s.all_projects.is_empty());
    assert_eq!(s.active_workspace, other);
    std::fs::write(&file, original).unwrap();
    let id = w.perform(&mut s, &env(), &action).unwrap().created_project.unwrap();
    let _reloaded = services(&dir, &mut s);
    assert_eq!(s.active_workspace, acme);
    assert_eq!(s.projects.len(), 1);
    assert!(s.can_reopen_project(&id, &owner));
    assert_eq!(s.projects[0].board_repository.as_deref(), Some("Acme/Checkout"));
}

#[test]
fn changing_the_visible_board_preserves_drafts_but_reassigning_the_meeting_blocks_them() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &["One"]);
    let owner = add_org(&mut w, &mut s, "acme", "alice");
    let m = meeting();
    let job = w.begin_tickets(&mut s, false, &env(), &m, None, false).unwrap().unwrap();
    select(&mut w, &mut s, PERSONAL_WORKSPACE);
    let saved = w.finish_tickets(&mut s, &job.meeting, None, false, Ok(vec![draft("Stays personal", &[])]));
    assert!(!saved.error);
    assert!(s.tickets.iter().any(|t| t.title == "Stays personal" && t.workspace == PERSONAL_WORKSPACE));

    let m = meeting();
    let job = w.begin_tickets(&mut s, false, &env(), &m, None, false).unwrap().unwrap();
    w.perform(&mut s, &env(), &WorkbenchAction::SetMeetingWorkspace {
        meeting: m.id.clone(), workspace: owner, confirmed: true,
    }).unwrap();
    let result = w.finish_tickets(&mut s, &job.meeting, None, false, Ok(vec![draft("Late", &[])]));
    assert!(result.error && result.text.contains("meeting account changed"));
    assert_eq!(s.meeting_count(&m.id), 0);
    assert!(s.working.is_none());
}

#[test]
fn a_saved_project_change_blocks_linking_and_new_or_pending_drafts() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &["One"]);
    let mut project = s.projects[0].clone();
    let m = meeting();
    assert!(w.can_link_meeting(&m.id, PERSONAL_WORKSPACE, Some(&project.id)));
    let job = w.begin_tickets(&mut s, false, &env(), &m, Some(&project.id), false).unwrap().unwrap();
    project.board_repository = Some("other/board".into());
    let mut external = ProjectStore::new(w.dir.clone());
    external.load().unwrap();
    external.save(project.clone()).unwrap();
    assert!(!w.can_link_meeting(&m.id, PERSONAL_WORKSPACE, Some(&project.id)));
    let result = w.finish_tickets(&mut s, &job.meeting, job.project.as_deref(), false, Ok(vec![draft("Late", &[])]));
    assert!(result.error && result.text.contains("destination changed"));
    assert_eq!(s.meeting_count(&m.id), 0);
    assert!(w.ticket_destination(&s, &m.id, Some(&project.id), false).is_err());
    assert!(w.can_link_meeting(&m.id, PERSONAL_WORKSPACE, None));
}

#[test]
fn switching_the_saved_owner_before_dispatch_or_completion_blocks_drafts() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &["One"]);
    let personal = s.projects[0].id.clone();
    let owner = add_org(&mut w, &mut s, "acme", "alice");
    let m = meeting();
    let job = w.begin_tickets(&mut s, false, &env(), &m, Some(&personal), false).unwrap().unwrap();
    let mut external = w.meeting_workspaces.clone();
    external.set(&m.id, &owner, &w.workspaces).unwrap();
    let result = w.finish_tickets(&mut s, &job.meeting, job.project.as_deref(), false, Ok(vec![draft("Late", &[])]));
    assert!(result.error && result.text.contains("meeting account changed"));
    assert_eq!(s.meeting_count(&m.id), 0);
    assert!(w.begin_tickets(&mut s, false, &env(), &m, Some(&personal), false).is_err());
    assert!(s.working.is_none());
    external.set(&m.id, PERSONAL_WORKSPACE, &w.workspaces).unwrap();
    assert!(w.ticket_destination(&s, &m.id, Some(&personal), false).is_ok());
}

#[test]
fn a_workspace_has_its_own_board_projects_and_count_and_the_choice_is_kept() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &["One", "Two"]);
    assert!(s.is_personal() && s.workspaces.len() == 1);
    assert_eq!((s.open_count(), s.projects.len()), (2, 1));
    let acme = add_org(&mut w, &mut s, "acme", "alice");
    // Adding switches to it; nothing of Personal shows here.
    assert!(!s.is_personal() && s.active().name == "acme");
    assert_eq!((s.tickets.len(), s.projects.len(), s.open_count(), s.all_tickets.len()), (0, 0, 0, 2));
    // A project made here is here only, and a filter of the other workspace is gone.
    s.filter = Filter::Project("x".into());
    w.perform(&mut s, &env(), &WorkbenchAction::CreateProject("Acme app".into())).unwrap();
    assert_eq!((s.projects[0].workspace.as_str(), s.filter.clone()), (acme.as_str(), Filter::All));
    assert_eq!(s.all_projects.len(), 2);
    // Back to Personal: its own project and count again.
    select(&mut w, &mut s, "personal");
    assert!(s.is_personal());
    assert_eq!((s.open_count(), s.projects.len(), s.projects[0].name.as_str()), (2, 1, "Checkout"));
    // Restart: the choice stays, and an old data folder without it is Personal.
    select(&mut w, &mut s, &acme);
    let mut again = WorkbenchState::default();
    let reopened = services(&dir, &mut again);
    assert_eq!((again.active_workspace.as_str(), again.projects.len()), (acme.as_str(), 1));
    drop(reopened);
    let fresh = TempDir::new();
    let mut none = WorkbenchState::default();
    let _ = services(&fresh, &mut none);
    assert!(none.is_personal() && none.workspaces.len() == 1);
}

#[test]
fn a_workspace_in_use_cannot_be_removed_and_removing_one_returns_to_personal() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let mut w = services(&dir, &mut s);
    let acme = add_org(&mut w, &mut s, "acme", "alice");
    w.perform(&mut s, &env(), &WorkbenchAction::CreateProject("Acme app".into())).unwrap();
    let refused = w.perform(&mut s, &env(), &WorkbenchAction::RemoveWorkspace(acme.clone())).unwrap_err();
    assert!(refused.contains("still used by 1 project(s)"), "{refused}");
    assert!(w.perform(&mut s, &env(), &WorkbenchAction::RemoveWorkspace("personal".into())).is_err());
    let project = s.projects[0].id.clone();
    w.perform(&mut s, &env(), &WorkbenchAction::RemoveProject(project)).unwrap();
    // A meeting of the workspace goes back to Personal with it.
    let m = new_id();
    w.meeting_workspaces.set(&m, &acme, &w.workspaces).unwrap();
    w.perform(&mut s, &env(), &WorkbenchAction::RemoveWorkspace(acme)).unwrap();
    assert!(s.is_personal() && s.workspaces.len() == 1);
    assert_eq!(w.meeting_workspaces.workspace_of(&m), "personal");
    assert!(w.settings.active_workspace.is_none());
}

#[test]
fn a_meeting_creates_tickets_in_its_own_workspace_and_changing_it_asks_when_tickets_exist() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &["One"]);
    let personal_project = s.projects[0].id.clone();
    let acme = add_org(&mut w, &mut s, "acme", "alice");
    w.perform(&mut s, &env(), &WorkbenchAction::CreateProject("Acme app".into())).unwrap();
    let acme_project = s.projects[0].id.clone();
    let m = meeting();
    assert_eq!(s.projects_in(&acme).len(), 1);
    let set = |w: &mut WorkbenchServices, s: &mut WorkbenchState, to: &str, confirmed| w.perform(s, &env(), &WorkbenchAction::SetMeetingWorkspace { meeting: m.id.clone(), workspace: to.into(), confirmed });
    assert!(set(&mut w, &mut s, &acme, false).is_ok());
    assert_eq!(s.meeting_workspace(&m.id), acme);
    // A project of another workspace is refused, one of its own is used.
    let refused = w.begin_tickets(&mut s, false, &env(), &m, Some(&personal_project), false).err().unwrap();
    assert!(refused.contains("belongs to another account"), "{refused}");
    let job = w.begin_tickets(&mut s, false, &env(), &m, Some(&acme_project), false).unwrap().unwrap();
    w.finish_tickets(&mut s, &job.meeting, job.project.as_deref(), false, Ok(vec![draft("In the organization", &[])]));
    assert_eq!((s.tickets.len(), s.tickets[0].workspace.as_str()), (1, acme.as_str()));
    // Without a project the tickets still go to the meeting's workspace.
    let other = meeting();
    w.perform(&mut s, &env(), &WorkbenchAction::SetMeetingWorkspace { meeting: other.id.clone(), workspace: acme.clone(), confirmed: false }).unwrap();
    w.finish_tickets(&mut s, &at(&other), None, false, Ok(vec![draft("No project", &[])]));
    assert!(s.tickets.iter().any(|t| t.title == "No project" && t.workspace == acme));
    // Changing the workspace of a meeting with tickets asks; the tickets stay.
    let asked = set(&mut w, &mut s, "personal", false).unwrap_err();
    assert!(asked.contains("already has 1 ticket") && asked.contains("stay where they are"), "{asked}");
    assert_eq!(s.meeting_workspace(&m.id), acme);
    set(&mut w, &mut s, "personal", true).unwrap();
    assert_eq!(s.meeting_workspace(&m.id), "personal");
    assert!(s.all_tickets.iter().any(|t| t.title == "In the organization" && t.workspace == acme));
    // A workspace that does not exist is refused.
    assert!(set(&mut w, &mut s, &new_id(), true).is_err());
}

#[test]
fn repositories_from_github_keep_their_role_tie_a_clone_and_are_added_once() {
    use commit_bird_core::workbench::RepositoryRole;
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let mut w = services(&dir, &mut s);
    add_org(&mut w, &mut s, "acme", "alice");
    w.perform(&mut s, &env(), &WorkbenchAction::CreateProject("Acme app".into())).unwrap();
    let project = s.projects[0].id.clone();
    let clone = clone_of(&dir, "api", "https://github.com/acme/api.git");
    let found = vec![FoundRepository { name: "api".into(), path: clone.clone(), github: Some("ACME/api".into()), branch: Some("main".into()) }];
    let rows = vec![
        RepoRow { full_name: "acme/api".into(), public: Some(false), role: RepositoryRole::Admin },
        RepoRow { full_name: "acme/oss-site".into(), public: Some(true), role: RepositoryRole::Read },
    ];
    let add = WorkbenchAction::AddGithub { project: project.clone(), rows: rows.clone(), found };
    w.perform(&mut s, &env(), &add).unwrap();
    let [api, site] = &s.projects[0].repositories[..] else { panic!("two repositories") };
    assert_eq!((api.github.as_deref(), api.path.as_ref(), api.readiness()), (Some("acme/api"), Some(&clone), Readiness::Ready));
    assert_eq!(api.access.as_ref().map(|a| (a.role.as_str(), a.public)), Some(("admin", Some(false))));
    assert!(site.path.is_none() && site.access.as_ref().is_some_and(|a| a.role == "read" && a.public == Some(true) && a.checked_at > 0));
    // The same again adds nothing.
    assert!(w.perform(&mut s, &env(), &add).unwrap_err().contains("already in this project"));
    // A refresh updates the cached role and its time, and leaves the others alone.
    let before = s.projects[0].repositories[1].access.clone();
    let mut access = BTreeMap::new();
    access.insert("acme/api".to_string(), RepoRow { full_name: "acme/api".into(), public: Some(false), role: RepositoryRole::Triage });
    w.keep_access(&mut s, &project, &access).unwrap();
    assert_eq!(s.projects[0].repositories[0].access.as_ref().unwrap().role, "triage");
    assert_eq!(s.projects[0].repositories[1].access, before);
    // A reload from disk has the cache.
    let mut again = WorkbenchState::default();
    let _ = services(&dir, &mut again);
    assert_eq!(again.projects[0].repositories[0].access.as_ref().unwrap().role, "triage");
}

#[test]
fn archive_selection_is_explicit_and_independent_of_the_board() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let mut w = services(&dir, &mut s);
    let (a, b) = (new_id(), new_id());
    let ids = || [a.as_str(), b.as_str()].into_iter();
    let personal = Workspace::personal();
    assert_eq!(s.archive_owner(None), Some(personal.clone()));
    let acme = add_org(&mut w, &mut s, "acme", "alice");
    w.meeting_workspaces.set(&a, &acme, &w.workspaces).unwrap();
    w.publish(&mut s);
    let account = s.workspace(&acme);
    assert_eq!(s.archive_group(None, ids()), ArchiveSource::Unselected);
    let chosen = s.archive_group(Some(&account), ids());
    assert_eq!(chosen, ArchiveSource::Group { owner: account.clone(), ids: vec![a.clone()] });
    assert!(w.verify_archive_group(&account, std::slice::from_ref(&a)));
    select(&mut w, &mut s, "personal");
    assert_eq!(s.archive_group(None, ids()), ArchiveSource::Unselected);
    assert_eq!(s.archive_group(Some(&account), ids()), chosen);
    assert_eq!(s.archive_group(Some(&personal), ids()), ArchiveSource::Group { owner: personal.clone(), ids: vec![b.clone()] });
    assert!(!w.verify_archive_group(&personal, &[a, b]));
    let mut stale = account;
    stale.account = Some("bob".into());
    assert_eq!(s.archive_owner(Some(&stale)), None);
    s.archive_links_unavailable = true;
    assert_eq!(s.archive_owner(Some(&personal)), None);
}

#[test]
fn the_real_cli_cannot_be_reached_from_the_services_of_a_test_or_a_data_folder() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let w = services(&dir, &mut s);
    // The services start with no program; only the store sets one, by the rule of `github::locate`.
    assert!(w.gh_program.is_none() && !s.github.program);
    assert_eq!(github::locate(true, None, || panic!("looked for the real gh")), None);
}

#[test]
fn ask_ai_reads_at_most_eight_meetings_of_its_scope_in_the_order_given() {
    let listed: Vec<String> = (0..12).map(|i| format!("m{i}")).collect();
    // No scope: the first eight, as before.
    let all = ask_pick(listed.clone(), String::as_str, None);
    assert_eq!(all, &listed[..8]);
    // The scope comes before the cap: odd ones are in another workspace.
    let even = |m: &str| m[1..].parse::<u32>().unwrap() % 2 == 0;
    let picked = ask_pick(listed.clone(), String::as_str, Some(&even));
    assert_eq!(picked, ["m0", "m2", "m4", "m6", "m8", "m10"]);
    // Many in scope: still eight, still in order.
    let most = |m: &str| m != "m1";
    assert_eq!(ask_pick(listed, String::as_str, Some(&most)), ["m0", "m2", "m3", "m4", "m5", "m6", "m7", "m8"]);
}

// ---------- shared tickets ----------

mod sharing {
    use core::prelude::v1::test;

    use commit_bird_core::workbench::sharing::{IssueOptions, to_issue};
    use commit_bird_core::workbench::{IgnoredIssues, Project, RepoPurpose, Repository, Ticket, TicketRepository, TicketStatus, TicketStore, new_id};
    use serde_json::{Value, json};

    use super::TempDir;
    use crate::workbench::shared::{ReadSummary, merge_issues, poll_interval};

    const BOARD: &str = "acme/board";

    fn project() -> Project {
        let mut p = Project::new("Platform");
        p.board_repository = Some(BOARD.into());
        let mut api = Repository::new("api");
        api.github = Some("acme/api".into());
        p.repositories.push(api);
        p
    }

    /// A draft of another person's PC, published as the issue GitHub would hold.
    fn issue_for(title: &str, number: u64, state: &str) -> (Ticket, Value) {
        let dir = TempDir::new();
        let mut store = TicketStore::new(dir.0.clone());
        let meeting = commit_bird_core::workbench::MeetingRef { id: new_id(), title: "M".into() };
        let draft = commit_bird_core::workbench::DraftTicket { title: title.into(), description: "Body".into(), acceptance: vec!["Works".into()], questions: vec![], excerpt: String::new(), repository_ids: vec![new_id()], owner: None };
        let ticket = store.add_drafts(&meeting, None, &[draft]).unwrap().remove(0);
        let content = to_issue(&ticket, &IssueOptions { repositories: vec![("acme/api".into(), RepoPurpose::Change)], project: "Platform".into(), include_excerpt: false }).unwrap();
        let labels: Vec<Value> = content.labels.iter().map(|l| json!({"name": l})).collect();
        let issue = json!({"number": number, "title": content.title, "body": content.body, "state": state, "labels": labels, "assignees": [], "updated_at": "2026-01-01T00:00:01Z"});
        (ticket, issue)
    }

    struct Setup {
        dir: TempDir,
        store: TicketStore,
        ignored: IgnoredIssues,
        projects: Vec<Project>,
    }

    fn setup() -> Setup {
        let dir = TempDir::new();
        Setup { store: TicketStore::new(dir.0.clone()), ignored: IgnoredIssues::new(dir.0.clone()), projects: vec![project()], dir }
    }

    fn read(s: &mut Setup, issues: &[Value], complete: bool) -> ReadSummary {
        merge_issues(&mut s.store, &s.ignored, &s.projects, "personal", BOARD, issues, complete).unwrap()
    }

    #[test]
    fn issues_become_shared_tickets_of_the_project_with_the_board_and_are_not_made_twice() {
        let mut s = setup();
        let (_, one) = issue_for("First", 1, "open");
        let (_, two) = issue_for("Second", 2, "closed");
        let other = json!({"number": 3, "title": "not ours", "body": "x", "labels": [{"name": "bug"}], "state": "open"});
        let summary = read(&mut s, &[one.clone(), two.clone(), other], true);
        assert_eq!((summary.imported, summary.updated), (2, 0));
        let tickets = s.store.list();
        assert_eq!(tickets.len(), 2);
        let first = tickets.iter().find(|t| t.title == "First").unwrap();
        assert_eq!((first.project_id.as_deref(), first.remote.as_ref().unwrap().number, first.approved(), first.status), (Some(s.projects[0].id.as_str()), 1, false, TicketStatus::Todo));
        // The repository named in the issue is the project's, by its GitHub address.
        assert_eq!(first.repositories, [TicketRepository { repository_id: s.projects[0].repositories[0].id.clone(), purpose: RepoPurpose::Change }]);
        assert_eq!(tickets.iter().find(|t| t.title == "Second").unwrap().status, TicketStatus::Done);
        // Reading again changes nothing.
        let again = read(&mut s, &[one, two], true);
        assert_eq!((again.imported, again.updated, again.conflicts, again.gone), (0, 0, 0, 0));
        assert_eq!(s.store.list().len(), 2);
    }

    #[test]
    fn a_project_without_that_board_imports_nothing() {
        let mut s = setup();
        s.projects[0].board_repository = Some("acme/other".into());
        let (_, one) = issue_for("First", 1, "open");
        assert_eq!(read(&mut s, &[one], true).imported, 0);
        assert!(s.store.list().is_empty());
    }

    #[test]
    fn a_change_on_github_is_taken_and_loses_the_approval_and_both_changed_is_a_conflict() {
        let mut s = setup();
        let (_, one) = issue_for("First", 1, "open");
        read(&mut s, std::slice::from_ref(&one), true);
        let id = s.store.list()[0].id.clone();
        // The column moved there.
        let mut moved = one.clone();
        moved["labels"] = json!([{"name": "commit-bird"}, {"name": "commit-bird: review"}]);
        let summary = read(&mut s, std::slice::from_ref(&moved), true);
        assert_eq!(summary.updated, 1);
        let t = s.store.get(&id).unwrap();
        assert_eq!((t.status, t.revision, t.approved()), (TicketStatus::Review, 2, false));
        // A local edit and a different remote change: a conflict, nothing silent.
        s.store.edit(&id, commit_bird_core::workbench::TicketEdit { title: Some("Mine".into()), ..Default::default() }).unwrap();
        let mut theirs = moved.clone();
        theirs["labels"] = json!([{"name": "commit-bird"}, {"name": "commit-bird: in progress"}]);
        let summary = read(&mut s, std::slice::from_ref(&theirs), true);
        assert_eq!(summary.conflicts, 1);
        let t = s.store.get(&id).unwrap();
        assert_eq!(t.title, "Mine");
        assert_eq!(t.remote.as_ref().unwrap().theirs.as_ref().unwrap().status, TicketStatus::InProgress);
        // Reading the same again is not a second conflict.
        assert_eq!(read(&mut s, &[theirs], true).conflicts, 0);
    }

    #[test]
    fn a_missing_issue_keeps_its_copy_and_says_so_only_when_everything_was_read() {
        let mut s = setup();
        let (_, one) = issue_for("First", 1, "open");
        read(&mut s, &[one], true);
        assert_eq!(read(&mut s, &[], false).gone, 0, "more pages exist: cannot tell");
        assert!(!s.store.list()[0].remote.as_ref().unwrap().gone);
        assert_eq!(read(&mut s, &[], true).gone, 1);
        let t = &s.store.list()[0];
        assert!(t.remote.as_ref().unwrap().gone && t.title == "First", "nothing is deleted automatically");
    }

    #[test]
    fn an_issue_of_an_unrecorded_publish_is_linked_and_a_stopped_one_is_not_brought_back() {
        let mut s = setup();
        let (draft, one) = issue_for("First", 1, "open");
        // The ticket exists here as a draft with the id the issue carries (the publish was not recorded).
        let dir = s.dir.0.clone();
        std::fs::create_dir_all(dir.join("tickets")).unwrap();
        std::fs::write(dir.join("tickets").join(format!("{}.json", draft.id)), serde_json::to_string(&draft).unwrap()).unwrap();
        s.store.load().unwrap();
        let summary = read(&mut s, std::slice::from_ref(&one), true);
        assert_eq!((summary.linked, summary.imported), (1, 0));
        assert_eq!(s.store.list().len(), 1);
        assert_eq!(s.store.list()[0].remote.as_ref().unwrap().number, 1);
        // Stopped: it is not read in again.
        let (_, two) = issue_for("Second", 2, "open");
        s.ignored.add(BOARD, 2).unwrap();
        assert_eq!(read(&mut s, &[one, two], true).imported, 0);
    }

    #[test]
    fn the_periodic_read_has_its_own_interval_only_under_automation() {
        // Without COMMIT_BIRD_AUTOMATION the interval is the one of the rules: 60 seconds.
        if std::env::var_os("COMMIT_BIRD_AUTOMATION").is_none() {
            assert_eq!(poll_interval(), 60_000);
        }
    }
}

#[test]
fn sharing_actions_are_told_apart_from_local_ones() {
    use commit_bird_core::workbench::TicketStatus;
    let w = WorkbenchState::default();
    for action in [WorkbenchAction::RefreshBoard, WorkbenchAction::PublishConfirm, WorkbenchAction::RemoveHidden, WorkbenchAction::OpenPublish { ids: vec![] }] {
        assert!(action.is_sharing(&w));
    }
    // A move or a delete of a ticket that is not shared stays a local change.
    assert!(!WorkbenchAction::MoveTicket { id: new_id(), status: TicketStatus::Review }.is_sharing(&w));
    assert!(!WorkbenchAction::DeleteTicket(new_id()).is_sharing(&w));
}

mod people {
    use core::prelude::v1::test;

    use commit_bird_core::workbench::{Project, Repository, WorkspaceKind};

    use super::TempDir;
    use crate::people::{InviteDialog, Note, People, PeopleState, Place, Rows, Seats, Team, ready_for_shot, repositories};
    use crate::workbench::people::{can_confirm, prune};
    use crate::workbench::{WorkbenchAction, WorkbenchServices, WorkbenchState};

    fn read() -> People {
        People { place: Place::Organization("acme".into()), account: "alice".into(), may_invite: true, people: Ok(Rows { rows: Vec::new(), more: false }), pending: Some(Ok(Rows { rows: Vec::new(), more: false })), teams: Ok(Rows { rows: Vec::new(), more: false }), public: None, org_owned: None }
    }

    fn dialog(workspace: &str, understood: bool) -> InviteDialog {
        InviteDialog { workspace: workspace.into(), ready: ready_for_shot("acme", "alice", "dave", Team { id: 1, name: "T".into() }, Seats::Unknown), understood }
    }

    #[test]
    fn a_panel_sends_only_with_the_tick_and_only_in_its_workspace() {
        assert!(can_confirm(&dialog("w1", false), "w1").unwrap_err().contains("Tick"));
        assert!(can_confirm(&dialog("w1", true), "w2").unwrap_err().contains("Nothing was sent"));
        assert!(can_confirm(&dialog("w1", false), "w2").is_err());
        assert_eq!(can_confirm(&dialog("w1", true), "w1"), Ok(()));
    }

    #[test]
    fn the_repositories_to_choose_from_are_those_of_the_projects() {
        let mut w = WorkbenchState::default();
        let mut project = Project::new("P");
        for (name, github) in [("a", Some("octo/lib")), ("b", Some("OCTO/LIB")), ("c", None), ("d", Some("octo/api"))] {
            let mut r = Repository::new(name);
            r.github = github.map(Into::into);
            project.repositories.push(r);
        }
        project.board_repository = Some("octo/board".into());
        w.projects = std::sync::Arc::new(vec![project]);
        assert_eq!(repositories(&w), ["octo/api", "octo/board", "octo/lib"]);
        // A chosen repository that is gone from the projects is forgotten, with what was read.
        w.people = PeopleState { repository: "octo/lib".into(), people: Some(read()), ..Default::default() };
        prune(&mut w);
        assert!(w.people.people.is_some());
        w.projects = std::sync::Arc::new(Vec::new());
        prune(&mut w);
        assert!(w.people.repository.is_empty() && w.people.people.is_none());
    }

    #[test]
    fn another_workspace_keeps_nothing_of_the_people_and_panels_of_the_last_one() {
        let dir = TempDir::new();
        let mut w = WorkbenchServices::new(dir.0.clone());
        let mut state = WorkbenchState::default();
        let env = commit_bird_core::Env::new();
        let add = |login: &str, kind| WorkbenchAction::AddWorkspace { kind, account: "alice".into(), login: login.into() };
        w.perform(&mut state, &env, &add("acme", WorkspaceKind::Organization)).unwrap();
        state.people = PeopleState { people: Some(read()), dialog: Some(dialog(&state.active_workspace, true)), note: Some(Note::info("x")), sent: 2, ..Default::default() };
        // A change in the same workspace keeps them.
        w.perform(&mut state, &env, &WorkbenchAction::CreateProject("P".into())).unwrap();
        assert!(state.people.dialog.is_some() && state.people.people.is_some());
        w.perform(&mut state, &env, &WorkbenchAction::SelectWorkspace("personal".into())).unwrap();
        assert!(state.people.dialog.is_none() && state.people.people.is_none() && state.people.note.is_none());
        // Nothing of it is written to the data folder.
        for entry in std::fs::read_dir(&dir.0).unwrap().flatten() {
            let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
            assert!(!text.contains("mayInvite") && !text.contains("invitation"), "{:?}", entry.path());
        }
    }

    #[test]
    fn people_actions_are_their_own_and_never_change_stored_data() {
        use commit_bird_platform::gh::Permission;
        let actions = [
            WorkbenchAction::LoadPeople,
            WorkbenchAction::ChoosePeopleRepository("a/b".into()),
            WorkbenchAction::OpenInvite { who: "dave".into(), team: None, permission: Permission::Read },
            WorkbenchAction::InviteUnderstood(true),
            WorkbenchAction::InviteCancel,
            WorkbenchAction::InviteConfirm,
            WorkbenchAction::OpenCancelInvitation(1),
            WorkbenchAction::KeepInvitation,
            WorkbenchAction::CancelInvitationConfirm,
        ];
        for action in &actions {
            assert!(action.is_people() && !action.is_sharing(&WorkbenchState::default()), "{action:?}");
        }
        for action in [WorkbenchAction::RefreshBoard, WorkbenchAction::GhConnect, WorkbenchAction::PublishConfirm, WorkbenchAction::ToggleFocus] {
            assert!(!action.is_people(), "{action:?}");
        }
        // No busy flag, no shared runtime, no repeated write in the code of the section.
        let code = include_str!("people.rs");
        for banned in [".busy", "send_state", "services.runtime", "loop {", "while ", "timer("] {
            assert!(!code.contains(banned), "{banned}");
        }
        assert_eq!((code.matches("people::invite(").count(), code.matches("people::cancel_invitation(").count()), (1, 1));
    }
}

#[test]
fn the_branches_of_a_ticket_are_its_own() {
    let refs = |names: &[&str]| serde_json::Value::Array(names.iter().map(|n| serde_json::json!({"ref": n})).collect());
    let found = shared::ticket_branches(
        &refs(&["refs/heads/ticket-1", "refs/heads/ticket-1-speed-up", "refs/heads/ticket-12-other", "refs/heads/ticket-1x", "refs/heads/ticket-1-Upper <b>", "refs/tags/ticket-1-a", "ticket-1-b"]),
        1,
    );
    assert_eq!(found, ["ticket-1", "ticket-1-speed-up"]);
    for other in [serde_json::Value::Null, serde_json::json!({"message": "Not Found"}), serde_json::json!([]), serde_json::json!([{"ref": 5}, {}])] {
        assert!(shared::ticket_branches(&other, 1).is_empty());
    }
}

#[test]
fn a_partial_settings_update_preserves_the_meeting_detection_opt_out() {
    let saved = WorkbenchSettings { meeting_detection: Some(false), meeting_exclusions: Some(128), ..Default::default() };
    assert_eq!(with_stored(WorkbenchSettings::default(), &saved).meeting_exclusions,Some(128));
    let cleared = WorkbenchSettings { meeting_exclusions: Some(0), ..Default::default() };
    assert_eq!(with_stored(cleared, &saved).meeting_exclusions,Some(0));
    assert_eq!(with_stored(WorkbenchSettings::default(), &saved).meeting_detection, Some(false));
    let enabled = WorkbenchSettings { meeting_detection: Some(true), ..Default::default() };
    assert_eq!(with_stored(enabled, &saved).meeting_detection, Some(true));
}

#[test]
fn a_form_without_the_sessions_folder_keeps_the_stored_one() {
    let folder = std::env::temp_dir().join("code sessions");
    let form = |folder: Option<PathBuf>| WorkbenchSettings { sessions_folder: folder, ..WorkbenchSettings::default() };
    let stored = WorkbenchSettings { active_workspace: Some(new_id()), ..form(Some(folder.clone())) };
    let saved = with_stored(form(None), &stored);
    assert_eq!((saved.sessions_folder, saved.active_workspace), (Some(folder), stored.active_workspace.clone()));
    let other = std::env::temp_dir().join("elsewhere");
    assert_eq!(with_stored(form(Some(other.clone())), &stored).sessions_folder, Some(other));
    let chosen = WorkbenchSettings { shell: Some("cmd".into()), code_cli: Some("codex".into()), review_cli: Some("claude".into()), ..form(None) };
    assert_eq!(with_stored(form(None), &chosen), chosen);
    // Off is a choice too, and a form that does not know it keeps what is stored.
    let pairs = |on: Option<bool>| WorkbenchSettings { pair_programming: on, ..form(None) };
    assert!(!WorkbenchSettings::default().pairs() && with_stored(form(None), &pairs(Some(true))).pairs() && !with_stored(pairs(Some(false)), &pairs(Some(true))).pairs());
    // An empty path clears it when the settings are checked.
    assert_eq!(with_stored(form(Some(PathBuf::new())), &stored).validate(&Env::new()).unwrap().sessions_folder, None);
}

#[test]
fn an_empty_value_of_the_form_clears_a_stored_one_and_a_missing_one_keeps_it() {
    let dir = TempDir::new();
    let mut store = store_with(&dir);
    let stored = WorkbenchSettings { sessions_folder: Some(dir.0.join("mc")), shell: Some("cmd".into()), code_cli: Some("codex".into()), review_cli: Some("claude".into()), ..WorkbenchSettings::default() };
    store.workbench.as_mut().unwrap().settings = stored.clone();
    let checked = |form: WorkbenchSettings| store.check_workbench_settings(Some(form), &Env::new()).unwrap().unwrap();
    assert_eq!(checked(WorkbenchSettings::default()), stored);
    let empty = || Some(String::new());
    let cleared = checked(WorkbenchSettings { sessions_folder: Some(PathBuf::new()), shell: empty(), code_cli: empty(), review_cli: empty(), ..WorkbenchSettings::default() });
    assert_eq!(cleared, WorkbenchSettings::default());
}

// ---------- draft tickets by themselves ----------

/// A meeting that is long enough, saved in this run.
fn long_meeting(title: &str) -> Meeting {
    Meeting { title: title.into(), transcript: "We will repair the login on Friday. ".repeat(20), ..meeting() }
}

/// A workspace with a project that gets the tickets of its meetings.
fn chosen(dir: &TempDir, s: &mut WorkbenchState) -> (WorkbenchServices, String) {
    let (mut w, _) = board(dir, s, &["One"]);
    let project = s.projects[0].id.clone();
    w.set_auto_project(s, &env(), None, Some(&project)).unwrap();
    assert_eq!(s.auto_project().map(|p| p.id.clone()), Some(project.clone()));
    (w, project)
}

#[test]
fn a_meeting_asks_for_tickets_only_with_a_project_and_enough_words() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, _) = board(&dir, &mut s, &["One"]);
    let long = long_meeting("Weekly sync");
    assert_eq!(w.plan_auto(&mut s, &long, None), Ok(None), "nothing is chosen at first");
    let project = s.projects[0].id.clone();
    w.set_auto_project(&mut s, &env(), None, Some(&project)).unwrap();
    assert!(w.plan_auto(&mut s, &long, None).unwrap().is_some());
    assert_eq!(w.plan_auto(&mut s, &meeting(), None), Ok(None), "a few words hold no work");
    // The choice is kept, and a settings form does not know it.
    let mut again = WorkbenchState::default();
    let mut other = services(&dir, &mut again);
    assert_eq!(again.auto_project().map(|p| p.id.clone()), Some(project.clone()));
    assert_eq!(with_stored(WorkbenchSettings::default(), &again.settings).auto_tickets, again.settings.auto_tickets);
    // Without the project, and after taking the choice back, there is nothing to do.
    assert!(other.set_auto_project(&mut again, &env(), None, Some(&new_id())).is_err());
    other.set_auto_project(&mut again, &env(), None, None).unwrap();
    assert!(again.auto_project().is_none());
    w.perform(&mut s, &env(), &WorkbenchAction::RemoveProject(project)).unwrap();
    assert_eq!(w.plan_auto(&mut s, &long, None), Ok(None));
}

#[test]
fn automatic_tickets_wait_for_focus_and_for_each_other() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, project) = chosen(&dir, &mut s);
    let (first, second, gone) = (long_meeting("First"), long_meeting("Second"), long_meeting("Gone"));
    let find = |id: &str| [&first, &second].into_iter().find(|m| m.id == id).cloned();
    for m in [&gone, &first, &second] {
        let plan = w.plan_auto(&mut s, m, None).unwrap().unwrap();
        w.auto.push_back(plan);
    }
    s.last_project = Some(None);
    // Meeting focus, then a creation a person started: they wait.
    assert!(w.next_auto(&mut s, true, &env(), find).is_none());
    let by_hand = w.begin_tickets(&mut s, false, &env(), &meeting(), None, false).unwrap().unwrap();
    assert!(w.next_auto(&mut s, false, &env(), find).is_none());
    assert_eq!(w.auto.len(), 3);
    assert_eq!(w.finish_tickets(&mut s, &by_hand.meeting, None, false, Ok(vec![draft("By hand", &[])])).text, "1 ticket created from “Weekly product sync”.");
    // The one that was deleted is passed over. One at a time.
    let job = w.next_auto(&mut s, false, &env(), find).unwrap().ok().unwrap();
    assert_eq!((job.meeting.id.as_str(), job.project.as_deref()), (first.id.as_str(), Some(project.as_str())));
    assert!(w.next_auto(&mut s, false, &env(), find).is_none());
    assert_eq!(s.last_project, Some(None), "the choice a person made in the dialog stays");
    // A reset of the provider (saved settings) while it runs changes nothing for what arrives.
    w.provider = None;
    let message = w.finish_tickets(&mut s, &job.meeting, job.project.as_deref(), false, Ok(vec![draft("A", &[]), draft("B", &[]), draft("C", &[])]));
    assert_eq!((message.text.as_str(), message.link), ("3 draft tickets from “First” are on the Board.", Some(Page::Board)));
    assert!(s.all_tickets.iter().filter(|t| t.meeting_id.as_deref() == Some(first.id.as_str())).all(|t| t.status == TicketStatus::Todo && t.approval.is_none() && !t.is_shared()));
    let job = w.next_auto(&mut s, false, &env(), find).unwrap().ok().unwrap();
    assert_eq!(w.finish_tickets(&mut s, &job.meeting, job.project.as_deref(), false, Ok(Vec::new())).text, "No tickets came out of “Second”.");
    assert!(w.next_auto(&mut s, false, &env(), find).is_none() && w.auto.is_empty());
}

#[test]
fn automatic_tickets_are_never_made_twice_and_say_once_why_they_failed() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, project) = chosen(&dir, &mut s);
    let m = long_meeting("Weekly sync");
    let find = |id: &str| (id == m.id).then(|| m.clone());
    let wait = |w: &mut WorkbenchServices, s: &mut WorkbenchState| {
        let plan = w.plan_auto(s, &m, None).unwrap().unwrap();
        w.auto.push_back(plan);
    };
    // Without a key.
    wait(&mut w, &mut s);
    let (_, failed) = w.next_auto(&mut s, false, &Env::new(), find).unwrap().err().unwrap();
    assert!(failed.error && failed.text == "Could not create tickets from “Weekly sync”. Add your AI provider key in Settings.", "{}", failed.text);
    assert!(w.next_auto(&mut s, false, &env(), find).is_none(), "it is not tried again by itself");
    // The service failed.
    wait(&mut w, &mut s);
    let job = w.next_auto(&mut s, false, &env(), find).unwrap().ok().unwrap();
    assert_eq!(w.finish_tickets(&mut s, &job.meeting, job.project.as_deref(), false, Err("Request timed out.".into())).text, "Could not create tickets from “Weekly sync”. Request timed out.");
    // Somebody made them by hand in the meantime.
    wait(&mut w, &mut s);
    w.finish_tickets(&mut s, &at(&m), Some(&project), false, Ok(vec![draft("By hand", &[])]));
    assert!(w.next_auto(&mut s, false, &env(), find).is_none());
    assert_eq!(s.meeting_count(&m.id), 1);
    // The project was removed before its turn.
    let other = long_meeting("Other");
    let plan = w.plan_auto(&mut s, &other, None).unwrap().unwrap();
    w.auto.push_back(plan);
    w.perform(&mut s, &env(), &WorkbenchAction::RemoveProject(project)).unwrap();
    let (_, failed) = w.next_auto(&mut s, false, &env(), |_| Some(other.clone())).unwrap().err().unwrap();
    assert_eq!(failed.text, "Could not create tickets from “Other”. Its project was removed.");
}

#[test]
fn a_meeting_with_automatic_tickets_goes_to_the_workspace_of_the_project() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let (mut w, personal) = chosen(&dir, &mut s);
    let id = add_org(&mut w, &mut s, "acme", "alice");
    select(&mut w, &mut s, &id);
    let m = long_meeting("Weekly sync");
    assert_eq!(w.plan_auto(&mut s, &m, None), Ok(None), "each workspace has its own choice");
    assert_eq!(s.meeting_workspace(&m.id), id, "no ticket project still saves to the selected workspace");
    assert!(w.set_auto_project(&mut s, &env(), None, Some(&personal)).is_err());
    w.perform(&mut s, &env(), &WorkbenchAction::CreateProject("Shop".into())).unwrap();
    let project = s.projects[0].id.clone();
    w.set_auto_project(&mut s, &env(), None, Some(&project)).unwrap();
    let plan = w.plan_auto(&mut s, &m, None).unwrap().unwrap();
    assert_eq!(s.meeting_workspace(&m.id), id);
    // Another workspace is open when its turn comes.
    select(&mut w, &mut s, "personal");
    w.auto.push_back(plan);
    let job = w.next_auto(&mut s, false, &env(), |_| Some(m.clone())).unwrap().ok().unwrap();
    w.finish_tickets(&mut s, &job.meeting, job.project.as_deref(), false, Ok(vec![draft("A", &[])]));
    let made = s.all_tickets.iter().find(|t| t.meeting_id.as_deref() == Some(m.id.as_str())).unwrap();
    assert_eq!((made.workspace.as_str(), made.project_id.as_deref()), (id.as_str(), Some(project.as_str())));
    // No mapping (for example an existing Personal meeting) still means Personal.
    assert_eq!(s.meeting_workspace(&new_id()), "personal");
    // A room has a workspace of its own, whichever one is open: its project, and no other, counts.
    let (room, personal_room) = (long_meeting("In a room"), long_meeting("In a personal room"));
    assert_eq!(w.plan_auto(&mut s, &room, Some(&id)).unwrap().unwrap().project, project);
    assert_eq!(s.meeting_workspace(&room.id), id);
    assert!(w.set_auto_project(&mut s, &env(), Some(&id), Some(&personal)).is_err());
    w.set_auto_project(&mut s, &env(), Some(&id), None).unwrap();
    assert_eq!(w.plan_auto(&mut s, &long_meeting("Later"), Some(&id)), Ok(None));
    assert_eq!(w.plan_auto(&mut s, &personal_room, Some("personal")).unwrap().unwrap().project, personal, "the other workspace keeps its choice");
    // Without tickets the meeting still goes to the workspace of the room.
    let quiet = long_meeting("Quiet");
    assert_eq!(w.plan_auto(&mut s, &quiet, Some(&id)), Ok(None));
    assert_eq!(s.meeting_workspace(&quiet.id), id);
}

#[test]
fn a_short_meeting_keeps_its_starting_workspace_even_when_the_board_changes() {
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let mut w = services(&dir, &mut s);
    let org = add_org(&mut w, &mut s, "acme", "alice");
    select(&mut w, &mut s, &org);
    w.perform(&mut s, &env(), &WorkbenchAction::CreateProject("Shop".into())).unwrap();
    let project = s.projects[0].id.clone();
    w.set_auto_project(&mut s, &env(), None, Some(&project)).unwrap();
    s.listening_workspace = Some(s.active().id);
    select(&mut w, &mut s, "personal");
    assert_eq!(s.listening_destination().id, org);
    assert!(w.perform(&mut s, &env(), &WorkbenchAction::RemoveWorkspace(org.clone())).is_err());
    let mut m = long_meeting("Short");
    m.transcript = "One decision.".into();
    let pinned = s.listening_destination().id;
    assert_eq!(w.plan_auto(&mut s, &m, Some(&pinned)), Ok(None));
    assert_eq!(s.meeting_workspace(&m.id), org);
    let mut reopened = WorkbenchState::default();
    let _reloaded = services(&dir, &mut reopened);
    assert_eq!(reopened.meeting_workspace(&m.id), org);
    assert_eq!(reopened.listening_destination().id, "personal");
    assert!(reopened.needs_destination());
    assert!(reopened.meeting_project().is_none());
}

#[test]
fn the_names_of_a_meeting_are_kept_sent_and_forgotten() {
    use commit_bird_core::workbench::meetings::Source;
    let dir = TempDir::new();
    let mut s = WorkbenchState::default();
    let mut w = services(&dir, &mut s);
    let m = long_meeting("Weekly sync");
    assert!(s.speakers(&m.id).is_empty());
    let speakers = vec![Speaker { name: "Priya".into(), login: None }];
    w.keep_extras(&mut s, &m.id, Some(MeetingExtras { source: Source::Import, speakers })).unwrap();
    let mut again = WorkbenchState::default();
    let mut w = services(&dir, &mut again);
    let job = w.begin_tickets(&mut again, false, &env(), &m, None, false).unwrap().unwrap();
    assert_eq!(job.input.speakers, ["Priya"]);
    let owned = DraftTicket { owner: Some("Priya".into()), ..draft("Repair", &[]) };
    w.finish_tickets(&mut again, &job.meeting, None, false, Ok(vec![owned, draft("Other", &[])]));
    let owners: Vec<_> = again.tickets.iter().map(|t| t.suggested_owner.as_deref()).collect();
    assert!(owners.contains(&Some("Priya")) && owners.contains(&None), "{owners:?}");
    assert!(again.tickets.iter().all(|t| t.approval.is_none() && t.remote.is_none()), "a suggestion makes nobody the owner");
    w.keep_extras(&mut again, &m.id, None).unwrap();
    assert!(again.speakers(&m.id).is_empty());
}

#[test]
fn duplicate_project_labels_distinguish_checkouts_without_displaying_private_paths() {
    let make = |id: &str, path: &str| {
        let mut project = Project::new("Checkout");
        project.id = id.into();
        let mut repository = Repository::new("client");
        repository.path = Some(path.into());
        project.repositories.push(repository);
        project
    };
    let mut state = WorkbenchState::default();
    let a = make("12345678-a", "private/one/client");
    let b = make("12345678-b", "private/two/client");
    let c = make("87654321-c", "private/other/client");
    let unique = Project::new("Docs");
    state.all_projects = vec![a.clone(), b.clone(), c.clone(), unique.clone()].into();
    state.project_names = links::labels(&state).into();
    let names = [&a, &b, &c].map(|p| state.project_label(p));
    assert_eq!(names.iter().collect::<std::collections::BTreeSet<_>>().len(), 3);
    assert!(names.iter().all(|name| name.contains("client") && !name.contains("private")));
    assert_eq!(state.project_label(&unique), "Docs");
}

#[test]
fn migration_keeps_same_named_projects_and_pauses_conflicting_destinations() {
    let dir = TempDir::new();
    let mut state = WorkbenchState::default();
    let (mut w, first) = chosen(&dir, &mut state);
    let name = state.projects[0].name.clone();
    let org = add_org(&mut w, &mut state, "acme", "alice");
    select(&mut w, &mut state, &org);
    w.perform(&mut state, &env(), &WorkbenchAction::CreateProject(name)).unwrap();
    let second = state.projects[0].id.clone();
    w.set_auto_project(&mut state, &env(), None, Some(&second)).unwrap();
    let before = state.all_tickets.len();
    links::migrate(&mut w, &mut state);
    assert!(state.needs_destination());
    assert!(state.meeting_project().is_none());
    assert_ne!(state.project_names[&first], state.project_names[&second]);
    select(&mut w, &mut state, PERSONAL_WORKSPACE);
    let owner = state.destination_owner(Some(&second)).unwrap();
    assert_eq!(owner, org);
    w.choose_destination(&mut state, &env(), &owner, Some(&second)).unwrap();
    assert_eq!(state.active_workspace, PERSONAL_WORKSPACE);
    state.listening_workspace = Some(org.clone());
    assert!(state.destination_owner(Some(&first)).is_none());
    assert_eq!(state.destination_owner(None).as_ref(), Some(&org));
    assert_eq!(state.destination_owner(Some(&second)).as_ref(), Some(&org));
    state.listening_workspace = None;
    assert_eq!(state.listening_destination().id, org);
    drop(w);
    let mut restored = WorkbenchState::default();
    let mut w = services(&dir, &mut restored);
    links::migrate(&mut w, &mut restored);
    links::migrate(&mut w, &mut restored);
    assert_eq!(restored.meeting_project().unwrap().id, second);
    assert_eq!(restored.all_tickets.len(), before);
    assert_eq!(restored.settings.auto_tickets[PERSONAL_WORKSPACE], first);
    assert!(restored.code.tabs.is_empty());
    w.choose_destination(&mut restored, &env(), PERSONAL_WORKSPACE, None).unwrap();
    assert!(!restored.needs_destination());
    assert!(restored.meeting_project().is_none());
}
