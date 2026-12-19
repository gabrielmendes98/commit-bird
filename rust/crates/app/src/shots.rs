//! Reference-still harness: `meeting-copilot --shot S01 --out file.png` renders a fixed
//! state (the same data as `cook/refsrc/*/mock.js`), captures the window and exits.
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::model::*;

static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

pub struct ShotArgs {
    pub id: String,
    pub out: String,
    /// `--size 940x620`: the main window at another size than its default.
    pub size: Option<(i32, i32)>,
}

pub fn parse_args() -> Option<ShotArgs> {
    let args: Vec<String> = std::env::args().collect();
    let id = args.iter().position(|a| a == "--shot").and_then(|i| args.get(i + 1)).cloned()?;
    let out = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| format!("{id}.png"));
    let size = args.iter().position(|a| a == "--size").and_then(|i| args.get(i + 1)).and_then(|size| size.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
    ACTIVE.store(true, Ordering::Relaxed);
    Some(ShotArgs { id, out, size })
}

pub enum ShotWindow {
    Workspace,
    /// Every control of the kit, longer than the window.
    Kit,
    Overlay { transcript_open: bool },
}

/// Extra per-shot view setup: main-area scroll (px) and an open overlay menu. Below zero: that far
/// before the end of the page.
pub fn scroll_for(id: &str) -> f32 {
    match id {
        "S11" => 1150.,
        "S25" => 430.,
        "S27" => 360.,
        "S28" => 3400.,
        "S32" => 620.,
        // People is the last section of Settings: the page stops at its end.
        "S33" => -30.,
        "S34" => -76.,
        "S35" => 9000.,
        _ => 0.,
    }
}

/// The ticket that is open in a still.
pub fn open_ticket_for(id: &str) -> Option<&'static str> {
    match id {
        "S21" => Some("t4"),
        "S32" => Some("t3"),
        _ => None,
    }
}

/// The meeting that is open in a still: id, title, notes and transcript.
pub fn open_meeting_for(id: &str) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    matches!(id, "S25" | "P05").then_some(("a1", "Weekly product sync", NOTES, TRANSCRIPT))
}

pub fn more_open_for(id: &str) -> bool {
    id == "S12"
}

