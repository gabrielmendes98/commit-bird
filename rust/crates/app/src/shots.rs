//! Reference-still harness: `commit-bird --shot S01 --out file.png` renders a fixed
//! state (the same data as `cook/refsrc/*/mock.js`), captures the window and exits.
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::model::*;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static DRAGGED: AtomicBool = AtomicBool::new(false);

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

pub struct ShotArgs {
    pub id: String,
    pub out: String,
    /// `--size 940x620`: the main window at another size than its default.
    pub size: Option<(i32, i32)>,
}

/// P06D: files are held over the page. A still has no pointer that could.
pub fn files_over_the_page() -> bool {
    DRAGGED.load(Ordering::Relaxed)
}

pub fn parse_args() -> Option<ShotArgs> {
    let args: Vec<String> = std::env::args().collect();
    let id = args.iter().position(|a| a == "--shot").and_then(|i| args.get(i + 1)).cloned()?;
    let out = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| format!("{id}.png"));
    let size = args.iter().position(|a| a == "--size").and_then(|i| args.get(i + 1)).and_then(|size| size.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
    ACTIVE.store(true, Ordering::Relaxed);
    DRAGGED.store(id == "P06D", Ordering::Relaxed);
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
        "S25" => 430.,
        _ => 0.,
    }
}

/// The section of Settings in a still. `SET:code` and so on: any of them, with sample data.
pub fn section_for(id: &str) -> Option<crate::ui::settings::Section> {
    let name = match id {
        // P08B: the same while a session is open. P33: 200 people with long names.
        "S03" | "S03C" | "S03M" | "S11" | "P08" | "P08B" => "agent",
        // P09R: one of them is recorded.
        "P09" | "P09R" => "shortcuts",
        "S28" => "github",
        "S33" | "S34" | "S35" | "P33" => "members",
        other => other.strip_prefix("SET:")?,
    };
    crate::ui::settings::Section::named(name)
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
    if matches!(id, "RECAP" | "RECAP-BOARD" | "RECAP-MAIL" | "RECAP-TRANSCRIPT") {
        return Some(("a1", "Checkout review", RECAP_NOTES, RECAP_TRANSCRIPT));
    }
    matches!(id, "S25" | "P05").then_some(("a1", "Weekly product sync", NOTES, TRANSCRIPT))
}

pub fn more_open_for(id: &str) -> bool {
    matches!(id, "S12" | "OVERLAY-MORE")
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
        built_in: true,
        reference_ids: Some(vec![]),
    }
}

pub fn base_state() -> AppState {
    let settings = defaults();
    AppState {
        page: Page::Meeting,
        snoozed_until: None,
        calls: Default::default(),
        overlay: OverlayState::default(),
        overlay_visible: false,
        overlay_opacity: 1.0,
        latest_reply: String::new(),
        reply_edit: Default::default(),
        saved_answers: Ok(Default::default()),
        transcript: Default::default(),
        heard_at: Default::default(),
        listen_problem: String::new(),
        listening_status: Default::default(),
        busy: false,
        listening: false,
        meeting_audio: None,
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
        agent_ready: true,
        account: Default::default(),
        has_stt_key: true,
        updates: Default::default(),
        diagnostics: None,
        speech: crate::readiness::Speech::initial(commit_bird_platform::macos_major_version()),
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
        context_reading: vec![],
        context_text: String::new(),
        meetings: vec![],
        meeting_search: String::new(),
        notice: None,
        permission_status: None,
        access: Default::default(),
        microphone_denied: false,
        clock_override: None,
        workbench: Default::default(),
    }
}

const REPLY: &str = "Lead with the rollback: the 2.4 release stays paused until the payment retries pass in staging.\n\nOpen items: Priya owns the retry fix by Thursday; Marco confirms the incident timeline with support.";
const TRANSCRIPT: &str = "Okay, let's get started. The main thing today is the 2.4 release and the payment retry issue we saw on Tuesday.\n\nPriya, can you walk us through where the fix is? Sure, the retry logic double-charges when the gateway times out, so I have a patch in review and I'd like to test it in staging tomorrow.";
const CODE: &str = "**Two Sum** — return the indices of the two numbers that add up to `target`. Each input has exactly one solution.\n\nUse a hash map from value to index and check the complement in one pass.\n\n```python\ndef two_sum(nums, target):\n    seen = {}\n    for i, n in enumerate(nums):\n        if target - n in seen:\n            return [seen[target - n], i]\n        seen[n] = i\n```\n\n- **Time:** O(n), one pass over `nums`.\n- **Space:** O(n) for the map.\n\nEdge case: `[3, 3]` with target 6 returns `[0, 1]`.";
const SHORT_TRANSCRIPT: &str = "Okay, let's get started. The main thing today is the 2.4 release and the payment retry issue we saw on Tuesday. Priya, can you walk us through where the fix is?";

/// A time on this PC in milliseconds: `2026-11-27T10:00`.
fn at(iso: &str) -> i64 {
    chrono::NaiveDateTime::parse_from_str(iso, "%Y-%m-%dT%H:%M").map(|d| d.and_local_timezone(chrono::Local).unwrap().timestamp_millis()).unwrap_or(0)
}

/// A time for every paragraph of a transcript, two minutes apart.
fn heard(text: &str) -> Vec<(usize, i64)> {
    let starts = std::iter::once(0).chain(text.match_indices("\n\n").map(|(at, _)| at));
    starts.enumerate().map(|(n, from)| (from, at("2026-11-27T10:02") + n as i64 * 120_000)).collect()
}