pub fn defaults() -> BTreeMap<String, String> {
    [
        ("AGENT_PROVIDER", "openai"),
        ("AGENT_MODEL", "gpt-6.2-sol"),
        ("OVERLAY_OPACITY", "100"),
        ("MEETING_AUDIO_LANGUAGE", "en-US"),
        ("OUTPUT_LANGUAGE", "en-US"),
        ("AUDIO_SOURCE", "system"),
        ("OVERLAY_DISPLAY", "primary"),
        ("AUTO_ANSWER", "off"),
        ("AUTO_LAUNCH", "off"),
        ("STT_PROVIDER", "openai"),
        ("HOTKEY", "CommandOrControl+Shift+\\"),
        ("SCREENSHOT_HOTKEY", "Alt+Shift+Space"),
        ("FULL_SCREENSHOT_HOTKEY", "Alt+Ctrl+Space"),
        ("STEALTH_HOTKEY", "Alt+Shift+S"),
        ("OVERLAY_TOGGLE_HOTKEY", "CommandOrControl+\\"),
        ("OVERLAY_LEFT_HOTKEY", "CommandOrControl+Left"),
        ("OVERLAY_RIGHT_HOTKEY", "CommandOrControl+Right"),
        ("OVERLAY_UP_HOTKEY", "CommandOrControl+Up"),
        ("OVERLAY_DOWN_HOTKEY", "CommandOrControl+Down"),
        ("OVERLAY_SCROLL_UP_HOTKEY", "CommandOrControl+Shift+Up"),
        ("OVERLAY_SCROLL_DOWN_HOTKEY", "CommandOrControl+Shift+Down"),
        ("OVERLAY_OPACITY_DOWN_HOTKEY", "Alt+Shift+-"),
        ("OVERLAY_OPACITY_UP_HOTKEY", "Alt+Shift+="),
        ("OVERLAY_RESET_HOTKEY", "Alt+Shift+0"),
        ("SCREEN_ASSIST_HOTKEY", "CommandOrControl+Enter"),
        ("IMPROVE_SOLUTION_HOTKEY", "Alt+Shift+I"),
        ("CLEAR_CHAT_HOTKEY", "CommandOrControl+R"),
        ("SETTINGS_HOTKEY", "CommandOrControl+,"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

pub fn languages() -> Vec<(String, String)> {
    [
        ("en-US", "English"),
        ("pt-BR", "Portuguese (Brazil)"),
        ("es-ES", "Spanish"),
        ("fr-FR", "French"),
        ("de-DE", "German"),
        ("it-IT", "Italian"),
        ("ja-JP", "Japanese"),
        ("ko-KR", "Korean"),
        ("zh-CN", "Mandarin Chinese"),
    ]
    .into_iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect()
}

fn mode(id: &str, title: &str, group: Option<&str>, description: &str) -> ModeInfo {
    ModeInfo {
        id: id.into(),
        title: title.into(),
        group: group.map(Into::into),
        description: Some(description.into()),
        instructions: description.into(),
        icon: Some(if id == "general" { "▤" } else { "◇" }.into()),
        built_in: true,
        reference_ids: Some(vec![]),
    }
}

pub fn base_state() -> AppState {
    let settings = defaults();
    AppState {
        page: Page::Meeting,
        overlay: OverlayState::default(),
        overlay_visible: false,
        overlay_opacity: 1.0,
        latest_reply: String::new(),
        transcript: String::new(),
        busy: false,
        listening: false,
        live: true,
        session_started_at: None,
        conversation: vec![],
        use_screen_context: false,
        chat_active: false,
        configuration_error: String::new(),
        screen_share_protection: false,
        stealth: false,
        stealth_available: true,
        shortcut_defaults: settings.iter().filter(|(k, _)| k.ends_with("HOTKEY")).map(|(k, v)| (k.clone(), v.clone())).collect(),
        settings,
        has_agent_key: true,
        has_stt_key: true,
        languages: languages(),
        displays: vec![("1".into(), "Built-in Display".into())],
        modes: vec![
            mode("general", "General", None, "Everyday assistance grounded in the conversation and the screen context you share."),
            mode("interview", "Interview", Some("Looking for work"), "Broad interview support for behavioral, technical, role-fit, and follow-up questions."),
            mode("coding-interview", "Coding Interview", Some("Looking for work"), "Problem clarification, algorithms, complexity, code review, and test cases."),
            mode("sales", "Sales", None, "Buyer discovery, grounded objection handling, and mutually useful next steps."),
            mode("team-meet", "Team Meet", None, "Team alignment, decisions, blockers, responsibilities, and follow-through."),
        ],
        selected_mode: "general".into(),
        context_files: vec![],
        context_text: String::new(),
        meetings: vec![],
        recent_meetings: vec![],
        notice: None,
        permission_status: None,
        microphone_denied: false,
        clock_override: None,
        workbench: Default::default(),
    }
}

const REPLY: &str = "Lead with the rollback: the 2.4 release stays paused until the payment retries pass in staging.\n\nOpen items: Priya owns the retry fix by Thursday; Marco confirms the incident timeline with support.";
const TRANSCRIPT: &str = "Okay, let's get started. The main thing today is the 2.4 release and the payment retry issue we saw on Tuesday.\n\nPriya, can you walk us through where the fix is? Sure, the retry logic double-charges when the gateway times out, so I have a patch in review and I'd like to test it in staging tomorrow.";
const CODE: &str = "**Two Sum** — return the indices of the two numbers that add up to `target`. Each input has exactly one solution.\n\nUse a hash map from value to index and check the complement in one pass.\n\n```python\ndef two_sum(nums, target):\n    seen = {}\n    for i, n in enumerate(nums):\n        if target - n in seen:\n            return [seen[target - n], i]\n        seen[n] = i\n```\n\n- **Time:** O(n), one pass over `nums`.\n- **Space:** O(n) for the map.\n\nEdge case: `[3, 3]` with target 6 returns `[0, 1]`.";
const SHORT_TRANSCRIPT: &str = "Okay, let's get started. The main thing today is the 2.4 release and the payment retry issue we saw on Tuesday. Priya, can you walk us through where the fix is?";

/// State and window for each shot in `cook/SHOTS.md`.
pub fn shot(id: &str) -> (AppState, ShotWindow) {
    let mut s = base_state();
    let window = match id {
        "S02" => {
            s.listening = true;
            s.session_started_at = Some(Instant::now() - Duration::from_secs(754));
            s.clock_override = Some("12:37".into());
            s.transcript = TRANSCRIPT.into();
            s.latest_reply = REPLY.into();
            s.overlay = OverlayState { status: Status::Answer, text: REPLY.into(), label: None };
            s.conversation = vec![Turn { question: "What should I say about the release?".into(), answer: REPLY.into() }];
            ShotWindow::Workspace
        }
        // P and a number: a page of the shot list that has no other state here.
        "P02" => {
            s = shot("S02").0;
            s.conversation.push(Turn { question: "Solve the problem in my screenshot".into(), answer: CODE.into() });
            s.selected_mode = "coding-interview".into();
            s.latest_reply = CODE.into();
            s.overlay.text = CODE.into();
            ShotWindow::Workspace
        }
        "S03" => {
            s.page = Page::Settings;
            ShotWindow::Workspace
        }
        "S07" => {
            s.page = Page::Transcript;
            s.listening = true;
            s.session_started_at = Some(Instant::now() - Duration::from_secs(754));
            s.transcript = TRANSCRIPT.into();
            ShotWindow::Workspace
        }
        // A longer talk, as it is after some minutes.
        "P03" => {
            s = shot("S07").0;
            s.transcript = format!("{TRANSCRIPT}\n\nMarco, what do we tell support? I would send a short timeline today, and the long one after the review. The customers who were charged twice have their money back since Wednesday, all but two, and I call those two this afternoon. I also want one page that says what support can answer and what it has to hand over, because last time three people gave three answers. It does not have to be pretty, it has to be there before the weekend.\n\nFine. Then the release stays paused until the retries pass in staging, and we look at it again on Thursday at ten.");
            ShotWindow::Workspace
        }
        // Meeting focus with a conversation and a setup that does not work: the least room there is.
        "P24" => {
            s = shot("S02").0;
            s.session_started_at = None;
            s.clock_override = None;
            s.listening = false;
            s.workbench = workbench();
            s.workbench.focus = true;
            s.configuration_error = "Add an API key for the agent in Settings before you ask a question.".into();
            ShotWindow::Workspace
        }
        "S08" => {
            s.page = Page::History;
            s.meetings = meetings();
            s.recent_meetings = meetings();
            ShotWindow::Workspace
        }
        // Enough meetings for a page, some with tickets and one with a long name.
        "P04" => {
            s.page = Page::History;
            s.workbench = workbench();
            let names = ["Checkout redesign kickoff with the payments, support and data platform teams", "Interview: backend engineer", "1:1 with Priya", "Quarterly planning", "Support handover", "Design review"];
            s.meetings = meetings();
            let first = s.meetings[2].clone();
            s.meetings.extend(names.iter().enumerate().map(|(n, name)| {
                let started_at = first.started_at - (n as i64 + 1) * 86_400_000;
                MeetingItem { id: format!("m{n}"), title: name.to_string(), started_at, ended_at: started_at + (n as i64 + 2) * 600_000, has_notes: n % 2 == 0 }
            }));
            s.recent_meetings = s.meetings.iter().take(8).cloned().collect();
            ShotWindow::Workspace
        }
        "KIT" => ShotWindow::Kit,
        // Terminals: `COPILOT_TRIAL` names the file that says which.
        "TERM" => {
            s.page = Page::Code;
            ShotWindow::Workspace
        }
        "S45" => {
            use copilot_core::workbench::{Workspace, WorkspaceKind};
            s.page = Page::Board;
            s.workbench = shared_board(false);
            // A rail that is long enough for a tooltip below the open menu.
            let mut all = s.workbench.workspaces.to_vec();
            all.push(Workspace { id: "w2".into(), kind: WorkspaceKind::Owner, name: "octo-labs".into(), account: Some("alice".into()), login: Some("octo-labs".into()) });
            all.push(Workspace { id: "w3".into(), kind: WorkspaceKind::Organization, name: "globex".into(), account: Some("alice".into()), login: Some("globex".into()) });
            s.workbench.workspaces = std::sync::Arc::new(all);
            ShotWindow::Workspace
        }
        "S20" | "S21" => {
            s.page = Page::Board;
            s.workbench = workbench();
            ShotWindow::Workspace
        }
        "S22" => {
            s.page = Page::Board;
            ShotWindow::Workspace
        }
        "S23" => {
            s.page = Page::Projects;
            s.workbench = workbench();
            ShotWindow::Workspace
        }
        "S24" => {
            s.workbench = workbench();
            s.workbench.focus = true;
            ShotWindow::Workspace
        }
        "S26" => {
            s.page = Page::Board;
            s.workbench = organization();
            ShotWindow::Workspace
        }
        "S27" => {
            use crate::github::{RepoPanel, RepoRow};
            use copilot_core::workbench::RepositoryRole::*;
            s.page = Page::Projects;
            s.workbench = organization();
            let row = |name: &str, public: bool, role| RepoRow { full_name: format!("acme-tools/{name}"), public: Some(public), role };
            s.workbench.github.list = Some(RepoPanel {
                project: "p1".into(),
                rows: vec![row("checkout-api", false, Admin), row("checkout-board", false, Write), row("handbook", false, Read), row("help-center", false, Triage), row("oss-site", true, Read), row("storefront-web", false, Write)],
                more: true,
                loading: false,
            });
            ShotWindow::Workspace
        }
        "S28" => {
            use crate::github::{AccountView, Connection, GhError};
            s.page = Page::Settings;
            s.workbench = organization();
            s.workbench.github.program = true;
            s.workbench.github.connection = Connection::Connected(vec![
                AccountView { login: "alice".into(), active: true, ready: Some(Ok(())) },
                AccountView { login: "alice-work".into(), active: false, ready: Some(Err(GhError::Expired)) },
            ]);
            ShotWindow::Workspace
        }
        "S29" => {
            use crate::github::{AddPanel, Candidates, OrgChoice};
            use copilot_core::workbench::OrganizationRole;
            s.page = Page::Board;
            s.workbench = organization();
            s.workbench.github.program = true;
            s.workbench.github.add = Some(AddPanel {
                accounts: vec!["alice".into(), "alice-work".into()],
                account: "alice".into(),
                candidates: Some(Candidates {
                    account: "alice".into(),
                    organizations: vec![OrgChoice { login: "acme-tools".into(), role: OrganizationRole::Owner }, OrgChoice { login: "globex".into(), role: OrganizationRole::Member }],
                    owners: vec!["octo-labs".into()],
                }),
                loading: false,
            });
            ShotWindow::Workspace
        }
        "S30" | "S32" => {
            s.page = Page::Board;
            s.workbench = shared_board(true);
            ShotWindow::Workspace
        }
        "S31" => {
            use crate::github::BoardCheck;
            use crate::workbench::shared::PublishDialog;
            s.page = Page::Board;
            s.workbench = shared_board(false);
            s.workbench.shared.selected = ["t3".to_string(), "t5".to_string()].into();
            s.workbench.shared.publish = Some(PublishDialog {
                ids: vec!["t3".into(), "t5".into()],
                repo: "acme-tools/checkout-board".into(),
                account: "alice".into(),
                project: "Checkout".into(),
                check: Some(BoardCheck::Private),
                excerpt: ["t3".to_string()].into(),
                understood: false,
            });
            ShotWindow::Workspace
        }
        "S33" | "S34" | "S35" => {
            s.page = Page::Settings;
            s.workbench = people(id != "S35");
            if id == "S34" {
                use crate::people::{InviteDialog, Seats, Team, ready_for_shot};
                let seats = Seats::Paid { plan: "Team".into(), used: 7, seats: 10 };
                let ready = ready_for_shot("acme-tools", "alice", "dana-lee", Team { id: 7, name: "Payments".into() }, seats);
                s.workbench.people.dialog = Some(InviteDialog { workspace: "w1".into(), ready, understood: false });
            }
            ShotWindow::Workspace
        }
        "S25" | "P05" => {
            s.page = Page::History;
            s.meetings = meetings();
            s.recent_meetings = meetings();
            s.workbench = workbench();
            ShotWindow::Workspace
        }
        "S09" => {
            s.page = Page::Context;
            s.context_files = vec![
                ContextFile { id: "f1".into(), name: "Q4 launch plan.pdf".into(), size: 248000, added_at: "2026-11-25T09:00:00.000Z".into(), available: true, error: None },
                ContextFile { id: "f2".into(), name: "retry-service.ts".into(), size: 6100, added_at: "2026-11-26T09:00:00.000Z".into(), available: true, error: None },
            ];
            s.context_text = "Project Falcon ships the new checkout on Friday. Priya owns payments; Marco owns support comms.".into();
            ShotWindow::Workspace
        }
        // Files of every state, and none.
        "P06" => {
            s = shot("S09").0;
            let file = |id: &str, name: &str, size, error: Option<&str>| ContextFile { id: id.into(), name: name.into(), size, added_at: "2026-11-27T09:00:00.000Z".into(), available: error.is_none(), error: error.map(Into::into) };
            s.context_files.push(file("f3", "Support macros and escalation paths for the new checkout, second half of 2026.docx", 88000, None));
            s.context_files.push(file("f4", "scanned-contract.pdf", 1900000, Some("No readable text was found. Scanned PDFs require OCR.")));
            s.context_files.push(file("f5", "metrics.csv", 830, None));
            ShotWindow::Workspace
        }
        "P06E" => {
            s.page = Page::Context;
            ShotWindow::Workspace
        }
        // A mode of one's own with changes: `main.rs` opens it.
        "P07" => {
            s = shot("S09").0;
            s.page = Page::Modes;
            s.modes = full_modes();
            let own = ModeInfo { id: "release-review".into(), title: "Release review".into(), group: None, description: None, built_in: false, reference_ids: Some(vec!["f1".into()]), instructions: "We decide if the release goes out.\nAsk for the state of each open risk, and say what is missing for a decision.".into(), ..s.modes[0].clone() };
            s.modes.push(own);
            s.selected_mode = "release-review".into();
            ShotWindow::Workspace
        }
        "S10" => {
            s.page = Page::Modes;
            s.modes = full_modes();
            ShotWindow::Workspace
        }
        "S11" => {
            s.page = Page::Settings;
            ShotWindow::Workspace
        }
        "S14" => {
            s.configuration_error = "Add your API keys in Settings to get started.".into();
            s.overlay = OverlayState { status: Status::Error, text: "Add your AI provider key in Settings.".into(), label: None };
            ShotWindow::Workspace
        }
        "S12" => {
            s.listening = true;
            s.session_started_at = Some(Instant::now() - Duration::from_secs(94));
            s.clock_override = Some("01:37".into());
            s.busy = false;
            s.overlay = OverlayState { status: Status::Thinking, text: "Thinking…".into(), label: Some("Ask AI".into()) };
            ShotWindow::Overlay { transcript_open: false }
        }
        "S13" => {
            s.overlay = OverlayState { status: Status::Error, text: "Add your API keys in Meeting Copilot → Settings to get started.".into(), label: None };
            ShotWindow::Overlay { transcript_open: false }
        }
        "S04" => {
            s.overlay = OverlayState { status: Status::Idle, text: String::new(), label: Some("Ready".into()) };
            ShotWindow::Overlay { transcript_open: false }
        }
        "S05" => {
            s.selected_mode = "coding-interview".into();
            s.overlay = OverlayState { status: Status::Answer, text: CODE.into(), label: Some("Ask AI".into()) };
            ShotWindow::Overlay { transcript_open: false }
        }
        "S06" => {
            s.listening = true;
            s.session_started_at = Some(Instant::now() - Duration::from_secs(94));
            s.clock_override = Some("01:37".into());
            s.transcript = SHORT_TRANSCRIPT.into();
            s.overlay = OverlayState { status: Status::Recording, text: "Listening… Press Ctrl+Shift+\\ to end the session.".into(), label: None };
            ShotWindow::Overlay { transcript_open: true }
        }
        _ => ShotWindow::Workspace,
    };
    (s, window)
}

fn meetings() -> Vec<MeetingItem> {
    let at = |iso: &str| chrono::NaiveDateTime::parse_from_str(iso, "%Y-%m-%dT%H:%M").map(|d| d.and_local_timezone(chrono::Local).unwrap().timestamp_millis()).unwrap_or(0);
    vec![
        MeetingItem { id: "a1".into(), title: "Weekly product sync".into(), started_at: at("2026-11-27T10:00"), ended_at: at("2026-11-27T10:42"), has_notes: true },
        MeetingItem { id: "a2".into(), title: "Payment retry incident review".into(), started_at: at("2026-11-26T15:30"), ended_at: at("2026-11-26T15:58"), has_notes: true },
        MeetingItem { id: "a3".into(), title: "Meeting · Nov 24, 2026, 9:05 AM".into(), started_at: at("2026-11-24T09:05"), ended_at: at("2026-11-24T09:17"), has_notes: false },
    ]
}

const NOTES: &str = "## Decisions\n- The 2.4 release stays paused until the payment retries pass in staging.\n- Support gets a short timeline of the incident.\n\n## Action items\n- Priya: retry fix by Thursday.\n- Marco: incident timeline with support.";

/// The same board in the organization workspace `acme-tools` (account alice), with the
/// access of each repository as the last refresh said it.
fn organization() -> crate::workbench::WorkbenchState {
    use copilot_core::workbench::{RepositoryAccess, Workspace, WorkspaceKind};
    use std::sync::Arc;
    let mut w = workbench();
    let acme = Workspace { id: "w1".into(), kind: WorkspaceKind::Organization, name: "acme-tools".into(), account: Some("alice".into()), login: Some("acme-tools".into()) };
    let roles = [("storefront-web", "write", false), ("checkout-api", "admin", false), ("payments-sdk", "read", true), ("help-center", "triage", false)];
    let projects: Vec<_> = w
        .projects
        .iter()
        .cloned()
        .map(|mut p| {
            p.workspace = acme.id.clone();
            for r in &mut p.repositories {
                r.github = r.github.as_ref().map(|g| g.replace("example/", "acme-tools/"));
                r.access = roles.iter().find(|(name, ..)| *name == r.id).map(|(_, role, public)| RepositoryAccess { role: role.to_string(), public: Some(*public), checked_at: 1_764_230_400_000 });
            }
            p.board_repository = p.board_repository.map(|b| b.replace("example/", "acme-tools/"));
            p
        })
        .collect();
    let tickets: Vec<_> = w.tickets.iter().cloned().map(|mut t| (t.workspace = acme.id.clone(), t).1).collect();
    w.workspaces = Arc::new(vec![Workspace::personal(), acme.clone()]);
    w.active_workspace = acme.id;
    (w.projects, w.tickets) = (Arc::new(projects.clone()), Arc::new(tickets.clone()));
    (w.all_projects, w.all_tickets) = (Arc::new(projects), Arc::new(tickets));
    w
}

/// The organization board with shared tickets and drafts. With `conflict`, ticket 3 changed
/// here and on GitHub; without it, it is a draft.
fn shared_board(conflict: bool) -> crate::workbench::WorkbenchState {
    use copilot_core::workbench::{RemoteTicket, Synced};
    use std::sync::Arc;
    let mut w = organization();
    w.github.program = true;
    let tickets: Vec<_> = w
        .tickets
        .iter()
        .cloned()
        .map(|mut t| {
            let remote = |number: u64, owner: Option<&str>, base: Synced| RemoteTicket {
                repository: "acme-tools/checkout-board".into(),
                number,
                updated_at: "2026-11-27T10:00:00Z".into(),
                synced_revision: 1,
                owner: owner.map(Into::into),
                base: Some(base),
                theirs: None,
                gone: false,
                hidden: false,
            };
            let now = t.synced();
            t.remote = match t.number {
                1 => Some(remote(9, Some("alice"), now)),
                2 => Some(remote(10, Some("bob"), now)),
                3 if conflict => {
                    let mut shared = remote(11, None, Synced { title: "Add an alert for charges".into(), ..now.clone() });
                    shared.theirs = Some(Synced { title: "Alert on duplicate charges within 5 minutes".into(), ..now });
                    Some(shared)
                }
                4 => Some(remote(12, Some("bob"), now)),
                _ => None,
            };
            t
        })
        .collect();
    w.shared.activated = true;
    w.shared.last_read.insert("acme-tools/checkout-board".into(), crate::workbench::now_ms());
    (w.tickets, w.all_tickets) = (Arc::new(tickets.clone()), Arc::new(tickets));
    w
}

/// The people of the organization, as an owner sees them or as a member does.
fn people(owner: bool) -> crate::workbench::WorkbenchState {
    use crate::github::{AccountView, Connection};
    use crate::people::{Pending, People, Person, Place, Rows, Team, Who};
    let mut w = organization();
    w.github.program = true;
    w.github.connection = Connection::Connected(vec![AccountView { login: "alice".into(), active: true, ready: Some(Ok(())) }]);
    let person = |login: &str, manages: bool| Person { login: login.into(), role: if manages { "Owner" } else { "Member" }.into(), manages };
    let rows = vec![person(if owner { "alice" } else { "marco-dias" }, true), person("priya-n", true), person(if owner { "marco-dias" } else { "alice" }, false), person("sam-okafor", false)];
    let pending = vec![
        Pending { id: 41, who: Who::Login("lena-fischer".into()), role: "Member".into(), inviter: "priya-n".into(), date: "2026-11-26T09:12:00Z".into(), expired: false },
        Pending { id: 42, who: Who::Email("joao@acme.example".into()), role: "Member".into(), inviter: "alice".into(), date: "2026-11-27T14:30:00Z".into(), expired: false },
    ];
    w.people.people = Some(People {
        place: Place::Organization("acme-tools".into()),
        account: "alice".into(),
        may_invite: owner,
        people: Ok(Rows { rows, more: false }),
        pending: owner.then_some(Ok(Rows { rows: pending, more: false })),
        teams: Ok(Rows { rows: vec![Team { id: 7, name: "Payments".into() }, Team { id: 8, name: "Storefront".into() }], more: false }),
        public: None,
        org_owned: None,
    });
    w.people.read_at = crate::workbench::now_ms();
    w
}

/// Two projects and eight tickets, for the stills of the WORK pages.
fn workbench() -> crate::workbench::WorkbenchState {
    use copilot_core::workbench::{Approval, Project, RepoPurpose, Repository, Ticket, TicketRepository, TicketStatus};
    use std::sync::Arc;
    let repository = |id: &str, github: Option<&str>, path: Option<&str>| Repository {
        id: id.into(),
        name: id.into(),
        github: github.map(Into::into),
        path: path.map(Into::into),
        default_branch: None,
        access: None,
    };
    let project = |id: &str, name: &str, repositories: Vec<Repository>, board: Option<&str>| Project {
        id: id.into(),
        name: name.into(),
        workspace: copilot_core::workbench::PERSONAL_WORKSPACE.into(),
        repositories,
        board_repository: board.map(Into::into),
    };
    let projects = vec![
        project(
            "p1",
            "Checkout",
            vec![
                repository("storefront-web", Some("example/storefront-web"), Some("D:\\code\\storefront-web")),
                repository("checkout-api", Some("example/checkout-api"), Some("D:\\code\\checkout-api")),
                repository("payments-sdk", Some("example/payments-sdk"), None),
            ],
            Some("example/checkout-board"),
        ),
        project("p2", "Support tools", vec![repository("help-center", Some("example/help-center"), Some("D:\\code\\help-center"))], None),
    ];
    let ticket = |number: u64, title: &str, status: TicketStatus, approved: bool, project: Option<&str>, change: &[&str], reference: &[&str], meeting: &str| {
        let purpose = |ids: &[&str], purpose: RepoPurpose| ids.iter().map(|id| TicketRepository { repository_id: id.to_string(), purpose }).collect::<Vec<_>>();
        Ticket {
            id: format!("t{number}"),
            number,
            title: title.into(),
            description: "The retry sends a second charge when the gateway times out after the first one succeeded. Send the same idempotency key with every retry of one payment.".into(),
            acceptance: vec!["A retry after a timeout never charges twice".into(), "The key of each attempt is in the payment log".into()],
            questions: vec!["Does the gateway keep keys for longer than a day?".into()],
            excerpt: "The retry logic double-charges when the gateway times out, so I have a patch in review and I'd like to test it in staging tomorrow.".into(),
            status,
            workspace: copilot_core::workbench::PERSONAL_WORKSPACE.into(),
            project_id: project.map(Into::into),
            repositories: [purpose(change, RepoPurpose::Change), purpose(reference, RepoPurpose::Reference)].concat(),
            meeting_id: Some(if meeting == "Weekly product sync" { "a1" } else { "a2" }.into()),
            meeting_title: meeting.into(),
            created_at: 0,
            updated_at: 0,
            revision: 1,
            approval: approved.then_some(Approval { at: 0, revision: 1 }),
            remote: None,
        }
    };
    use TicketStatus::*;
    const SYNC: &str = "Weekly product sync";
    const REVIEW: &str = "Payment retry incident review";
    let tickets = vec![
        ticket(1, "Show the retry state on the order page", Done, true, Some("p1"), &["storefront-web"], &["checkout-api"], REVIEW),
        ticket(2, "Pause the 2.4 rollout from the release page", Done, true, Some("p1"), &["checkout-api"], &[], SYNC),
        ticket(3, "Add an alert for duplicate charges", Review, true, Some("p1"), &["checkout-api"], &[], REVIEW),
        ticket(4, "Reuse one idempotency key for every payment retry", InProgress, true, Some("p1"), &["checkout-api"], &["payments-sdk"], REVIEW),
        ticket(5, "Run the retry test in staging", InProgress, true, Some("p1"), &["checkout-api"], &[], SYNC),
        ticket(6, "Write the incident timeline for support", Todo, false, Some("p2"), &["help-center"], &[], REVIEW),
        ticket(7, "Explain refunds in the help center", Review, true, Some("p2"), &["help-center"], &[], SYNC),
        ticket(8, "Decide who approves a paused release", Todo, false, None, &[], &[], SYNC),
    ];
    let ready = projects.iter().flat_map(|p| p.repositories.iter()).map(|r| (r.id.clone(), r.path.is_some())).collect();
    crate::workbench::WorkbenchState {
        all_tickets: Arc::new(tickets.clone()),
        all_projects: Arc::new(projects.clone()),
        tickets: Arc::new(tickets),
        projects: Arc::new(projects),
        ready: Arc::new(ready),
        focus_hotkey: "Alt+Shift+M".into(),
        repo_folders: vec!["D:\\code".into()],
        ..Default::default()
    }
}

/// The eleven built-in modes as the original lists them (titles, groups, icons).
pub fn full_modes() -> Vec<ModeInfo> {
    copilot_core::modes::MeetingModes::new(std::env::temp_dir().join("copilot-shot-modes-none.json"))
        .list()
        .modes
        .into_iter()
        .map(|m| ModeInfo {
            id: m.mode.id,
            title: m.mode.title,
            group: m.mode.group,
            description: m.mode.description,
            instructions: m.mode.instructions,
            icon: m.mode.icon,
            built_in: m.built_in,
            reference_ids: m.mode.reference_ids,
        })
        .collect()
}

/// Saves RGBA pixels as PNG.
pub fn save_png(path: &str, width: u32, height: u32, rgba: Vec<u8>) -> Result<(), String> {
    let image = image::RgbaImage::from_raw(width, height, rgba).ok_or("bad capture buffer")?;
    image.save(path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use copilot_core::workbench::TicketStatus;

    #[test]
    fn the_workbench_stills_show_what_the_shot_list_asks_for() {
        let state = |id: &str| shot(id).0;
        let board = state("S20");
        assert_eq!(board.page, Page::Board);
        for status in TicketStatus::ALL {
            assert_eq!(board.workbench.column(status).len(), 2, "{status:?}");
        }
        let ticket = open_ticket_for("S21").unwrap();
        let open = board.workbench.tickets.iter().find(|t| t.id == ticket).unwrap().clone();
        let purposes: Vec<String> = open.repositories.iter().map(|r| format!("{:?}", r.purpose)).collect();
        assert_eq!(purposes, ["Change", "Reference"]);
        let empty = state("S22");
        assert!(empty.page == Page::Board && empty.workbench.tickets.is_empty());
        let projects = state("S23");
        let w = &projects.workbench;
        let ready: Vec<Option<bool>> = w.projects[0].repositories.iter().map(|r| w.is_ready(r)).collect();
        assert_eq!((projects.page, ready), (Page::Projects, vec![Some(true), Some(true), Some(false)]));
        let focus = state("S24");
        assert!(focus.page == Page::Meeting && focus.focus_active() && !focus.session_open());
        let history = state("S25");
        let (meeting, ..) = open_meeting_for("S25").unwrap();
        assert!(history.page == Page::History && history.meetings.iter().any(|m| m.id == meeting));
        assert!(history.workbench.meeting_count(meeting) > 0);
        // The GitHub stills: which workspace is active, roles as text, accounts, the panel.
        let org = state("S26");
        assert!(org.page == Page::Board && !org.workbench.is_personal());
        assert_eq!(crate::github::workspace_line(&org.workbench.active()), "Organization acme-tools, as alice");
        assert_eq!(org.workbench.tickets.len(), 8);
        let list = state("S27").workbench.github.list.clone().unwrap();
        assert!(list.more && list.rows.iter().any(|r| r.public == Some(true)) && org.workbench.project(&list.project).is_some());
        let accounts = state("S28");
        assert!(matches!(&accounts.workbench.github.connection, crate::github::Connection::Connected(a) if a.len() == 2 && a[1].ready.as_ref().is_some_and(|r| r.is_err())));
        let add = state("S29").workbench.github.add.unwrap();
        assert_eq!(add.candidates.unwrap().owners, ["octo-labs"]);
        // Shared tickets: shared, conflict and draft cards, then the panels of their own.
        let shared = state("S30").workbench;
        let find = |n: u64| shared.tickets.iter().find(|t| t.number == n).unwrap().clone();
        assert_eq!(crate::ui::shared::where_text(&find(4)), "Shared #12 · owner bob");
        assert_eq!((crate::ui::shared::state_marks(&find(3)), crate::ui::shared::state_marks(&find(4))), (vec!["Conflict"], vec![]));
        assert!(find(5).remote.is_none() && find(8).remote.is_none());
        assert_eq!(crate::workbench::shared::conflict_diffs(&find(3)).iter().map(|d| d.field).collect::<Vec<_>>(), ["Title"]);
        assert_eq!(open_ticket_for("S32"), Some("t3"));
        let publish = state("S31").workbench;
        let dialog = publish.shared.publish.clone().unwrap();
        assert!(dialog.ids.iter().all(|id| publish.tickets.iter().any(|t| &t.id == id && !t.is_shared() && t.project_id.as_deref() == Some("p1"))));
        // People: an owner with a form, the confirm panel, and a member who cannot invite.
        use crate::people as p;
        let owner = state("S33").workbench.people;
        assert!(owner.dialog.is_none() && p::only_text(owner.people.as_ref().unwrap()).is_none());
        let panel = state("S34").workbench.people.dialog.unwrap();
        assert_eq!(p::confirm_notes(&panel.ready)[0], "This uses one paid seat: 7 of 10 used on the Team plan.");
        assert_eq!(p::confirm_rows(&panel.ready)[3].1, "Payments");
        let member = state("S35").workbench.people.people.unwrap();
        assert_eq!(p::only_text(&member).unwrap(), "Only owners of acme-tools can invite. Owners: marco-dias, priya-n.");
        for id in ["S30", "S31", "S33", "S34", "S35"] {
            assert!(!format!("{:?}", state(id).workbench).contains(['\u{2014}', '\u{2013}']), "{id}");
        }
        // No em dashes in the new sample texts.
        assert!(!format!("{:?} {NOTES}", board.workbench).contains(['\u{2014}', '\u{2013}']));
    }
}