/// State and window for each shot in `docs/commit-bird-workspace.md`.
pub fn shot(id: &str) -> (AppState, ShotWindow) {
    let mut s = base_state();
    let window = match id {
        "AUDIO-QUICK" | "AUDIO-PREP" | "AUDIO-MONITOR" | "AUDIO-REPAIR" => {
            if matches!(id, "AUDIO-MONITOR" | "AUDIO-REPAIR") { s = shot("CONVERSATION").0; }
            if id == "AUDIO-REPAIR" {
                use commit_bird_platform::audio::Reading;
                s.listening_status.observe(12, commit_bird_core::AudioSource::Both, [
                    Some(Reading { disconnected: true, ..Default::default() }),
                    Some(Reading { receiving: true, ..Default::default() }),
                ], None);
            }
            s.meeting_audio = Some(commit_bird_core::AudioSource::Both);
            ShotWindow::Workspace
        }
        id if id.starts_with("ONBOARD-") => {
            s.has_agent_key = false;
            s.has_stt_key = false;
            s.agent_ready = false;
            ShotWindow::Workspace
        }
        "CONVERSATION" | "LIVE-SPLIT" | "SPEAKER" | "SPEAKER-CODE" => {
            use commit_bird_core::workbench::settings::MeetingLayout;
            s = shot(if id == "SPEAKER-CODE" { "P02" } else { "S02" }).0;
            s.workbench.settings.meeting_layout = match id {
                "LIVE-SPLIT" => MeetingLayout::LiveSplit,
                "CONVERSATION" => MeetingLayout::Conversation,
                _ => MeetingLayout::SpeakerFocus,
            };
            s.meeting_audio = Some(commit_bird_core::AudioSource::Both);
            if id != "SPEAKER-CODE" {
                s.transcript = "I can watch checkout errors for the first 24 hours.\n\nWe agreed on 10% to start. Anything above 1% errors and we hold.\n\nCould we just launch to everyone on Thursday? Sales has already announced the date.".into();
                s.latest_reply = "Let's start with **10% on Thursday**. If checkout errors stay below 1% for 24 hours, we can decide on Friday whether to open it up to everyone.".into();
                s.overlay.text = s.latest_reply.clone();
                s.conversation = vec![
                    Turn { question: "What did we decide about the rollout?".into(), answer: "Start with 10% of customers on Thursday. Maya will watch checkout errors and report back on Friday.".into() },
                    Turn { question: "How should I respond to the request for a full launch?".into(), answer: s.latest_reply.clone() },
                ];
            }
            ShotWindow::Workspace
        }
        // A project gets the tickets of the meeting: before it, and in the header during it.
        "AFTER" | "AFTER-IN" => {
            s = shot(if id == "AFTER" { "S01" } else { "CONVERSATION" }).0;
            s.workbench = shot("S20").0.workbench;
            s.page = Page::Meeting;
            if let Some(project) = s.workbench.projects.first().map(|p| p.id.clone()) {
                let workspace = s.workbench.active().id;
                s.workbench.settings.auto_tickets = [(workspace, project)].into();
            }
            ShotWindow::Workspace
        }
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
        // An agent in a remote meeting: its line, what it hears, its end, and the dialog that sends it.
        "AGENT" | "AGENT-HEARD" | "AGENT-END" | "AGENT-LEFT" | "AGENT-FORM" | "AGENT-KEY" => {
            use crate::agents::{AgentForm, AgentView};
            use commit_bird_ai::meeting_agent::AgentStatus;
            s = shot("AFTER").0;
            let agent = &mut s.workbench.agent;
            agent.keys = if id == "AGENT-KEY" { vec![] } else { vec![Default::default()] };
            let said = [
                ("Priya Shah", "Good morning. The login page is broken since the release of Monday. I will repair it before Friday."),
                ("Bob Lima", "Thank you. We also need a page for refunds, support answers these mails by hand every day."),
                ("Ana", "I can talk to support about what they need on that page."),
            ];
            match id {
                "AGENT" => agent.run = Some(AgentView::example(AgentStatus::Waiting, &[])),
                "AGENT-HEARD" => agent.run = Some(AgentView::example(AgentStatus::InMeeting, &said)),
                "AGENT-END" => {
                    let mut run = AgentView::example(AgentStatus::Refused("Nobody let the agent in.".into()), &[]);
                    run.over = true;
                    agent.run = Some(run);
                }
                "AGENT-LEFT" => agent.left = std::sync::Arc::new(vec![commit_bird_core::workbench::agent_runs::AgentRun { id: "x".into(), service: Default::default(), started_at: 0, workspace: None, meeting_id: None }]),
                _ => agent.form = Some(AgentForm::default()),
            }
            s.page = if id == "AGENT-HEARD" { Page::Transcript } else { Page::Meeting };
            ShotWindow::Workspace
        }
        // A voice room: the board beside it, its notes, its end, the list of rooms, and the dialogs.
        "ROOM" | "ROOM-NOTES" | "ROOM-END" | "ROOM-NONE" | "ROOM-CONSENT" | "ROOM-GUEST" | "ROOM-PASS" | "ROOM-SETUP" => {
            use crate::rooms::{RoomForm, RoomStatus, RoomView};
            s = shot("S20").0;
            let project = s.workbench.projects.first().map(|p| p.id.clone()).unwrap_or_default();
            let room = &mut s.workbench.room;
            (room.helper, room.has_secret, room.has_passphrase) = (true, true, true);
            let lines = [
                ("bob", "Good morning. The login page is broken since the release of Monday."),
                ("alice", "I will repair it before Friday, and I tell support today."),
                ("guest.1f", "We see it on our side too, about ten mails since yesterday."),
            ];
            let people = [("alice", "alice"), ("bob", "bob"), ("priya-n", "priya-n"), ("guest.1f", "Guest · Nina Weber")];
            let mut call = RoomView::example("Checkout", &people, "bob", (id != "ROOM").then_some("alice"), if id == "ROOM" { &[] } else { &lines });
            call.project = Some(project.clone());
            if id == "ROOM-END" {
                (call.status, call.notes) = (RoomStatus::Over(crate::rooms::ENDED.into()), None);
                call.people.clear();
            }
            room.call = (id != "ROOM-NONE" && id != "ROOM-SETUP").then_some(call);
            room.form = match id {
                "ROOM-CONSENT" => Some(RoomForm::Notes),
                "ROOM-GUEST" => Some(RoomForm::Guest(project)),
                "ROOM-PASS" => Some(RoomForm::Pass),
                "ROOM-SETUP" => Some(RoomForm::Setup),
                _ => None,
            };
            if id == "ROOM-PASS" {
                use commit_bird_rooms::token::{Pass, RoomKey, token};
                let key = RoomKey { id: "APInobody".into(), secret: "nobody".into() };
                let pass = Pass { address: "wss://rooms.acme.example".into(), token: token(&key, "room", "guest.1f", "Guest · Nina Weber", 1_000, 3_600), passphrase: None, title: Some("Checkout".into()) };
                room.offer = crate::rooms::Offer::read(&commit_bird_core::workbench::keys::Secret(pass.text()), 1_000).ok();
            }
            if id == "ROOM-NOTES" {
                s.page = Page::Transcript;
            }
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
        "TRANSCRIPT-IDLE" | "TRANSCRIPT-LIVE" | "TRANSCRIPT-CLIP" | "TRANSCRIPT-PAUSED" | "TRANSCRIPT-SETUP" => {
            s.page = Page::Transcript;
            s.listening = matches!(id, "TRANSCRIPT-LIVE" | "TRANSCRIPT-CLIP");
            s.live = id != "TRANSCRIPT-CLIP";
            s.has_stt_key = id != "TRANSCRIPT-SETUP";
            if s.listening || id == "TRANSCRIPT-PAUSED" {
                s.session_started_at = Some(Instant::now() - Duration::from_secs(45));
            }
            ShotWindow::Workspace
        }
        "HISTORY-EMPTY" | "PROJECTS-EMPTY" | "CODE-EMPTY" | "PULLS-EMPTY" => {
            s.page = match id {
                "HISTORY-EMPTY" => Page::History,
                "PROJECTS-EMPTY" => Page::Projects,
                "CODE-EMPTY" => Page::Code,
                _ => Page::Pulls,
            };
            ShotWindow::Workspace
        }
        "S07" => {
            s.page = Page::Transcript;
            s.listening = true;
            s.session_started_at = Some(Instant::now() - Duration::from_secs(754));
            s.transcript = TRANSCRIPT.into();
            s.heard_at = heard(&s.transcript).into();
            ShotWindow::Workspace
        }
        // A longer talk, as it is after some minutes.
        "P03" => {
            s = shot("S07").0;
            s.transcript = format!("{TRANSCRIPT}\n\nMarco, what do we tell support? I would send a short timeline today, and the long one after the review. The customers who were charged twice have their money back since Wednesday, all but two, and I call those two this afternoon. I also want one page that says what support can answer and what it has to hand over, because last time three people gave three answers. It does not have to be pretty, it has to be there before the weekend.\n\nFine. Then the release stays paused until the retries pass in staging, and we look at it again on Thursday at ten.").into();
            s.heard_at = heard(&s.transcript).into();
            ShotWindow::Workspace
        }
        // Meeting focus with a conversation and a setup that does not work: the least room there is.
        "LISTEN" | "PAUSED" => {
            s.listening = id == "LISTEN";
            s.session_started_at = Some(Instant::now());
            s.clock_override = Some("00:04".into());
            s.meeting_audio = Some(commit_bird_core::AudioSource::Both);
            ShotWindow::Workspace
        }
        "S01" => ShotWindow::Workspace,
        "P24" => {
            s = shot("S02").0;
            s.session_started_at = None;
            s.clock_override = None;
            s.listening = false;
            s.workbench = workbench();
            s.workbench.focus = true;
            (s.has_agent_key, s.agent_ready) = (false, false);
            s.configuration_error = "Add your API keys in Settings to get started.".into();
            ShotWindow::Workspace
        }
        "S08" => {
            s.page = Page::History;
            s.meetings = meetings();
            ShotWindow::Workspace
        }
        // Enough meetings for a page, some with tickets and one with a long name.
        "P04" => {
            s.page = Page::History;
            s.workbench = workbench();
            let names = ["Checkout redesign kickoff with the payments, support and data platform teams", "Interview: backend engineer", "1:1 with Priya", "Quarterly planning", "Support handover", "Design review"];
            let lines = ["We keep the old checkout for two more weeks and measure both.", "Strong on distributed systems, wants to see the team before an offer.", "Okay, how did the week go? Better than the last one, the on-call was quiet.", "Three goals for the quarter: fewer retries, one support page, and the new board.", "So, the macros are in the shared folder, and the two open cases are in the list.", "The empty states get one sentence and one button."];
            s.meetings = meetings();
            let first = s.meetings[2].clone();
            s.meetings.extend(names.iter().enumerate().map(|(n, name)| {
                let started_at = first.started_at - (n as i64 + 1) * 86_400_000;
                MeetingItem { id: format!("m{n}"), title: name.to_string(), started_at, ended_at: started_at + (n as i64 + 2) * 600_000, has_notes: n % 2 == 0, line: lines[n].into() }
            }));
            ShotWindow::Workspace
        }
        "KIT" => ShotWindow::Kit,
        // Terminals: `COMMIT_BIRD_TRIAL` names the file that says which.
        "TERM" => {
            s.page = Page::Code;
            ShotWindow::Workspace
        }
        "S40" => {
            s.page = Page::Code;
            s.workbench = code_setup();
            ShotWindow::Workspace
        }
        // Its terminals are the ones of the file in `COMMIT_BIRD_TRIAL`, by the name of the tab.
        "S41" => {
            s.page = Page::Code;
            s.workbench = code_session();
            ShotWindow::Workspace
        }
        // The same with the changes of a file, and with more of everything than fits.
        "S41D" => {
            s.page = Page::Code;
            s.workbench = code_session();
            let diff = std::sync::Arc::new(commit_bird_core::workbench::pulls::parse_diff(SAMPLE_PATCH.as_bytes()));
            let read = crate::workbench::pulls::LocalRead { head: "8f39f40".into(), diff, uncommitted: 1, read_at: 1_764_234_000_000 };
            s.workbench.pulls.changes = Some(crate::workbench::pulls::LocalChanges { ticket: SAMPLE_TICKET.into(), repository: "checkout-api".into(), branch: "ticket-1-checkout-retry".into(), read: Some(read) });
            ShotWindow::Workspace
        }
        // The questions before a session is closed, and before the app quits.
        "S41C" => {
            use commit_bird_platform::git::{TreeCheck, TreeState};
            s.page = Page::Code;
            s.workbench = code_session();
            let code = &mut s.workbench.code;
            let check = |at: usize, state| TreeCheck { repository_id: code.sessions[0].worktrees[at].repository_id.clone(), name: code.sessions[0].worktrees[at].name.clone(), path: code.sessions[0].worktrees[at].path.clone(), state };
            let ignored = [".env", "target/", "logs/retry.log"].map(str::to_string).to_vec();
            let trees = vec![check(0, TreeState::Removable { ignored }), check(1, TreeState::Stays { reason: SAMPLE_STAYS.into() })];
            code.close = Some(crate::workbench::code::CloseQuestion { session: "s1".into(), trees, running: 1, checking: false, closing: false });
            ShotWindow::Workspace
        }
        // Pair programming: findings to send, and the question while the author is still open.
        "S41P" | "S41PA" => {
            use commit_bird_core::workbench::reviews::{Finding, Review, Severity, Verdict};
            s.page = Page::Code;
            s.workbench = code_session();
            s.workbench.settings.pair_programming = Some(true);
            let finding = |line, title: &str| Finding { repository: "checkout-api".into(), path: "src/payments/retry.rs".into(), line: Some(line), severity: Severity::High, title: title.into(), detail: String::new() };
            s.workbench.pulls.reviews = std::sync::Arc::new(vec![Review {
                id: "r1".into(),
                ticket_id: SAMPLE_TICKET.into(),
                reviewer: "codex".into(),
                author: Some("Claude Code".into()),
                heads: vec![("checkout-api".into(), "8f39f40".repeat(6))],
                verdict: Verdict::NeedsChanges,
                summary: String::new(),
                findings: vec![finding(41, "The retry has no limit"), finding(77, "The error is lost")],
                created_at: 1_764_234_000_000,
                posted: Vec::new(),
            }]);
            if id == "S41PA" {
                s.workbench.code.pair_ask = Some(("s1".into(), crate::workbench::code::CliKind::Claude));
            }
            ShotWindow::Workspace
        }
        "S41Q" => {
            s.page = Page::Code;
            s.workbench = code_session();
            s.workbench.code.quit = Some(1);
            ShotWindow::Workspace
        }
        "S41L" => {
            s.page = Page::Code;
            s.workbench = code_session();
            code_too_much(&mut s.workbench);
            ShotWindow::Workspace
        }
        "S20" | "S20P" | "S21" | "S45" => {
            s.page = Page::Board;
            s.workbench = shared_board(false);
            s.workbench.people.people = people(true).people.people;
            ShotWindow::Workspace
        }
        "S22" => {
            s.page = Page::Board;
            ShotWindow::Workspace
        }
        "S23" => {
            s.page = Page::Projects;
            s.workbench = organization();
            ShotWindow::Workspace
        }
        // The same page without GitHub.
        "S23P" => {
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
            use commit_bird_core::workbench::RepositoryRole::*;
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
            use commit_bird_core::workbench::OrganizationRole;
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
            let w = &s.workbench;
            let drafts: Vec<_> = w.tickets.iter().filter(|t| w.shared.selected.contains(&t.id)).cloned().collect();
            let mut dialog = PublishDialog::new(w.active(), w.project("p1").unwrap(), &drafts).unwrap();
            dialog.check = Some(BoardCheck::Private);
            dialog.excerpt.insert("t3".into());
            s.workbench.shared.publish = Some(dialog);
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
        "RECAP" | "RECAP-BOARD" | "RECAP-MAIL" | "RECAP-TRANSCRIPT" => {
            use commit_bird_core::workbench::meetings::{MeetingExtras, Speaker};
            let speakers = ["Maya", "Leo", "You"].map(|name| Speaker { name: name.to_owned(), login: None }).to_vec();
            std::sync::Arc::make_mut(&mut s.workbench.meeting_extras).insert("a1".into(), MeetingExtras { speakers, ..Default::default() });
            s.page = Page::History;
            s.meetings = meetings();
            s.meetings[0].title = "Checkout review".into();
            s.meetings[0].started_at = at("2026-12-16T10:00");
            s.meetings[0].ended_at = at("2026-12-16T10:24");
            ShotWindow::Workspace
        }
        "S25" | "P05" => {
            s.page = Page::History;
            s.meetings = meetings();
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
        "P06" | "P06D" => {
            s = shot("S09").0;
            let file = |id: &str, name: &str, size, error: Option<&str>| ContextFile { id: id.into(), name: name.into(), size, added_at: "2026-11-27T09:00:00.000Z".into(), available: error.is_none(), error: error.map(Into::into) };
            s.context_files.push(file("f3", "Support macros and escalation paths for the new checkout, second half of 2026, with the answers that were agreed with legal and the payments team.docx", 88000, None));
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
            let own = ModeInfo { id: "release-review".into(), title: "Release review".into(), group: None, description: None, built_in: false, reference_ids: Some(vec!["f1".into()]), instructions: "We decide if the release goes out.\nAsk for the state of each open risk, and say what is missing for a decision.".into() };
            s.modes.push(own);
            s.selected_mode = "release-review".into();
            ShotWindow::Workspace
        }
        "S10" => {
            s.page = Page::Modes;
            s.modes = full_modes();
            ShotWindow::Workspace
        }
        "S11" | "P08" | "P09" | "P09R" => {
            s.page = Page::Settings;
            ShotWindow::Workspace
        }
        "P08B" => {
            s.page = Page::Settings;
            s.listening = true;
            s.live = true;
            s.session_started_at = Some(Instant::now() - Duration::from_secs(754));
            ShotWindow::Workspace
        }
        "P33" => {
            use crate::people::{Person, Who};
            s.page = Page::Settings;
            s.workbench = people(true);
            if let Some(read) = s.workbench.people.people.as_mut() {
                let long = "a-contributor-with-the-longest-login-github-allows";
                if let Ok(people) = read.people.as_mut() {
                    people.rows.extend((0..196).map(|n| Person { login: format!("{long}-{n}"), role: "Member".into(), manages: false }));
                }
                if let Some(Ok(pending)) = read.pending.as_mut() {
                    pending.rows[1].who = Who::Email(format!("{long}.and.more@a-department.of-a-company-with-a-long-name.example"));
                    pending.rows[1].inviter = long.into();
                }
            }
            ShotWindow::Workspace
        }
        // Codex answers, and it is on this PC (S03C) or not (S03M).
        "S03C" | "S03M" => {
            use crate::workbench::code::{CliInfo, CliKind};
            s.page = Page::Settings;
            s.settings.insert("AGENT_PROVIDER".into(), "codex".into());
            s.settings.insert("AGENT_MODEL".into(), "cli-default".into());
            let path = (id == "S03C").then(|| "C:\\Users\\alice\\AppData\\Local\\OpenAI\\Codex\\bin\\6345be12207e4cb0\\codex.exe".into());
            s.workbench.code.clis = vec![CliInfo { kind: CliKind::Codex, path }];
            ShotWindow::Workspace
        }
        id if id.starts_with("SET:") => {
            use crate::workbench::code::{CliInfo, CliKind, ShellInfo};
            s.page = Page::Settings;
            s.workbench = organization();
            s.workbench.repo_folders = vec!["C:\\code".into(), "D:\\work\\acme-tools".into()];
            s.workbench.code.clis = vec![
                CliInfo { kind: CliKind::Claude, path: Some("C:\\Users\\alice\\.local\\bin\\claude.exe".into()) },
                CliInfo { kind: CliKind::Codex, path: None },
            ];
            s.workbench.code.shells = vec![ShellInfo { id: "powershell".into(), name: "Windows PowerShell".into() }];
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
            s.overlay = OverlayState { status: Status::Error, text: "Add your API keys in Commit Bird → Settings to get started.".into(), label: None };
            ShotWindow::Overlay { transcript_open: false }
        }
        "CUE-READY" => {
            s.workbench.settings.overlay_layout = commit_bird_core::workbench::settings::OverlayLayout::CueStrip;
            s.overlay = OverlayState {
                status: Status::Idle,
                text: "Recording stopped. Commit Bird is ready when you are.".into(),
                label: None,
            };
            ShotWindow::Overlay { transcript_open: false }
        }
        "GLANCE" | "CUE-STRIP" | "SIDECAR" | "OVERLAY-MORE" => {
            use commit_bird_core::workbench::settings::OverlayLayout;
            let layout = match id {
                "CUE-STRIP" => OverlayLayout::CueStrip,
                "SIDECAR" => OverlayLayout::Sidecar,
                _ => OverlayLayout::Glance,
            };
            s.workbench.settings.overlay_layout = layout;
            let question = "Can we still ship on Friday?";
            let answer = "Let’s keep Friday as the target. Priya will test the payment fix on Thursday. If retries no longer cause duplicate charges, we can ship.";
            s.latest_reply = answer.into();
            s.overlay = OverlayState { status: Status::Answer, text: answer.into(), label: None };
            s.conversation = vec![Turn { question: question.into(), answer: answer.into() }];
            if layout == OverlayLayout::Sidecar {
                let said = [("Priya", "The fix is in staging. I can test payment retries on Thursday."), ("Maya", question)];
                let people = [("Priya", "Priya"), ("Maya", "Maya")];
                s.workbench.room.call = Some(crate::rooms::RoomView::example("Checkout", &people, "Maya", Some("Priya"), &said));
            } else {
                s.listening = true;
                s.session_started_at = Some(Instant::now() - Duration::from_secs(756));
                s.clock_override = Some("12:36".into());
            }
            ShotWindow::Overlay { transcript_open: layout == OverlayLayout::Sidecar }
        }
        "S04" => {
            s.overlay = OverlayState { status: Status::Idle, text: String::new(), label: Some("Ready".into()) };
            ShotWindow::Overlay { transcript_open: false }
        }
        "S05" => {
            s.selected_mode = "coding-interview".into();
            s.latest_reply = CODE.into();
            s.conversation = vec![Turn { question: "Solve the problem in my screenshot".into(), answer: CODE.into() }];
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
        "S42" | "S43" | "S44" => {
            s.page = Page::Pulls;
            s.workbench = pulls(id);
            ShotWindow::Workspace
        }
        _ => ShotWindow::Workspace,
    };
    (s, window)
}

fn meetings() -> Vec<MeetingItem> {
    vec![
        MeetingItem { id: "a1".into(), title: "Weekly product sync".into(), started_at: at("2026-11-27T10:00"), ended_at: at("2026-11-27T10:42"), has_notes: true, line: "The 2.4 release stays paused until the payment retries pass in staging.".into() },
        MeetingItem { id: "a2".into(), title: "Payment retry incident review".into(), started_at: at("2026-11-26T15:30"), ended_at: at("2026-11-26T15:58"), has_notes: true, line: "Two customers were charged twice; the gateway timed out and the retry did not know.".into() },
        MeetingItem { id: "a3".into(), title: "Meeting · Nov 24, 2026, 9:05 AM".into(), started_at: at("2026-11-24T09:05"), ended_at: at("2026-11-24T09:17"), has_notes: false, line: "Morning. Short one today, I only want to go through the open reviews.".into() },
    ]
}

const RECAP_NOTES: &str = "## Summary
The team approved a limited checkout launch for Thursday. On Friday, they’ll review errors and decide whether to expand access.

## Decisions
- Keep the first rollout to 10% of customers. [04:18]
- Roll back if checkout errors exceed 1%. [09:42]

## Action items
- You: Share the rollout plan with Support (by Wed, Dec 16)
- Leo: Set up checkout error alerts (by Thu, Dec 17)
- Maya: Share the checkout error report (by Fri, Dec 18)";

const RECAP_TRANSCRIPT: &str = "Maya: [04:18] Let’s start with ten percent of customers on Thursday.\n\nLeo: [09:42] Roll back if checkout errors exceed one percent. I’ll set up alerts on Thursday.\n\nYou: I’ll share the plan with Support today.\n\nMaya: I’ll send the report on Friday.";

const NOTES: &str = "## Decisions\n- The 2.4 release stays paused until the payment retries pass in staging.\n- Support gets a short timeline of the incident.\n\n## Action items\n- Priya: retry fix by Thursday.\n- Marco: incident timeline with support.";

/// The same board in the organization workspace `acme-tools` (account alice), with the
/// access of each repository as the last refresh said it.
fn organization() -> crate::workbench::WorkbenchState {
    use commit_bird_core::workbench::{RepositoryAccess, Workspace, WorkspaceKind};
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
                r.access = roles.iter().find(|(name, ..)| *name == r.id).map(|(_, role, public)| RepositoryAccess { role: role.to_string(), public: Some(*public), checked_at: crate::workbench::now_ms() - 130_000 });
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
    use commit_bird_core::workbench::{RemoteTicket, Synced};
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
                    t.updated_at = crate::workbench::now_ms() as i64 - 300_000;
                    let mut shared = remote(11, None, Synced { title: "Add an alert for charges".into(), ..now.clone() });
                    shared.theirs = Some(Synced { title: "Alert on duplicate charges within 5 minutes".into(), ..now });
                    Some(shared)
                }
                4 => Some(remote(12, Some("bob"), now)),
                6 => Some(remote(13, None, now)),
                7 => Some(remote(14, Some("alice"), now)),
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
    let days_ago = |days: i64| commit_bird_core::history::iso_string(crate::workbench::now_ms() as i64 - days * 86_400_000 - 60_000).unwrap_or_default();
    let pending = vec![
        Pending { id: 41, who: Who::Login("lena-fischer".into()), role: "Member".into(), inviter: "priya-n".into(), date: days_ago(3), expired: false },
        Pending { id: 42, who: Who::Email("joao@acme.example".into()), role: "Member".into(), inviter: "alice".into(), date: days_ago(1), expired: false },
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

/// A ticket with two repositories that is about to be started; Codex is not installed.
fn code_setup() -> crate::workbench::WorkbenchState {
    use crate::workbench::code::{CliInfo, CliKind, Phase, Setup, ShellInfo};
    use commit_bird_core::workbench::RepoPurpose;
    use commit_bird_core::workbench::sessions::{PlannedBase, PlannedTree, SessionPlan, TicketFolder};
    let mut w = workbench();
    let ticket = w.all_tickets.iter().find(|t| t.approved() && t.project_id.is_some()).cloned().expect("an approved ticket");
    let folder = std::path::PathBuf::from(format!("C:\\Users\\alice\\Commit Bird\\sessions\\ticket-{}-checkout-retry", ticket.number));
    let branch = format!("ticket-{}-checkout-retry", ticket.number);
    let tree = |name: &str, commit: &str| PlannedTree {
        repository_id: name.into(),
        name: name.into(),
        github: Some(format!("example/{name}")),
        original: format!("D:\\code\\{name}").into(),
        path: folder.join(name),
        default_branch: Some("main".into()),
        branch: branch.clone(),
        base: Some(PlannedBase { branch: "main".into(), commit: commit.repeat(6), local: false }),
    };
    let plan = SessionPlan {
        ticket: ticket.clone(),
        include_excerpt: false,
        folder: folder.clone(),
        trees: vec![tree("checkout-api", "8f39f40"), tree("storefront-web", "5476eef")],
        references: vec![TicketFolder { name: "payments-sdk".into(), purpose: RepoPurpose::Reference, path: None, branch: None, base_branch: None }],
        notes: vec!["Files git does not track, such as .env, are not in the new folders. Copy what the work needs.".into()],
    };
    let code = &mut w.code;
    code.ticket = Some(ticket.id.clone());
    code.clis = vec![CliInfo { kind: CliKind::Claude, path: Some("claude.exe".into()) }, CliInfo { kind: CliKind::Codex, path: None }];
    code.shells = vec![ShellInfo { id: "powershell".into(), name: "Windows PowerShell".into() }, ShellInfo { id: "git-bash".into(), name: "Git Bash".into() }];
    code.setup = Some(Setup {
        ticket: ticket.id,
        phase: Phase::Ready,
        plan: Some(std::sync::Arc::new(plan)),
        problems: vec![],
        error: None,
        left: vec![],
        shell: Some("powershell".into()),
        cli: Some(CliKind::Claude),
        cli_missing: None,
        include_excerpt: false,
        made: 0,
        cancelling: false,
    });
    w
}

/// Pull requests of the organization workspace for S42 to S44: five that exist, work that has
/// none yet, and one that is open with its files, what people said and an Auto-review.
fn pulls(id: &str) -> crate::workbench::WorkbenchState {
    use crate::workbench::pulls::{PullRow, PullView, TicketPulls};
    use commit_bird_core::workbench::pulls::{Checks, Progress, PullDetails, PullRef, PullReview, PullState, ReviewState, parse_diff};
    use commit_bird_core::workbench::reviews::{Finding, Review, Severity, Verdict};
    use commit_bird_core::workbench::sessions::{CodeSession, SessionTree, session_branch};
    use std::sync::Arc;
    const MINUTE: i64 = 60_000;
    const HOUR: i64 = 60 * MINUTE;
    const HEAD: &str = "8f3c1d27a94be06512cd7f8390ab41e6c5d2f7b8";
    let now = crate::workbench::now_ms() as i64;
    let mut w = organization();
    // Named as the app names them.
    let branches: BTreeMap<u64, String> = w.tickets.iter().map(|t| (t.number, session_branch(t))).collect();
    let checks = |passed, failed, running| Checks { passed, failed, running, incomplete: false };
    let pull = |name: &str, number, draft, state| PullRef::new(&format!("acme-tools/{name}"), number, draft, state, HEAD, now - 2 * MINUTE).unwrap();
    let rows: Vec<PullRow> = [
        (7, pull("help-center", 58, false, PullState::Open), "Explain refunds in the help center", checks(2, 0, 0), "Approved", 26 * HOUR),
        (4, pull("checkout-api", 214, true, PullState::Open), "Reuse one idempotency key for every payment retry", checks(6, 0, 2), "Commented", 3 * HOUR),
        (3, pull("checkout-api", 211, false, PullState::Open), "Add an alert for duplicate charges", checks(7, 1, 0), "Changes requested", 29 * HOUR),
        (2, pull("checkout-api", 206, false, PullState::Merged), "Pause the 2.4 rollout from the release page", checks(8, 0, 0), "Approved", 75 * HOUR),
        (1, pull("storefront-web", 341, false, PullState::Merged), "Show the retry state on the order page", checks(5, 0, 0), "Approved", 98 * HOUR),
    ]
    .into_iter()
    .map(|(number, pull, title, checks, review, age)| PullRow {
        ticket: format!("t{number}"),
        ticket_number: number,
        ticket_title: title.into(),
        name: pull.repository.split('/').nth(1).unwrap().into(),
        title: title.into(),
        branch: branches[&number].clone(),
        checks: Some(checks),
        review: Some(review),
        opened_at: Some(now - age),
        problem: None,
        pull,
    })
    .collect();
    let session = |number: u64, name: &str, pull: Option<PullRef>| CodeSession {
        id: format!("s{number}"),
        ticket_id: format!("t{number}"),
        ticket_number: number,
        workspace: "w1".into(),
        folder: format!("D:\\code\\sessions\\{number}").into(),
        created_at: now - number as i64 * HOUR,
        updated_at: now - MINUTE,
        worktrees: vec![SessionTree {
            repository_id: name.into(),
            name: name.into(),
            github: Some(format!("acme-tools/{name}")),
            original: format!("D:\\code\\{name}").into(),
            path: format!("D:\\code\\sessions\\{number}\\{name}").into(),
            branch: branches[&number].clone(),
            base_branch: "main".into(),
            base_commit: HEAD.into(),
            no_change: false,
            pull,
        }],
        display_name: None,
        author_cli: Some("claude".into()),
        shell: None,
        closed: false,
        ticket_file_hash: None,
        pair_sent: Vec::new(),
        findings_hash: None,
    };
    w.code.sessions = Arc::new(rows.iter().map(|row| session(row.ticket_number, &row.name, Some(row.pull.clone()))).chain([session(5, "checkout-api", None)]).collect());
    let s = &mut w.pulls;
    let waits = |note: &str| TicketPulls { progress: Progress::Working, notes: vec![note.into()], offer: None, moving: false };
    s.tickets.insert("t4".into(), waits("checkout-api: pull request #214 is still a draft."));
    s.tickets.insert("t5".into(), waits("checkout-api: 3 commits, and no pull request yet."));
    s.reviewer.insert("t4".into(), Ok("codex"));
    s.read_at = Some((now - 2 * MINUTE) as u64);
    s.reviews = Arc::new(vec![Review {
        id: "r1".into(),
        ticket_id: "t4".into(),
        reviewer: "codex".into(),
        author: Some("claude".into()),
        heads: vec![("checkout-api".into(), HEAD.into())],
        verdict: Verdict::NeedsChanges,
        summary: "The same key now goes out with every attempt, which fixes the double charge. One case is still open: a payment that is charged a second time on purpose gets the key of the first one.".into(),
        findings: vec![
            Finding {
                repository: "checkout-api".into(),
                path: "services/payments/idempotency.ts".into(),
                line: Some(5),
                severity: Severity::High,
                title: "A second charge of the same payment is never made".into(),
                detail: "The key only has the id of the payment in it. When support charges it again after a refund, the gateway answers with the first charge and nothing is booked.".into(),
            },
            Finding {
                repository: "checkout-api".into(),
                path: "services/payments/retry.ts".into(),
                line: Some(39),
                severity: Severity::Medium,
                title: "Errors that are not a timeout are logged as a failed attempt".into(),
                detail: "A declined card then looks like a problem of the gateway in the payment log.".into(),
            },
            Finding {
                repository: "checkout-api".into(),
                path: "services/payments/retry.test.ts".into(),
                line: Some(12),
                severity: Severity::Low,
                title: "No test covers the longest wait".into(),
                detail: String::new(),
            },
        ],
        created_at: now - 12 * MINUTE,
        posted: vec![],
    }]);
    if id != "S42" {
        let diff = parse_diff(PATCH.as_bytes());
        let row = rows[1].clone();
        let sum = |count: fn(&commit_bird_core::workbench::pulls::FileDiff) -> u64| diff.files.iter().map(count).sum();
        s.open = Some((row.pull.repository.clone(), row.pull.number));
        s.details = Some(Arc::new(PullView {
            details: PullDetails {
                title: row.title.clone(),
                author: "alice".into(),
                branch: row.branch.clone(),
                base: "main".into(),
                additions: sum(|f| f.additions),
                deletions: sum(|f| f.deletions),
                changed_files: diff.files.len() as u64,
                commits: 3,
                checks: checks(6, 0, 2),
                pull: row.pull,
            },
            body: "The retry sent a second charge when the gateway timed out after the first one succeeded.\n\nEvery attempt of a payment now sends the same key. The payment log has it too.".into(),
            opened_at: row.opened_at,
            diff: Arc::new(diff),
            reviews: Arc::new(vec![PullReview { author: "priya-n".into(), state: ReviewState::Commented, commit: HEAD.into(), body: "Nice and small. Can you say in the docs how long the gateway keeps a key?".into() }]),
            read_at: now - 2 * MINUTE,
        }));
    }
    if id == "S44" {
        s.last_review = Some("r1".into());
    }
    s.list = Arc::new(rows);
    w
}

/// The changes of the pull request in S43.
const PATCH: &str = r#"diff --git a/docs/payments.md b/docs/payments.md
index 35b1c37..8b75113 100644
--- a/docs/payments.md
+++ b/docs/payments.md
@@ -1,4 +1,4 @@
 # Payments
 
-A payment is tried three times.
-The wait grows with every attempt.
+A payment is tried three times, with the same idempotency key.
+The wait doubles with every attempt, up to five seconds.
diff --git a/package.json b/package.json
index d836a43..31e1574 100644
--- a/package.json
+++ b/package.json
@@ -1,5 +1,5 @@
 {
   "name": "checkout-api",
-  "version": "2.4.0",
+  "version": "2.4.1",
   "private": true
 }
diff --git a/services/payments/idempotency.ts b/services/payments/idempotency.ts
new file mode 100644
index 0000000..28c1153
--- /dev/null
+++ b/services/payments/idempotency.ts
@@ -0,0 +1,6 @@
+import { createHash } from "node:crypto";
+
+/** The key of a payment: the same for every attempt, on every server. */
+export function idempotencyKey(paymentId: string) {
+  return createHash("sha256").update(`charge:${paymentId}`).digest("hex");
+}
diff --git a/services/payments/retry.test.ts b/services/payments/retry.test.ts
index cb144ae..488390a 100644
--- a/services/payments/retry.test.ts
+++ b/services/payments/retry.test.ts
@@ -5,3 +5,10 @@ test("stops after three attempts", async () => {
   await expect(chargeWithRetry(charge)).rejects.toThrow("timed out");
   expect(gateway.charge).toHaveBeenCalledTimes(3);
 });
+
+test("sends one key with every attempt", async () => {
+  gateway.charge.mockRejectedValueOnce(timeout()).mockResolvedValue(charged);
+  await chargeWithRetry(charge);
+  const keys = gateway.charge.mock.calls.map(([, options]) => options.idempotencyKey);
+  expect(new Set(keys).size).toBe(1);
+});
diff --git a/services/payments/retry.ts b/services/payments/retry.ts
index 1dc8e0d..dec6839 100644
--- a/services/payments/retry.ts
+++ b/services/payments/retry.ts
@@ -1,8 +1,10 @@
 import { gateway } from "../gateway";
 import { log } from "../log";
+import { idempotencyKey } from "./idempotency";
 
 const MAX_ATTEMPTS = 3;
 const FIRST_WAIT_MS = 400;
+const LONGEST_WAIT_MS = 5_000;
 
 export interface Charge {
   paymentId: string;
@@ -21,16 +23,21 @@ export interface Charge {
   currency: string;
 }
 
-/** Charges a payment, and tries again when the gateway does not answer. */
+/**
+ * Charges a payment, and tries again when the gateway does not answer. Every attempt sends the
+ * same key, so that the gateway charges once, also when its first answer got lost.
+ */
 export async function chargeWithRetry(charge: Charge) {
+  const key = idempotencyKey(charge.paymentId);
   for (let attempt = 1; attempt <= MAX_ATTEMPTS; attempt++) {
     try {
-      const result = await gateway.charge(charge);
-      log.info("payment charged", { paymentId: charge.paymentId, attempt });
+      const result = await gateway.charge(charge, { idempotencyKey: key });
+      log.info("payment charged", { paymentId: charge.paymentId, attempt, key });
       return result;
     } catch (error) {
+      log.warn("payment attempt failed", { paymentId: charge.paymentId, attempt, key });
       if (!isTimeout(error) || attempt === MAX_ATTEMPTS) throw error;
-      await wait(FIRST_WAIT_MS * attempt);
+      await wait(Math.min(FIRST_WAIT_MS * 2 ** attempt, LONGEST_WAIT_MS));
     }
   }
   throw new Error("unreachable");
"#;

/// The ticket of the samples of the Code page.
pub const SAMPLE_TICKET: &str = "t1";
pub const BOARD_MENU_TICKET: u64 = 4;

const SAMPLE_STAYS: &str = "2 files are not committed.";

const SAMPLE_PATCH: &str = "diff --git a/src/payments/retry.rs b/src/payments/retry.rs\nindex 3f1c2aa..91b7d04 100644\n--- a/src/payments/retry.rs\n+++ b/src/payments/retry.rs\n@@ -1,9 +1,12 @@\n use std::time::Duration;\n \n-use crate::gateway::{Charge, Gateway};\n+use crate::gateway::{Charge, Declined, Gateway};\n+\n+/// A card that was declined is not asked again.\n+const MAX_ATTEMPTS: u32 = 4;\n \n pub struct Retry {\n     first_wait: Duration,\n }\n \n impl Retry {\n@@ -54,12 +57,18 @@ impl Retry {\n     pub async fn charge(&self, gateway: &Gateway, charge: &Charge) -> Result<(), Declined> {\n-        loop {\n-            if gateway.charge(charge).await.is_ok() {\n-                return Ok(());\n+        for attempt in 0.. {\n+            match gateway.charge(charge).await {\n+                Ok(()) => return Ok(()),\n+                Err(declined) if declined.is_final() => return Err(declined),\n+                Err(_) if attempt >= MAX_ATTEMPTS => return Err(Declined::GaveUp(attempt)),\n+                Err(_) => {}\n             }\n-            sleep(self.first_wait).await;\n+            let wait = self.first_wait * 2u32.pow(attempt);\n+            tracing::info!(attempt, ?wait, order = %charge.order, \"the card was declined, so the charge waits before it is sent again with the same key\");\n+            sleep(wait).await;\n         }\n+        unreachable!()\n     }\n }\n";

/// Long names, many files and tabs, an error, a move that failed, a terminal that ended.
fn code_too_much(w: &mut crate::workbench::WorkbenchState) {
    use crate::workbench::code::{Ended, TicketMove, WorkFile};
    let long = "Show the retry state on the order page and keep it right while the payment provider answers slowly or not at all";
    let mut tickets = w.all_tickets.to_vec();
    tickets.iter_mut().filter(|t| t.id == SAMPLE_TICKET).for_each(|t| t.title = long.into());
    w.all_tickets = tickets.into();
    let code = &mut w.code;
    let first = code.tabs[0].clone();
    code.tabs.extend((3..12).map(|n| crate::workbench::code::Tab { id: format!("t{n}"), title: format!("npm run build --workspace packages/storefront-{n}"), bell: n == 4, ..first.clone() }));
    code.tabs[0].running = false;
    code.tabs[0].program = false;
    code.tabs[0].exit = Some(Ended { code: 1, killed: false });
    code.moves.insert(SAMPLE_TICKET.into(), TicketMove::Failed("GitHub did not answer. The session is open, but the ticket is still in To do.".into()));
    let work = code.work.get_mut("s1").expect("the work");
    work.error = Some("The folders could not be read. This is the read before.".into());
    let mut trees = work.trees.to_vec();
    trees[0].name = "checkout-api-with-a-name-that-is-much-longer-than-the-column".into();
    trees[0].branch = "ticket-1-show-the-retry-state-on-the-order-page-and-keep-it-right".into();
    trees[0].files = (0..200).map(|n| WorkFile { path: format!("src/payments/providers/a_module_with_a_long_name_{n}.rs"), added: Some(n * 13), removed: (n % 3 == 0).then_some(n) }).collect();
    trees[1].error = Some("The folder is gone.".into());
    work.trees = trees.into();
}

/// The session of the same ticket: Claude Code at work in one terminal, a shell in the other.
fn code_session() -> crate::workbench::WorkbenchState {
    use crate::workbench::code::{CliKind, Tab, TabKind, TreeRead, WorkFile, WorkRead};
    use commit_bird_core::workbench::sessions::{CodeSession, SessionTree};
    let mut w = code_setup();
    let plan = w.code.setup.take().and_then(|setup| setup.plan).expect("a plan");
    let session = CodeSession {
        id: "s1".into(),
        ticket_id: plan.ticket.id.clone(),
        ticket_number: plan.ticket.number,
        workspace: plan.ticket.workspace.clone(),
        folder: plan.folder.clone(),
        created_at: 1_764_234_000_000,
        updated_at: 1_764_234_000_000,
        worktrees: plan
            .trees
            .iter()
            .map(|t| SessionTree {
                repository_id: t.repository_id.clone(),
                name: t.name.clone(),
                github: t.github.clone(),
                original: t.original.clone(),
                path: t.path.clone(),
                branch: t.branch.clone(),
                base_branch: "main".into(),
                base_commit: "8f39f40".repeat(6),
                no_change: false,
                pull: None,
            })
            .collect(),
        display_name: None,
        author_cli: Some("Claude Code".into()),
        shell: Some("powershell".into()),
        closed: false,
        ticket_file_hash: None,
        pair_sent: Vec::new(),
        findings_hash: None,
    };
    let tab = |id: &str, title: &str, kind, program| Tab {
        id: id.into(),
        session: "s1".into(),
        name: title.into(),
        title: title.into(),
        kind,
        starting: false,
        running: true,
        program,
        exit: None,
        started_at: 1_764_234_000_000,
        bell: false,
    };
    let file = |path: &str, added, removed| WorkFile { path: path.into(), added: Some(added), removed: Some(removed) };
    let tree = |at: usize, ahead, files: Vec<WorkFile>, open: &[&str]| TreeRead {
        repository: session.worktrees[at].repository_id.clone(),
        name: session.worktrees[at].name.clone(),
        branch: session.worktrees[at].branch.clone(),
        ahead,
        files,
        open_files: open.iter().map(|path| path.to_string()).collect(),
        ..TreeRead::default()
    };
    let api = vec![file("src/payments/retry.rs", 84, 12), file("src/payments/mod.rs", 3, 1), file("tests/retry_after_decline.rs", 61, 0)];
    let trees = vec![tree(0, 2, api, &["src/payments/limits.rs"]), tree(1, 0, vec![], &[])];
    let code = &mut w.code;
    code.tabs = vec![tab("t1", "Claude Code", TabKind::Cli(CliKind::Claude), true), tab("t2", "Windows PowerShell", TabKind::Shell, false)];
    code.active = Some("t1".into());
    code.work.insert("s1".into(), WorkRead { at: 1_764_234_000_000, loading: false, error: None, trees: trees.into() });
    code.sessions = vec![session].into();
    w
}

/// Two projects and eight tickets, for the stills of the WORK pages.
fn workbench() -> crate::workbench::WorkbenchState {
    use commit_bird_core::workbench::{Approval, Project, Readiness, RepoPurpose, Repository, Ticket, TicketRepository, TicketStatus};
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
        workspace: commit_bird_core::workbench::PERSONAL_WORKSPACE.into(),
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
            suggested_owner: None,
            status,
            workspace: commit_bird_core::workbench::PERSONAL_WORKSPACE.into(),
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
    let ready = projects.iter().flat_map(|p| p.repositories.iter()).filter(|r| r.path.is_some()).map(|r| (r.id.clone(), Readiness::Ready)).collect();
    crate::workbench::WorkbenchState {
        all_tickets: Arc::new(tickets.clone()),
        all_projects: Arc::new(projects.clone()),
        tickets: Arc::new(tickets),
        projects: Arc::new(projects),
        readiness: Arc::new(ready),
        focus_hotkey: "Alt+Shift+M".into(),
        repo_folders: vec!["D:\\code".into()],
        ..Default::default()
    }
}

/// The eleven built-in modes as the original lists them (titles, groups, icons).
pub fn full_modes() -> Vec<ModeInfo> {
    commit_bird_core::modes::MeetingModes::new(std::env::temp_dir().join("commit-bird-shot-modes-none.json"))
        .list()
        .modes
        .into_iter()
        .map(|m| ModeInfo {
            id: m.mode.id,
            title: m.mode.title,
            group: m.mode.group,
            description: m.mode.description,
            instructions: m.mode.instructions,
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
    use commit_bird_core::workbench::TicketStatus;

    #[test]
    fn the_workbench_stills_show_what_the_shot_list_asks_for() {
        let state = |id: &str| shot(id).0;
        let board = state("S20");
        assert_eq!(board.page, Page::Board);
        for status in TicketStatus::ALL {
            assert_eq!(board.workbench.column(status).len(), 2, "{status:?}");
        }
        let actions = state("S45");
        assert_eq!(actions.page, Page::Board);
        let menu = actions.workbench.tickets.iter().find(|t| t.number == BOARD_MENU_TICKET).unwrap();
        assert!(menu.is_shared());
        assert_eq!(menu.status, TicketStatus::InProgress);
        let project = actions.workbench.projects.iter().find(|p| Some(&p.id) == menu.project_id.as_ref()).unwrap();
        assert_eq!(project.workspace, menu.workspace);
        assert_eq!(project.board_repository.as_deref(), Some(menu.remote.as_ref().unwrap().repository.as_str()));
        let ticket = open_ticket_for("S21").unwrap();
        let open = board.workbench.tickets.iter().find(|t| t.id == ticket).unwrap().clone();
        let purposes: Vec<String> = open.repositories.iter().map(|r| format!("{:?}", r.purpose)).collect();
        assert_eq!(purposes, ["Change", "Reference"]);
        let empty = state("S22");
        assert!(empty.page == Page::Board && empty.workbench.tickets.is_empty());
        let projects = state("S23");
        let w = &projects.workbench;
        use commit_bird_core::workbench::Readiness::{NotOnThisPc, Ready};
        let ready: Vec<_> = w.projects[0].repositories.iter().map(|r| w.repository_status(r)).collect();
        assert_eq!((projects.page, ready), (Page::Projects, vec![Some(Ready), Some(Ready), Some(NotOnThisPc)]));
        let focus = state("S24");
        assert!(focus.page == Page::Meeting && focus.focus_active() && !focus.session_open());
        let history = state("S25");
        let (meeting, ..) = open_meeting_for("S25").unwrap();
        assert!(history.page == Page::History && history.meetings.iter().any(|m| m.id == meeting));
        assert!(history.workbench.meeting_count(meeting) > 0);
        // The GitHub stills: which workspace is active, roles as text, accounts, the panel.
        use crate::ui::settings::Section;
        assert_eq!([section_for("P08"), section_for("P09"), section_for("S28"), section_for("S33"), section_for("SET:code")], [Section::Agent, Section::Shortcuts, Section::Github, Section::People, Section::Code].map(Some));
        assert!(section_for("S20").is_none() && section_for("SET:nothing").is_none());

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
        assert_eq!(dialog.drafts.len(), 2);
        assert!(dialog.drafts.iter().all(|d| publish.tickets.iter().any(|t| t.id == d.id && !t.is_shared() && t.project_id.as_deref() == Some("p1"))));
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
        let code = state("S40").workbench.code;
        assert!(code.current().is_none() && code.setup.is_some_and(|s| s.can_start() && s.plan.unwrap().trees.len() == 2));
        let code = state("S41").workbench.code;
        assert!(code.current().is_some_and(|s| code.tabs_of(&s.id).len() == 2) && code.tabs.iter().any(|t| t.program));
        // No em dashes in the new sample texts.
        assert!(!format!("{:?} {NOTES}", board.workbench).contains(['\u{2014}', '\u{2013}']));
    }
    #[test]
    fn the_pull_request_stills_show_what_the_shot_list_asks_for() {
        let state = |id: &str| shot(id).0;
        let list = state("S42");
        let s = &list.workbench.pulls;
        assert!(list.page == Page::Pulls && s.open.is_none() && s.list.len() == 5);
        // Every pull request belongs to a ticket of the board that changes that repository.
        for row in s.list.iter() {
            let ticket = list.workbench.tickets.iter().find(|t| t.id == row.ticket).unwrap();
            assert!(commit_bird_core::workbench::sessions::is_session_branch(&row.branch), "{}", row.branch);
            assert!(ticket.number == row.ticket_number && ticket.repositories.iter().any(|r| r.repository_id == row.name), "{}", row.title);
        }
        let files = state("S43").workbench.pulls;
        let view = files.details.unwrap();
        assert_eq!((view.diff.files.len(), view.diff.cut, files.last_review), (5, false, None));
        assert!(view.diff.files.iter().any(|f| f.path == "services/payments/retry.ts" && f.additions > 5 && f.deletions > 0));
        let review = state("S44").workbench.pulls;
        assert_eq!(review.last_review.as_deref(), Some("r1"));
        // Each finding is about a file of the pull request.
        assert!(review.reviews[0].findings.iter().all(|finding| view.diff.files.iter().any(|f| f.path == finding.path)));
        for id in ["S42", "S43", "S44"] {
            assert!(!format!("{:?}", state(id).workbench).contains(['\u{2014}', '\u{2013}']), "{id}");
        }
    }
}
