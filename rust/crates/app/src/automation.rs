//! Test automation (only when `COMMIT_BIRD_AUTOMATION=<dir>` is set): reads commands from
//! `<dir>/commands.txt` and writes the app state to `<dir>/state.json` after each one,
//! so end-to-end checks can drive every flow against the mock server.
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use commit_bird_core::workbench::{Readiness, TicketEdit, TicketStatus, WorkbenchSettings, WorkspaceKind};
use gpui_kit::*;

use commit_bird_core::workbench::keys::Secret;

use crate::agents::AgentAction;
use crate::controller::{Action, AskTarget, Store, StoreEvent};
use crate::model::{AppState, Page};
use crate::rooms::RoomAction;
use crate::windows::AppWindows;
use crate::workbench::code::{CliKind, CodeAction, Fix};
use crate::workbench::{Filter, WorkbenchAction, WorkbenchState};

pub fn start(store: Entity<Store>, cx: &mut App) {
    let Some(dir) = std::env::var_os("COMMIT_BIRD_AUTOMATION").map(PathBuf::from) else { return };
    let _ = std::fs::create_dir_all(&dir);
    let commands = dir.join("commands.txt");
    // Never replay a previous session if the log could not be reset.
    if std::fs::write(&commands, "").is_err() {
        return;
    }
    // How often the store told its windows to draw, to see that terminal output never does.
    let notified = std::rc::Rc::new(std::cell::Cell::new(0u64));
    let count = notified.clone();
    cx.observe(&store, move |_, _| count.set(count.get() + 1)).detach();
    crate::timing::start(&store, cx);
    cx.spawn(async move |cx| {
        let clock = Instant::now();
        let mut done = 0u64;
        let mut measurement = None;
        let mut frame_status = None;
        loop {
            cx.background_executor().timer(Duration::from_millis(100)).await;
            // Keep filesystem and JSON encoding work off the render thread.
            // Await each operation to preserve command and snapshot ordering.
            let source = commands.clone();
            if let Ok(text) = cx.background_executor().spawn(async move { pending_commands(&source, done) }).await {
                for line in text.lines() {
                    use crate::ui::code::trial;
                    if let Some((id, interval, source)) = trial::frames::request(line) {
                        // Suspend the driver, not the window. The normal app loop
                        // continues without serializing profiles every 100 ms.
                        let desktop = trial::compositor::snapshot();
                        if let Some(start) = cx.update(|cx| trial::begin_sample(source, cx)) {
                            let before = crate::ui::probe::renders();
                            while start.elapsed() < interval {
                                let left = interval.saturating_sub(start.elapsed());
                                cx.background_executor().timer(left).await;
                            }
                            let elapsed = start.elapsed();
                            let after = crate::ui::probe::renders();
                            let frames = cx.update(trial::end_sample);
                            let compositor = trial::compositor::delta(desktop, trial::compositor::snapshot());
                            measurement = Some(serde_json::json!({
                                "id": id, "seconds": elapsed.as_secs_f64(),
                                "clockOnly": source == trial::frames::Source::Clock,
                                "compositor": compositor,
                                "before": before, "after": after, "frames": frames,
                            }));
                        }
                        continue;
                    }
                    if line == "frame-status" && std::env::var_os("COMMIT_BIRD_DATA_DIR").is_some() {
                        frame_status = cx.update(workspace_frame_status);
                        continue;
                    }
                    cx.update(|cx| run(line, &store, cx));
                }
                done += text.len() as u64;
            }
            let mut snapshot = cx.update(|cx| state_snapshot(&store, notified.get(), clock, cx));
            snapshot["commandBytes"] = done.into();
            if let Some(status) = &frame_status {
                snapshot["frameStatus"] = status.clone();
            }
            if let Some(result) = &measurement {
                snapshot["renderSample"] = result.clone();
            }
            let path = dir.join("state.json");
            cx.background_executor().spawn(async move {
                if let Ok(bytes) = serde_json::to_vec_pretty(&snapshot) {
                    let _ = commit_bird_core::paths::write_file_atomic(&path, &bytes);
                }
            }).await;
        }
    })
    .detach();
}

/// The drivers append newline-terminated UTF-8 commands. Do not act on a
/// partial command or reset the offset after a transient sharing violation.
fn pending_commands(path: &Path, offset: u64) -> io::Result<String> {
    let mut input = std::fs::File::open(path)?;
    input.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    input.read_to_end(&mut bytes)?;
    bytes.truncate(bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1));
    String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData.into())
}

// Read only requested frame state for the test window. The full compositor
// report includes window titles and display identifiers and must stay local.
fn workspace_frame_status(cx: &mut App) -> Option<serde_json::Value> {
    let id = cx.global::<AppWindows>().workspace.as_ref()?.0.window_id().as_u64();
    let report = cx.debug_state();
    let window = report["windows"].as_array()?.iter().find(|item| item["id"] == id)?;
    let frame = &window["frame"];
    let platform = &window["platform"];
    let source = &platform["frame_source"];
    Some(serde_json::json!({
        "dirty": frame["dirty"].as_bool(), "present": frame["needs_present"].as_bool(),
        "refresh": frame["refreshing"].as_bool(), "callbacks": frame["next_frame_callbacks"].as_u64(),
        "visible": platform["occlusion_state_visible"].as_bool(), "activeSpace": platform["is_on_active_space"].as_bool(),
        "attached": source["attached"].as_bool(), "paused": source["paused"].as_bool(), "woken": source["woken"].as_bool(),
        "installed": platform["request_frame_callback_installed"].as_bool(),
    }))
}

fn run(line: &str, store: &Entity<Store>, cx: &mut App) {
    let (cmd, arg) = line.split_once(' ').unwrap_or((line, ""));
    let arg = arg.to_string();
    let action = match cmd {
        "recorder-input" => return crate::ui::recorder::replay(&arg, cx),
        "companion" => return crate::ui::companion::show(cx),
        "background" => return crate::tray::background(cx),
        "capture" => Action::Capture,
        "start-interview" => Action::StartInterview,
        "pause" => Action::Pause,
        "end" => Action::EndSession,
        "chat" => Action::Chat { question: arg, screen: false, smart: false },
        "chat-screen" => Action::Chat { question: arg, screen: true, smart: false },
        "cancel" => Action::CancelChat,
        "newchat" => Action::NewChat,
        "improve" => Action::ImproveSolution,
        "improve-shortcut" => Action::ImproveSolutionShortcut,
        "screen" => Action::SetScreenContext(arg == "on"),
        "screenshot" => Action::Screenshot,
        "full-screenshot" => Action::FullScreenshot,
        "stealth" => Action::ToggleStealth,
        "protect" => Action::ToggleScreenShareProtection,
        "toggle-overlay" => Action::ToggleOverlay,
        "ask-shortcut" => Action::AskShortcut,
        // hear <text>: what a speech provider would send for the part since the last pause, `\n` for a new line
        "hear" => {
            store.update(cx, |s, cx| s.heard(&arg.replace("\\n", "\n"), cx));
            return;
        }
        // hold-meeting <words>: a whole meeting, from its beginning to its end, without any sound
        "hold-meeting" => {
            store.update(cx, |s, cx| s.hold_meeting(&arg, cx));
            return;
        }
        // import-transcript <path>: what a person would choose in the file dialog
        "import-transcript" => {
            store.update(cx, |s, cx| s.import_transcript(arg.into(), cx));
            return;
        }
        "screenshot-file" => {
            if let Ok(png) = std::fs::read(&arg) {
                store.update(cx, |s, cx| s.ask_about_png(png, cx));
            }
            return;
        }
        "ask-in" => {
            let target = if arg == "overlay" { AskTarget::Overlay } else { AskTarget::Workspace };
            store.update(cx, |_, cx| cx.emit(StoreEvent::AskShortcut(target)));
            return;
        }
        "type-workspace" => {
            if let Some((handle, view, _)) = cx.global::<AppWindows>().workspace.clone() {
                let _ = handle.update(cx, |_, window, cx| view.update(cx, |v, cx| v.set_question(arg, window, cx)));
            }
            return;
        }
        // type-invite <text>: what a person would type in the invite form
        "type-invite" => {
            if let Some((handle, view, _)) = cx.global::<AppWindows>().workspace.clone() {
                let _ = handle.update(cx, |_, window, cx| view.update(cx, |v, cx| v.people.type_who(arg, window, cx)));
            }
            return;
        }
        "trial" => return crate::ui::code::trial::command(&arg, store, cx),
        #[cfg(debug_assertions)]
        "meter" if commit_bird_platform::audio::synthetic_inputs() => {
            use commit_bird_core::CaptureDevice::{Microphone, System};
            let Some((kind, signal)) = arg.split_once(' ') else { return };
            let kind = match kind { "mic" => Microphone, "system" => System, _ => return };
            if signal == "retry" {
                store.update(cx, |s, cx| {
                    if s.state.listening {
                        let _ = s.route_audio(s.state.audio_source(), s.audio_devices.clone(), Some(kind), cx);
                    }
                });
                return;
            }
            if let Some(capture) = store.read(cx).services.as_ref().and_then(|s| s.capture.as_ref()) {
                let signal = match signal { "active" => Some(0.4), "quiet" => Some(0.), "lost" => None, _ => return };
                capture.simulate_meter(kind, signal);
            }
            return;
        }
        "time" => return crate::timing::command(&arg, store, cx),
        // scroll-main <pixels>: the page of the workspace, scrolled down by that much
        "scroll-main" => {
            if let Some((handle, view, _)) = cx.global::<AppWindows>().workspace.clone() {
                let _ = handle.update(cx, |_, _, cx| {
                    view.update(cx, |v, cx| {
                        v.main_scroll.set_offset(point(px(0.), px(-arg.parse::<f32>().unwrap_or(0.))));
                        cx.notify();
                    })
                });
            }
            return;
        }
        // terminal-text <n> <text>: types text and Enter into the live terminal of tab <n>
        "terminal-text" => {
            let Some((n, text)) = arg.split_once(' ') else { return };
            let store = store.read(cx);
            if let Some(live) = tab_by_number(&store.state.workbench, n).and_then(|tab| store.terminal(&tab)) {
                live.write(format!("{text}\r").as_bytes());
            }
            return;
        }
        // terminal-cursor <n> on|off: what the grid of tab <n> says when it gets or loses the keyboard
        "terminal-cursor" => {
            let (n, on) = arg.split_once(' ').unwrap_or((&arg, "on"));
            if let Some(tab) = tab_by_number(&store.read(cx).state.workbench, n) {
                store.update(cx, |s, _| s.terminal_cursor(&tab, on != "off"));
            }
            return;
        }
        "move" => {
            let (x, y) = arg.split_once(',').unwrap_or(("0", "0"));
            Action::MoveOverlay(x.parse().unwrap_or(0), y.parse().unwrap_or(0))
        }
        "opacity" => Action::OverlayOpacity(arg.parse().unwrap_or(0.)),
        "reset-overlay" => Action::ResetOverlay,
        "page" => Action::OpenPage(match arg.as_str() {
            "transcript" => Page::Transcript,
            "history" => Page::History,
            "context" => Page::Context,
            "board" => Page::Board,
            "projects" => Page::Projects,
            "code" => Page::Code,
            "pulls" => Page::Pulls,
            "modes" => Page::Modes,
            "settings" => Page::Settings,
            _ => Page::Meeting,
        }),
        "mode" => Action::ChooseMode(arg),
        "save-mode" => {
            let (title, instructions) = arg.split_once('|').unwrap_or((&arg, ""));
            Action::SaveMode { id: None, title: title.into(), instructions: instructions.into(), references: None }
        }
        // Packaged desktop rehearsal on a disposable profile only. Keep clicks
        // confined to local review controls, never publication or code actions.
        "review-click" | "archive-input" | "check-input" => {
            use gpui_kit::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, NavigationDirection, PlatformInput, point, px};
            let page = if cmd == "check-input" { Page::Settings } else { Page::History };
            if std::env::var_os("COMMIT_BIRD_DATA_DIR").is_none() || store.read(cx).state.page != page { return; }
            let (button, target) = match (cmd, arg.as_str()) {
                ("check-input", key @ ("settings:diagnostics" | "runLocalCheck" | "mouseCheck" | "settings:meeting" | "detectionSnooze")) => (MouseButton::Left,key),
                ("check-input", "back") => (MouseButton::Navigate(NavigationDirection::Back), "mouseCheck"),
                ("check-input", "forward") => (MouseButton::Navigate(NavigationDirection::Forward), "mouseCheck"),
                ("check-input", "context") => (MouseButton::Right, "mouseCheck"),
                ("check-input", "escape") => {
                    if let Some((handle,_,_))=cx.global::<AppWindows>().workspace.clone() {
                        let _=handle.update(cx,|_,window,cx| {
                            if let Ok(key) = gpui_kit::Keystroke::parse("escape") { window.dispatch_keystroke(key,cx); }
                        });
                    }
                    return;
                }
                ("review-click", key @ ("reviewMeeting"|"reviewAdd"|"reviewSpeaker0"|"reviewVoice"|"selectOption1"|"confirmSpeaker"|"reviewUndo"|"dialogCancel"|"reviewEdit0"|"reviewPrivate"|"reviewSaveText"|"meetingMore"|"openSavedRecorder")) => (MouseButton::Left, key),
                ("archive-input", "back") => (MouseButton::Navigate(NavigationDirection::Back), "nav-history"),
                ("archive-input", "forward") => (MouseButton::Navigate(NavigationDirection::Forward), "nav-history"),
                ("archive-input", "context") => (MouseButton::Right, "meeting0"),
                ("archive-input", key @ ("archiveGroup0"|"archiveOrder"|"archiveByDate"|"archiveByProject"|"archiveMore0"|"archiveRename"|"archiveNotes"|"archiveDelete"|"dialogCancel")) => (MouseButton::Left, key),
                _ => return,
            };
            let Some((handle,_,_))=cx.global::<AppWindows>().workspace.clone() else{return};
            let Some([x,y,width,height])=crate::ui::probe::get(target) else{return};
            let _=handle.update(cx,|_,window,cx|{
                let position=point(px(x+width/2.),px(y+height/2.));
                window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent{position,..Default::default()}),cx);
                window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent{button,position,click_count:1,..Default::default()}),cx);
                window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent{button,position,click_count:1,..Default::default()}),cx);
            });
            return
        }
        "transcript-key" | "transcript-query" | "transcript-drag" => {
            if std::env::var_os("COMMIT_BIRD_DATA_DIR").is_none() || store.read(cx).state.page != Page::Transcript { return }
            let Some((handle, view, _)) = cx.global::<AppWindows>().workspace.clone() else { return };
            let _ = handle.update(cx, |_, window, cx| {
                if cmd == "transcript-drag" {
                    use gpui_kit::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, point, px};
                    let Some((from, to)) = arg.split_once(' ') else { return };
                    let chat = view.read(cx).page_state.heard.clone();
                    let bounds = |row: &str| chat.read(cx).passage_bounds(row.parse().ok()?, cx);
                    let (Some(first), Some(last)) = (bounds(from), bounds(to)) else {
                        eprintln!("Transcript replay needs two painted rows in the viewport");
                        return;
                    };
                    let button = MouseButton::Left;
                    let position = point(first.left() + px(1.), first.center().y);
                    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, ..Default::default() }), cx);
                    window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 1, ..Default::default() }), cx);
                    let position = point((last.left() + px(220.)).min(last.right() - px(1.)), last.center().y);
                    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: Some(button), ..Default::default() }), cx);
                    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 1, ..Default::default() }), cx);
                } else if cmd == "transcript-query" {
                    let chat = view.read(cx).page_state.heard.clone();
                    chat.update(cx, |chat, cx| chat.replay_query(arg, window, cx));
                } else {
                    let key = match arg.as_str() {
                        "copy" => if cfg!(target_os = "macos") { "cmd-c" } else { "ctrl-c" },
                        "find" => if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-f" },
                        "enter" => "enter",
                        "shift-enter" => "shift-enter",
                        "escape" => "escape",
                        _ => return,
                    };
                    if let Ok(key) = gpui_kit::Keystroke::parse(key) { window.dispatch_keystroke(key, cx); }
                }
            });
            return;
        }
        "find-meeting" | "history-filter" | "history-back" | "history-forward" | "rename-open-meeting" => {
            if std::env::var_os("COMMIT_BIRD_DATA_DIR").is_none() { return; }
            let Some((handle, view, _)) = cx.global::<AppWindows>().workspace.clone() else { return };
            let _ = handle.update(cx, |_, window, cx| match cmd {
                "history-back" | "history-forward" => crate::ui::desktop::navigate(cmd == "history-forward", window, cx),
                "find-meeting" => view.update(cx, |view, cx| view.find_meeting(window, cx)),
                "history-filter" => {
                    let field = view.read(cx).page_state.history_search.clone();
                    field.update(cx, |input, cx| {
                        input.set_value(arg, window, cx);
                        cx.emit(gpui_kit::component::input::InputEvent::Change);
                    });
                }
                "rename-open-meeting" if store.read(cx).state.page == Page::History => view.update(cx, |view, cx| {
                    view.page_state.meeting_title.update(cx, |input, cx| input.set_value(arg, window, cx));
                    view.save_open_meeting(cx);
                }),
                _ => {}
            });
            return;
        }
        "search" => Action::SearchMeetings(arg),
        "open-first-meeting" => match store.read(cx).state.meetings.first() {
            Some(m) => Action::OpenMeeting(m.id.clone()),
            None => return,
        },
        "notes-first-meeting" => match store.read(cx).state.meetings.first() {
            Some(m) => Action::GenerateNotes(m.id.clone()),
            None => return,
        },
        "copy-first-meeting" => match store.read(cx).state.meetings.first() {
            Some(m) => Action::ExportMeeting { id: m.id.clone(), copy: true },
            None => return,
        },
        "ask-history" => {
            let Some((handle, view, _)) = cx.global::<AppWindows>().workspace.clone() else { return };
            let _ = handle.update(cx, |_, window, cx| view.update(cx, |v, cx| {
                crate::ui::home::ask_history(v, None, arg, window, cx);
            }));
            return;
        }
        // The same question about the first meeting of the list, chosen by name.
        "ask-first-meeting" => match store.read(cx).state.meetings.first() {
            Some(m) => Action::AskHistory { source: crate::workbench::ArchiveSource::One(m.id.clone()), question: arg },
            None => return,
        },
        "add-context" => {
            Store::dispatch_paths(store, vec![PathBuf::from(arg)], cx);
            return;
        }
        "remove-first-context" => match store.read(cx).state.context_files.first() {
            Some(f) => Action::RemoveContext(f.id.clone()),
            None => return,
        },
        "save-context" => Action::SaveContextText(arg),
        "save-settings" => Action::SaveSettings(pairs(&arg)),
        "save-all-settings" => {
            let (main, focus_hotkey) = arg.rsplit_once('|').unwrap_or((&arg, ""));
            let repo_folders = store.read(cx).state.workbench.repo_folders.clone();
            Action::SaveAllSettings(pairs(main), WorkbenchSettings { focus_hotkey: focus_hotkey.into(), repo_folders, ..WorkbenchSettings::default() })
        }
        #[cfg(all(windows, debug_assertions))]
        "refresh-device-access" if commit_bird_platform::audio::synthetic_inputs() => {
            store.update(cx, |s, cx| s.check_device_access(cx));
            return;
        }
        "check-permissions" => Action::CheckPermissions,
        "quit" => Action::Quit,
        _ => match workbench_action(cmd, arg, &store.read(cx).state) {
            Some(action) => Action::Workbench(action),
            None => return,
        },
    };
    Store::dispatch(store, action, cx);
}

/// `KEY=value;KEY=value`
fn pairs(text: &str) -> Vec<(String, String)> {
    text.split(';').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// The workbench commands. "First" is the lowest ticket number, the first project, and the
/// first meeting of the list.
fn workbench_action(cmd: &str, arg: String, state: &AppState) -> Option<WorkbenchAction> {
    let w = &state.workbench;
    let ticket = || w.tickets.first().map(|t| t.id.clone());
    let project = || w.projects.first().map(|p| p.id.clone());
    let named = |name: &str| w.projects.iter().find(|p| p.name == name).map(|p| p.id.clone());
    Some(match cmd {
        "focus" => WorkbenchAction::ToggleFocus,
        "leave-focus" => WorkbenchAction::LeaveFocus,
        "set-filter" => WorkbenchAction::SetFilter(match arg.as_str() {
            "all" => Filter::All,
            "none" => Filter::NoProject,
            name => Filter::Project(named(name)?),
        }),
        // create-tickets [again];[project=<name>]
        "create-tickets" => WorkbenchAction::CreateTickets {
            meeting: state.meetings.first()?.id.clone(),
            project: arg.split(';').find_map(|part| part.strip_prefix("project=")).and_then(named),
            again: arg.split(';').any(|part| part == "again"),
        },
        // auto-tickets <project name>, or nothing for none
        "auto-tickets" => WorkbenchAction::SetAutoTickets(if arg.is_empty() { None } else { Some(named(&arg)?) }),
        // agent-send <link>: what the dialog sends, with the tick. agent-back, agent-fetch: its buttons
        "agent-send" => WorkbenchAction::Agent(AgentAction::Send { link: Secret(arg), name: "Notes for Sam · Commit Bird".into(), project: w.auto_project().map(|p| p.id.clone()), consent: true }),
        "agent-back" => WorkbenchAction::Agent(AgentAction::CallBack),
        "agent-fetch" => WorkbenchAction::Agent(AgentAction::Fetch(w.agent.left.first()?.id.clone())),
        // room-pass <pass>: what pasting one into the dialog does. room-pass-join: its button.
        // room-notes: what the dialog of the notes does without its tick.
        "room-pass" => WorkbenchAction::Room(RoomAction::ReadPass(Secret(arg))),
        "room-pass-join" => WorkbenchAction::Room(RoomAction::JoinPass),
        "room-notes" => WorkbenchAction::Room(RoomAction::StartNotes { consent: false, project: None }),
        "room-join" => WorkbenchAction::Room(RoomAction::Join(project()?)),
        "room-leave" => WorkbenchAction::Room(RoomAction::Leave),
        "cancel-tickets" => WorkbenchAction::CancelTickets,
        "approve-first-ticket" => WorkbenchAction::ApproveTicket(ticket()?),
        "move-first-ticket" => WorkbenchAction::MoveTicket { id: ticket()?, status: TicketStatus::ALL.into_iter().find(|s| s.label().eq_ignore_ascii_case(&arg))? },
        "edit-first-ticket" => WorkbenchAction::EditTicket { id: ticket()?, edit: TicketEdit { title: Some(arg), ..Default::default() } },
        "delete-first-ticket" => WorkbenchAction::DeleteTicket(ticket()?),
        "add-project" => WorkbenchAction::CreateProject(arg),
        "rename-first-project" => WorkbenchAction::RenameProject { id: project()?, name: arg },
        "remove-first-project" => WorkbenchAction::RemoveProject(project()?),
        "add-repository" => WorkbenchAction::AddAddress { project: project()?, address: arg },
        "add-folder" => WorkbenchAction::AddFolders(vec![PathBuf::from(arg)]),
        "find-repositories" => WorkbenchAction::FindRepositories,
        "add-found" => WorkbenchAction::AddFound { project: project()?, found: w.found.as_ref()?.to_vec() },
        // board-repository [owner/name or a GitHub address]
        "board-repository" => WorkbenchAction::SetBoardRepository { project: project()?, repository: Some(arg).filter(|text| !text.trim().is_empty()) },
        // repository-folder <path>: the folder of the first repository that is not on this PC
        "repository-folder" => {
            let first = w.projects.first()?;
            let missing = first.repositories.iter().find(|r| w.repository_status(r) == Some(Readiness::NotOnThisPc))?;
            WorkbenchAction::SetRepositoryFolder { project: first.id.clone(), repository: missing.id.clone(), folder: PathBuf::from(arg) }
        }
        // ---- workspaces and GitHub ----
        "gh-connect" => WorkbenchAction::GhConnect,
        // workspace <login, name, id or personal>
        "workspace" => WorkbenchAction::SelectWorkspace(workspace_named(w, &arg)?),
        // open-add-workspace [account]
        "open-add-workspace" => WorkbenchAction::OpenAddWorkspace { account: Some(arg).filter(|a| !a.trim().is_empty()) },
        "close-add-workspace" => WorkbenchAction::CloseAddWorkspace,
        // add-workspace <org|owner> <login> <account>
        "add-workspace" => {
            let parts: Vec<&str> = arg.split_whitespace().collect();
            let kind = if parts.first() == Some(&"org") { WorkspaceKind::Organization } else { WorkspaceKind::Owner };
            WorkbenchAction::AddWorkspace { kind, login: parts.get(1)?.to_string(), account: parts.get(2)?.to_string() }
        }
        "remove-workspace" => WorkbenchAction::RemoveWorkspace(workspace_named(w, &arg)?),
        "repositories-open" => WorkbenchAction::OpenRepositoryList { project: project()? },
        "repositories-close" => WorkbenchAction::CloseRepositoryList,
        // add-github owner/name,owner/name: from the list that is open
        "add-github" => {
            let wanted: Vec<String> = arg.split(',').map(|n| n.trim().to_lowercase()).collect();
            let rows = w.github.list.as_ref()?.rows.iter().filter(|r| wanted.contains(&r.full_name.to_lowercase())).cloned().collect();
            WorkbenchAction::AddGithub { project: project()?, rows, found: w.found.as_ref().map(|f| f.to_vec()).unwrap_or_default() }
        }
        "refresh-access" => WorkbenchAction::RefreshAccess { project: project()? },
        // meeting-workspace <login, name, id or personal>[;confirmed]: of the first meeting
        "meeting-workspace" => {
            let (name, rest) = arg.split_once(';').unwrap_or((&arg, ""));
            WorkbenchAction::SetMeetingWorkspace { meeting: state.meetings.first()?.id.clone(), workspace: workspace_named(w, name)?, confirmed: rest == "confirmed" }
        }
        // ---- shared tickets; <n> is the local ticket number ----
        "refresh-board" => WorkbenchAction::RefreshBoard,
        "select" => WorkbenchAction::ToggleSelect(by_number(w, &arg)?.id.clone()),
        // publish <n,n,...>: opens the Publish panel
        "publish" => WorkbenchAction::OpenPublish { ids: arg.split(',').filter_map(|n| by_number(w, n).map(|t| t.id.clone())).collect() },
        "publish-excerpt" => WorkbenchAction::PublishToggleExcerpt(by_number(w, &arg)?.id.clone()),
        "publish-understood" => WorkbenchAction::PublishUnderstood(arg != "off"),
        "publish-cancel" => WorkbenchAction::PublishCancel,
        "publish-confirm" => WorkbenchAction::PublishConfirm,
        "save-shared" => WorkbenchAction::SaveShared(by_number(w, &arg)?.id.clone()),
        // move <n> <COLUMN>
        "move-ticket" => {
            let (n, column) = arg.split_once(' ')?;
            WorkbenchAction::MoveTicket { id: by_number(w, n)?.id.clone(), status: TicketStatus::ALL.into_iter().find(|s| s.label().eq_ignore_ascii_case(column.trim()))? }
        }
        "approve" => WorkbenchAction::ApproveTicket(by_number(w, &arg)?.id.clone()),
        // edit <n>|<new title>
        "edit" => {
            let (n, title) = arg.split_once('|')?;
            WorkbenchAction::EditTicket { id: by_number(w, n)?.id.clone(), edit: TicketEdit { title: Some(title.to_string()), ..Default::default() } }
        }
        "take-over" => WorkbenchAction::TakeOver(by_number(w, &arg)?.id.clone()),
        "stop-sharing" => WorkbenchAction::StopSharing(by_number(w, &arg)?.id.clone()),
        "delete" => WorkbenchAction::DeleteTicket(by_number(w, &arg)?.id.clone()),
        // resolve <n> mine|theirs
        "resolve" => {
            let (n, which) = arg.split_once(' ')?;
            WorkbenchAction::ResolveConflict { id: by_number(w, n)?.id.clone(), take_theirs: which.trim() == "theirs" }
        }
        "remove-hidden" => WorkbenchAction::RemoveHidden,
        "copy-link" => WorkbenchAction::CopyIssueLink(by_number(w, &arg)?.id.clone()),
        // ---- people and invitations (the active workspace) ----
        "load-people" => WorkbenchAction::LoadPeople,
        // people-repository <owner/name>: of the projects of an owner's workspace
        "people-repository" => WorkbenchAction::ChoosePeopleRepository(arg),
        // invite <login or e-mail>[;team=<name>][;permission=read|triage|write]: checks, then opens the confirm panel
        "invite" => {
            let mut parts = arg.split(';');
            let who = parts.next().unwrap_or("").to_string();
            let rest: Vec<(&str, &str)> = parts.filter_map(|part| part.split_once('=')).collect();
            let value = |key: &str| rest.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
            let teams = || w.people.people.iter().flat_map(|p| p.teams.iter()).flat_map(|t| t.rows.iter());
            // A team that is not in the list is asked for by an id that is not one.
            let team = value("team").map(|name| teams().find(|t| t.name == name).map_or(u64::MAX, |t| t.id));
            let permission = value("permission").map_or(Some(commit_bird_platform::gh::Permission::Read), crate::people::permission_named)?;
            WorkbenchAction::OpenInvite { who, team, permission }
        }
        "invite-understood" => WorkbenchAction::InviteUnderstood(arg != "off"),
        "invite-cancel" => WorkbenchAction::InviteCancel,
        "invite-confirm" => WorkbenchAction::InviteConfirm,
        // cancel-invitation <login, e-mail or id>: opens its confirm
        "cancel-invitation" => {
            let id = w.people.people.as_ref()?.pending.as_ref()?.as_ref().ok()?.rows.iter().find(|i| i.who.text().eq_ignore_ascii_case(&arg)).map(|i| i.id).or(arg.parse().ok())?;
            WorkbenchAction::OpenCancelInvitation(id)
        }
        "cancel-invitation-keep" => WorkbenchAction::KeepInvitation,
        "cancel-invitation-confirm" => WorkbenchAction::CancelInvitationConfirm,
        // The Code page is at `code_action`, pull requests and reviews are at `pulls_command`.
        _ => match code_action(cmd, &arg, w) {
            Some(action) => WorkbenchAction::Code(action),
            None => WorkbenchAction::Pull(crate::workbench::pulls::pulls_command(cmd, &arg, w)?),
        },
    })
}

/// The commands of the Code page. Tickets are named by their number, a session by the number of
/// its ticket, a tab by its place among all tabs, counted from 1.
fn code_action(cmd: &str, arg: &str, w: &WorkbenchState) -> Option<CodeAction> {
    let ticket = |n: &str| by_number(w, n).map(|t| t.id.clone());
    let session = |n: &str| w.code.session_of(&ticket(n)?).map(|s| s.id.clone());
    let first = || arg.split_whitespace().next().unwrap_or("");
    let second = || arg.split_whitespace().nth(1);
    // The repository of a session by its name.
    let repository = |n: &str, name: &str| w.code.session(&session(n)?)?.worktrees.iter().find(|t| t.name == name).map(|t| t.repository_id.clone());
    Some(match cmd {
        "code-choose" => CodeAction::Choose(ticket(arg)?),
        "code-approve-open" => CodeAction::ApproveAndOpen(ticket(arg)?),
        "code-shell" => CodeAction::SetShell(arg.into()),
        "code-cli" => CodeAction::SetCli(CliKind::named(arg)?),
        "code-excerpt" => CodeAction::SetExcerpt(arg != "off"),
        "code-recheck" => CodeAction::Recheck,
        "find-programs" => CodeAction::FindPrograms,
        // code-start [plan]
        "code-start" => CodeAction::Start { plan_only: arg == "plan" },
        "code-cancel" => CodeAction::CancelStart,
        "code-open-shell" => CodeAction::OpenShell(session(arg)?),
        // code-open-cli <n> [plan]
        "code-open-cli" => CodeAction::OpenCli { session: session(first())?, plan_only: second() == Some("plan") },
        "code-tab" => CodeAction::SelectTab(tab_by_number(w, arg)?),
        "code-next-tab" => CodeAction::NextTab,
        "code-previous-tab" => CodeAction::PreviousTab,
        // code-close-tab <n> [confirmed]
        "code-close-tab" => CodeAction::CloseTab { id: tab_by_number(w, first())?, confirmed: second() == Some("confirmed") },
        "code-restart-tab" => CodeAction::RestartTab(tab_by_number(w, arg)?),
        // code-no-change <n> <repository> [off]
        "code-no-change" => {
            let name = second()?;
            CodeAction::SetNoChange { session: session(first())?, repository: repository(first(), name)?, on: arg.split_whitespace().nth(2) != Some("off") }
        }
        "code-refresh" => CodeAction::RefreshWork(session(arg)?),
        "code-ask-close" => CodeAction::AskClose(session(arg)?),
        "code-close-session" => CodeAction::CloseSession(session(arg)?),
        "code-dismiss" => CodeAction::DismissClose,
        "code-quit" => CodeAction::AnswerQuit(arg == "yes"),
        "code-retry-move" => CodeAction::RetryMove(ticket(arg)?),
        // pair-send <n> [close]
        "pair-send" => CodeAction::PairSend { session: session(first())?, close: second() == Some("close") },
        "pair-copy" => CodeAction::PairCopy(session(arg)?),
        "pair-go-on" => CodeAction::PairGoOn(session(arg)?),
        _ => return None,
    })
}

/// The id of the tab at a place, counted from 1.
fn tab_by_number(w: &WorkbenchState, n: &str) -> Option<String> {
    let n: usize = n.trim().parse().ok()?;
    w.code.tabs.get(n.checked_sub(1)?).map(|t| t.id.clone())
}

/// The Code page. Paths and names only, never the content of a file or of a terminal.
fn code_json(store: &Store, notified: u64) -> serde_json::Value {
    let w = &store.state.workbench;
    let c = &w.code;
    let number = |id: &str| w.all_tickets.iter().find(|t| t.id == id).map(|t| t.number);
    let (outputs, generations) = store.terminal_counts();
    let check = |state: &commit_bird_platform::git::TreeState| match state {
        commit_bird_platform::git::TreeState::Gone => serde_json::json!({"state": "gone"}),
        commit_bird_platform::git::TreeState::Removable { ignored } => serde_json::json!({"state": "removable", "ignored": ignored}),
        commit_bird_platform::git::TreeState::Stays { reason } => serde_json::json!({"state": "stays", "reason": reason}),
    };
    serde_json::json!({
        "ticket": c.ticket.as_deref().and_then(number),
        "projectFolder": c.current_folder().map(|f| f.path()),
        "projectSession": c.direct,
        "projectSessions": c.folders.iter().filter(|f| f.workspace == w.active_workspace).map(|f| serde_json::json!({
            "id": f.id, "name": f.name, "project": f.project, "repository": f.repository, "tabs": c.tabs_of(&f.id).len(),
            "folder": f.path(), "isolated": f.isolated, "status": c.project_status(&f.id)
        })).collect::<Vec<_>>(),
        "setup": c.setup.as_ref().map(|s| serde_json::json!({
            "ticket": number(&s.ticket),
            "phase": format!("{:?}", s.phase),
            "canStart": s.can_start(),
            "folder": s.plan.as_ref().map(|p| p.folder.clone()),
            "trees": s.plan.as_ref().map(|p| p.trees.iter().map(|t| serde_json::json!({"name": t.name, "branch": t.branch, "path": t.path})).collect::<Vec<_>>()),
            "notes": s.plan.as_ref().map(|p| p.notes.clone()),
            "problems": s.problems.iter().map(|p| serde_json::json!({"text": p.text, "fix": match &p.fix {
                Fix::ChooseFolder { .. } => "folder",
                Fix::ApproveTicket => "approve",
                Fix::AddRepository => "ticket",
                Fix::None => "none",
            }})).collect::<Vec<_>>(),
            "error": s.error,
            "left": s.left,
            "shell": s.shell,
            "cli": s.cli.map(|k| k.id()),
            "cliMissing": s.cli_missing.map(|k| k.id()),
            "excerpt": s.include_excerpt,
            "made": s.made,
            "cancelling": s.cancelling,
        })),
        "sessions": c.sessions.iter().map(|s| serde_json::json!({
            "id": s.id,
            "ticket": s.ticket_number,
            "folder": s.folder,
            "closed": s.closed,
            "authorCli": s.author_cli,
            "shell": s.shell,
            "trees": s.worktrees.iter().map(|t| serde_json::json!({"name": t.name, "path": t.path, "branch": t.branch, "noChange": t.no_change})).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "tabs": c.tabs.iter().map(|t| serde_json::json!({
            "id": t.id,
            "session": t.session,
            "name": t.name,
            "title": t.title,
            "label": crate::ui::code::tab_label(&store.state, t),
            "kind": format!("{:?}", t.kind),
            "starting": t.starting,
            "running": t.running,
            "program": t.program,
            "exit": t.exit.map(|e| serde_json::json!({"code": e.code, "killed": e.killed})),
            "bell": t.bell,
            "generation": generations.get(&t.id),
        })).collect::<Vec<_>>(),
        "active": c.active.as_ref().and_then(|id| c.tabs.iter().position(|t| &t.id == id)).map(|at| at + 1),
        "work": c.work.iter().map(|(id, r)| (c.session(id).map(|s| s.ticket_number.to_string()).unwrap_or_default(), serde_json::json!({
            "at": r.at,
            "loading": r.loading,
            "error": r.error,
            "trees": r.trees.iter().map(|t| serde_json::json!({
                "name": t.name,
                "branch": t.branch,
                "ahead": t.ahead,
                "files": t.files.iter().map(|f| serde_json::json!([f.path, f.added, f.removed])).collect::<Vec<_>>(),
                "open": t.open_files,
                "noChange": t.no_change,
                "error": t.error,
            })).collect::<Vec<_>>(),
        }))).collect::<std::collections::BTreeMap<_, _>>(),
        "close": c.close.as_ref().map(|q| serde_json::json!({
            "ticket": c.session(&q.session).map(|s| s.ticket_number),
            "checking": q.checking,
            "closing": q.closing,
            "canClose": q.can_close(),
            "running": q.running,
            "runningText": crate::workbench::code::close_running_text(q),
            "trees": q.trees.iter().map(|t| serde_json::json!({"name": t.name, "path": t.path, "check": check(&t.state)})).collect::<Vec<_>>(),
        })),
        "pairs": store.state.workbench.settings.pairs(),
        "pair": c.current().and_then(|s| crate::workbench::code::pair::pair_of(&store.state.workbench, s)).map(|p| serde_json::json!({
            "step": format!("{:?}", p.step),
            "sent": p.sent,
            "findings": p.findings,
            "author": p.author.map(|k| k.id()),
            "openFiles": p.open_files,
            "words": crate::ui::code::pair::words(&p),
        })),
        "pairAsk": c.pair_ask.as_ref().map(|(_, kind)| kind.id()),
        "closeTab": c.close_tab.as_ref().and_then(|id| c.tabs.iter().position(|t| &t.id == id)).map(|at| at + 1),
        "closeTabText": c.close_tab.as_ref().and_then(|id| c.tab(id)).map(crate::workbench::code::close_tab_text),
        "quit": c.quit,
        "quitLines": c.quit.map(|n| crate::workbench::code::quit_lines(n, store.state.session_open())),
        "clis": c.clis.iter().map(|i| serde_json::json!({"cli": i.kind.id(), "path": i.path})).collect::<Vec<_>>(),
        "shells": c.shells.iter().map(|s| s.id.clone()).collect::<Vec<_>>(),
        "moves": c.moves.iter().filter_map(|(id, m)| number(id).map(|n| (n.to_string(), format!("{m:?}")))).collect::<std::collections::BTreeMap<_, _>>(),
        "cursor": store.terminal_has_cursor(),
        "contextualKeys": store.services.as_ref().is_some_and(|s| s.contextual_registered),
        "outputs": outputs,
        "storeNotified": notified,
    })
}

/// A ticket of any workspace by its local number.
fn by_number<'a>(w: &'a WorkbenchState, n: &str) -> Option<&'a commit_bird_core::workbench::Ticket> {
    let n: u64 = n.trim().parse().ok()?;
    w.all_tickets.iter().find(|t| t.number == n)
}

fn shared_json(w: &WorkbenchState) -> serde_json::Value {
    let s = &w.shared;
    let number = |id: &String| w.all_tickets.iter().find(|t| &t.id == id).map(|t| t.number);
    serde_json::json!({
        "activated": s.activated,
        "lastRead": s.last_read,
        "etagBoards": s.etags.keys().collect::<Vec<_>>(),
        "notes": s.notes,
        "backoffUntil": s.backoff_until,
        "selected": s.selected.iter().filter_map(number).collect::<Vec<_>>(),
        "hidden": s.hidden,
        "assignedTo": s.assigned_to.iter().filter_map(|(id, login)| number(id).map(|n| (n.to_string(), login.clone()))).collect::<std::collections::BTreeMap<_, _>>(),
        "copied": s.copied,
        "error": w.github.errors.get(&crate::github::Spot::Board),
        "publish": s.publish.as_ref().map(|d| serde_json::json!({
            "repo": d.repo, "account": d.account, "project": d.project, "tickets": d.drafts.iter().map(|draft| draft.number).collect::<Vec<_>>(),
            "check": d.check.as_ref().map(|c| format!("{c:?}")), "excerpt": d.excerpt.iter().filter_map(number).collect::<Vec<_>>(), "understood": d.understood,
        })),
        "tickets": w.all_tickets.iter().filter(|t| t.is_shared()).map(|t| {
            let r = t.remote.as_ref();
            serde_json::json!({
                "number": t.number, "title": t.title, "status": t.status.label(), "approved": t.approved(), "revision": t.revision,
                "repository": r.map(|r| r.repository.clone()), "issue": r.map(|r| r.number), "owner": r.and_then(|r| r.owner.clone()),
                "gone": r.is_some_and(|r| r.gone), "hidden": r.is_some_and(|r| r.hidden), "changedHere": t.changed_here(),
                "conflict": crate::workbench::shared::conflict_diffs(t).iter().map(|d| d.field).collect::<Vec<_>>(),
                "where": crate::ui::shared::where_text(t), "marks": crate::ui::shared::state_marks(t),
            })
        }).collect::<Vec<_>>(),
        "localDrafts": w.all_tickets.iter().filter(|t| !t.is_shared()).map(|t| serde_json::json!({"number": t.number, "where": crate::ui::shared::where_text(t)})).collect::<Vec<_>>(),
    })
}

/// The People section as it is shown. It never holds a token.
fn people_json(w: &WorkbenchState) -> serde_json::Value {
    use crate::people as p;
    let s = &w.people;
    let here = p::place(w);
    let read = s.people.as_ref().filter(|r| here.as_ref().is_some_and(|(place, account)| r.place == *place && r.account == *account));
    let pending_problem = read.and_then(|r| r.pending.as_ref().and_then(|x| x.as_ref().err()).map(|e| p::invitation_note(&r.place, &r.account, e)));
    let scope = s.note.as_ref().is_some_and(|n| n.scope) || pending_problem.as_ref().is_some_and(|n| n.scope);
    serde_json::json!({
        "place": here.as_ref().map(|(place, _)| place.name().to_string()),
        "account": here.as_ref().map(|(_, account)| account.clone()),
        "personalLine": w.is_personal().then_some(p::PERSONAL_TEXT),
        "repository": s.repository,
        "repositories": p::repositories(w),
        "loaded": read.is_some(),
        "stale": s.stale,
        "mayInvite": read.is_some_and(|r| r.may_invite),
        "only": read.and_then(p::only_text),
        "members": read.and_then(|r| r.people.as_ref().ok()).map(|r| r.rows.iter().map(|m| serde_json::json!({"login": m.login, "role": m.role})).collect::<Vec<_>>()),
        "membersError": read.and_then(|r| r.people.as_ref().err()).map(crate::github::error_text),
        "more": read.and_then(|r| r.people.as_ref().ok()).and_then(|r| p::more_text(r, if here.as_ref().is_some_and(|(x, _)| x.is_organization()) { "members" } else { "collaborators" })),
        "pending": read.and_then(|r| r.pending.as_ref()).and_then(|x| x.as_ref().ok()).map(|r| r.rows.iter().map(|i| serde_json::json!({"id": i.id, "who": i.who.text(), "line": p::pending_line(i)})).collect::<Vec<_>>()),
        "pendingError": pending_problem.map(|n| n.text),
        "teams": read.and_then(|r| r.teams.as_ref().ok()).map(|t| t.rows.iter().map(|t| t.name.clone()).collect::<Vec<_>>()),
        "error": w.github.errors.get(&crate::github::Spot::People),
        "note": s.note.as_ref().map(|n| serde_json::json!({"text": n.text, "error": n.error})),
        "command": scope.then_some(p::SCOPE_COMMAND),
        "confirm": s.dialog.as_ref().map(|d| serde_json::json!({
            "rows": p::confirm_rows(&d.ready).into_iter().map(|(label, value)| (label.to_string(), value)).collect::<std::collections::BTreeMap<_, _>>(),
            "notes": p::confirm_notes(&d.ready),
            "tick": p::TICK_TEXT,
            "understood": d.understood,
        })),
        "cancel": s.cancel.as_ref().map(p::cancel_text),
    })
}

/// The id of the workspace a command names by login, name, label or id.
fn workspace_named(w: &WorkbenchState, name: &str) -> Option<String> {
    let name = name.trim();
    if name.eq_ignore_ascii_case("personal") {
        return Some(commit_bird_core::workbench::PERSONAL_WORKSPACE.into());
    }
    w.workspaces.iter().find(|x| x.id == name || x.name.eq_ignore_ascii_case(name) || crate::github::workspace_label(x).eq_ignore_ascii_case(name)).map(|x| x.id.clone())
}

fn github_json(w: &WorkbenchState) -> serde_json::Value {
    use crate::github::{Connection, GhError};
    let g = &w.github;
    let connection = match &g.connection {
        Connection::Unchecked => "unchecked",
        Connection::Connecting => "connecting",
        Connection::Connected(_) => "connected",
        Connection::Problem(GhError::NotInstalled) => "notInstalled",
        Connection::Problem(GhError::NotSignedIn) => "notSignedIn",
        Connection::Problem(_) => "problem",
    };
    serde_json::json!({
        "program": g.program,
        "statusText": crate::github::status_text(g),
        "connection": connection,
        "problem": match &g.connection { Connection::Problem(e) => Some(crate::github::error_text(e)), _ => None },
        "accounts": match &g.connection {
            Connection::Connected(accounts) => accounts.iter().map(|a| serde_json::json!({"login": a.login, "active": a.active, "ready": crate::github::ready_text(&a.ready)})).collect::<Vec<_>>(),
            _ => Vec::new(),
        },
        "work": g.work.map(|work| work.name()),
        "errors": g.errors.iter().map(|(spot, text)| (spot.name().to_string(), text.clone())).collect::<std::collections::BTreeMap<_, _>>(),
        "addWorkspace": g.add.as_ref().map(|p| serde_json::json!({
            "accounts": p.accounts,
            "account": p.account,
            "loading": p.loading,
            "organizations": p.candidates.as_ref().map(|c| c.organizations.iter().map(|o| serde_json::json!({"login": o.login, "role": crate::github::org_role_text(o.role)})).collect::<Vec<_>>()),
            "owners": p.candidates.as_ref().map(|c| c.owners.clone()),
        })),
        "repositories": g.list.as_ref().map(|l| serde_json::json!({
            "project": w.project(&l.project).map(|p| p.name.clone()),
            "loading": l.loading,
            "more": l.more,
            "rows": l.rows.iter().map(|r| serde_json::json!({"name": r.full_name, "visibility": crate::github::visibility_text(r.public), "role": crate::github::role_text(r.role), "limit": crate::github::limit_text(r.role)})).collect::<Vec<_>>(),
        })),
        "boardChecks": g.board.iter().map(|(project, check)| (w.project(project).map(|p| p.name.clone()).unwrap_or_default(), crate::github::board_text(check))).collect::<std::collections::BTreeMap<_, _>>(),
    })
}

fn workbench_json(state: &AppState) -> serde_json::Value {
    let w = &state.workbench;
    serde_json::json!({
        "focus": w.focus,
        "focusActive": state.focus_active(),
        "focusHotkey": w.focus_hotkey,
        "focusRegistered": w.focus_registered,
        "tickets": w.tickets.iter().map(|t| serde_json::json!({
            "number": t.number,
            "title": t.title,
            "status": t.status.label(),
            "approved": t.approved(),
            "suggestedOwner": t.suggested_owner,
            "project": w.project_of(t).map(|p| p.name.clone()),
            "repositories": t.repositories.iter().map(|r| serde_json::json!({
                "name": w.repository_name(&r.repository_id),
                "purpose": format!("{:?}", r.purpose),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "columns": TicketStatus::ALL.iter().map(|s| w.column(*s).iter().map(|t| t.number).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "projects": w.projects.iter().map(|p| serde_json::json!({
            "name": p.name,
            "workspace": p.workspace,
            "boardRepository": p.board_repository,
            "repositories": p.repositories.iter().map(|r| serde_json::json!({"name": r.name, "github": r.github, "ready": w.repository_status(r).map(|s| s == Readiness::Ready), "readiness": w.repository_status(r).map(|s| format!("{s:?}")), "access": r.access.as_ref().map(|a| serde_json::json!({"role": a.role, "public": a.public, "checkedAt": a.checked_at}))})).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "workspaces": w.workspaces.iter().map(|x| serde_json::json!({"id": x.id, "kind": format!("{:?}", x.kind), "name": x.name, "account": x.account, "login": x.login})).collect::<Vec<_>>(),
        "activeWorkspace": w.active().id,
        "workspaceLine": crate::github::workspace_line(&w.active()),
        "allTicketCount": w.all_tickets.len(),
        "openCount": w.open_count(),
        "allProjects": w.all_projects.iter().map(|p| serde_json::json!({"name": p.name, "workspace": p.workspace})).collect::<Vec<_>>(),
        "meetingWorkspaces": &*w.meeting_workspaces,
        "listeningWorkspace": w.listening_destination().id,
        "boardProject": match &w.filter { crate::workbench::Filter::Project(id) => w.project(id).map(|p| &p.name), _ => None },
        "github": github_json(w),
        "shared": shared_json(w),
        "people": people_json(w),
        "pulls": crate::workbench::pulls::pulls_json(w),
        "workbenchWorking": w.working.is_some(),
        "meetingAgent": {
            "available": crate::agents::CAN_SEND_AGENT,
            "hasKey": w.has_agent_service_key(),
            "service": w.agent_service().label(),
            "sending": w.agent.sending,
            "form": w.agent.form.as_ref().map(|f| serde_json::json!({ "problem": f.problem })),
            "run": w.agent.run.as_ref().map(|r| serde_json::json!({ "place": r.place, "words": r.words(), "over": r.over, "trouble": r.trouble, "transcript": r.transcript, "speakers": r.speakers.iter().map(|s| s.name.clone()).collect::<Vec<_>>() })),
            "left": w.agent.left.iter().map(|r| r.meeting_id.is_some()).collect::<Vec<_>>(),
        },
        "room": room_json(w),
        "autoTickets": w.meeting_project().map(|p| p.name.clone()),
        "ticketWorkspaces": w.all_tickets.iter().map(|t| serde_json::json!({"number": t.number, "workspace": t.workspace})).collect::<Vec<_>>(),
        "heldMessages": w.held.iter().map(|m| m.text.clone()).collect::<Vec<_>>(),
        "repoFolders": w.repo_folders,
        "found": w.found.as_ref().map(|found| found.iter().map(|f| f.name.clone()).collect::<Vec<_>>()),
    })
}

/// The voice room. Nothing of its server, its keys or a pass is in it.
fn room_json(w: &WorkbenchState) -> serde_json::Value {
    serde_json::json!({
        "helper": w.room.helper,
        "server": w.has_room_server(),
        "passphrase": w.room.has_passphrase,
        "form": w.room.form.as_ref().map(|f| format!("{f:?}").split('(').next().unwrap_or_default().to_string()),
        "problem": w.room.problem,
        "offer": w.room.offer.as_ref().map(|o| serde_json::json!({ "host": o.host, "title": o.title })),
        "call": w.room.call.as_ref().map(|c| serde_json::json!({
            "title": c.title,
            "host": c.host,
            "words": c.words(),
            "over": c.over(),
            "me": c.me,
            "people": c.people.iter().map(|p| serde_json::json!({ "identity": p.identity, "name": p.name, "login": p.is_login(), "speaking": p.speaking, "muted": p.muted, "unreadable": p.unreadable })).collect::<Vec<_>>(),
            "muted": c.muted,
            "deafened": c.deafened,
            "encrypted": c.encrypted,
            "trouble": c.trouble,
            "notes": c.notes_words(),
            "transcript": c.transcript,
            "speakers": c.speakers.iter().map(|s| serde_json::json!({ "name": s.name, "login": s.login })).collect::<Vec<_>>(),
        })),
    })
}

fn state_snapshot(store: &Entity<Store>, notified: u64, clock: Instant, cx: &App) -> serde_json::Value {
    let s = &store.read(cx).state;
    let windows = cx.global::<AppWindows>();
    let overlay_rect = windows.overlay.as_ref().map(|o| crate::win::client_rect(o.2));
    let overlay_shown = windows.overlay.as_ref().map(|o| crate::win::visible(o.2));
    let mut json = serde_json::json!({
        "page": format!("{:?}", s.page),
        "status": format!("{:?}", s.overlay.status),
        "overlayText": s.overlay.text,
        "overlayVisible": s.overlay_visible,
        "overlayShown": overlay_shown,
        "overlayRect": overlay_rect,
        "overlayLayout": s.workbench.settings.overlay_layout,
        "overlayCue": windows.overlay.as_ref().map(|o| o.1.read(cx).cue + 1),
        "opacity": s.overlay_opacity,
        "latestReply": s.latest_reply,
        "transcript": s.transcript.as_ref(),
        "busy": s.busy,
        "listening": s.listening,
        "autoAnswerEnabled": store.read(cx).auto_answer_enabled(),
        "session": s.session_started_at.is_some(),
        "workspaceShown": windows.workspace.as_ref().is_some_and(|w| crate::win::visible(w.2)),
        "trayAvailable": crate::tray::available(cx),
        "syntheticInputs": commit_bird_platform::audio::synthetic_inputs(),
        "recorder": crate::ui::recorder::snapshot(cx),
        "companion": cx.try_global::<crate::tray::TrayState>().and_then(|s| s.panel).map(|(_,hwnd)| serde_json::json!({
            "hwnd": hwnd, "controls": crate::ui::probe::all_companion(), "rect": crate::win::client_rect(hwnd),
        })),
        "conversation": s.conversation.iter().map(|t| serde_json::json!({"q": t.question, "a": t.answer.chars().take(80).collect::<String>()})).collect::<Vec<_>>(),
        "chatActive": s.chat_active,
        "useScreen": s.use_screen_context,
        "stealth": s.stealth,
        "protection": s.screen_share_protection,
        "configurationError": s.configuration_error,
        "selectedMode": s.selected_mode,
        "modes": s.modes.iter().map(|m| m.id.clone()).collect::<Vec<_>>(),
        "contextFiles": s.context_files.iter().map(|f| serde_json::json!({"name": f.name, "available": f.available, "error": f.error})).collect::<Vec<_>>(),
        "contextReading": s.context_reading.iter().map(|f| f.name.clone()).collect::<Vec<_>>(),
        "contextText": s.context_text,
        "meetings": s.meetings.iter().map(|m| serde_json::json!({"title": m.title, "hasNotes": m.has_notes, "source": s.workbench.meeting_extras.get(&m.id).map(|e| e.source).unwrap_or_default(), "speakers": s.workbench.speakers(&m.id).iter().map(|s| &s.name).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "notice": s.notice.as_ref().map(|n| serde_json::json!({"text": n.text, "error": n.error, "link": n.link.map(|p| format!("{p:?}"))})),
        "settings": s.settings,
        "hasAgentKey": s.has_agent_key,
        "agentReady": s.agent_ready,
        "hasSttKey": s.has_stt_key,
        "appVersion": crate::updates::VERSION,
        "updateStatus": match s.updates {
            crate::updates::Status::Idle => "idle",
            crate::updates::Status::Checking => "checking",
            crate::updates::Status::Downloading => "downloading",
            crate::updates::Status::Current(..) => "current",
            crate::updates::Status::Available(_) => "available",
            crate::updates::Status::Withdrawn(..) => "withdrawn",
            crate::updates::Status::Staged(..) => "staged",
            crate::updates::Status::Failed(_) => "failed",
        },
        "stealthAvailable": s.stealth_available,
        "permissionStatus": s.permission_status,
    });
    if let (Some(all), serde_json::Value::Object(workbench)) = (json.as_object_mut(), workbench_json(s)) {
        all.extend(workbench);
        all.insert("deviceAccess".into(), serde_json::json!({
            "locked": s.access.locked(),
            "started": store.read(cx).started,
            "epoch": store.read(cx).permission_epoch,
        }));
        all.insert("palette".into(), serde_json::json!(crate::theme::appearance()));
        all.insert("systemPalette".into(), serde_json::json!(crate::system_palette(cx)));
        all.insert("savedAppearance".into(), serde_json::json!(s.workbench.settings.appearance.unwrap_or_default()));
        all.insert("code".into(), code_json(store.read(cx), notified));
        all.insert("recordingShortcut".into(), serde_json::json!(store.read(cx).recording()));
        all.insert("shortcutsOff".into(), serde_json::json!(store.read(cx).shortcuts_off()));
        if let Some((_, view, _)) = windows.workspace.as_ref() {
            let v = view.read(cx);
            all.insert("navigation".into(), serde_json::json!({
                "back": v.can_navigate(false, s),
                "forward": v.can_navigate(true, s),
            }));
            all.insert("boardLayout".into(), v.board.layout(cx, &s.workbench));
            if s.page == Page::Settings {
                all.insert("deviceChecks".into(), view.read(cx).checks.summary());
                all.insert("detectionSnoozed".into(), s.snoozed().into());
                all.insert("detectionStatus".into(), s.detection_status().into());
            }
            all.insert("shortcutForm".into(), crate::ui::settings::shortcuts_on_the_form(&view.read(cx).settings));
            // Render counters are sampled on the UI thread. File polling can lag either endpoint.
            all.insert("renderTime".into(), clock.elapsed().as_secs_f64().into());
            all.insert("renders".into(), crate::ui::probe::renders());
            if s.page == Page::Transcript {
                all.insert("transcriptClipboard".into(), serde_json::json!(crate::clipboard::text(cx)));
            }
            all.insert("times".into(), crate::timing::state());
            if let serde_json::Value::Object(home) = crate::ui::home::json(view.read(cx), s, cx) {
                all.extend(home);
            }
            all.insert("question".into(), crate::ui::fields::textarea_value(&view.read(cx).question, cx).into());
            all.insert("trial".into(), crate::ui::code::trial::state(cx));
            all.insert("probes".into(), serde_json::json!(crate::ui::probe::all()));
            all.insert("overlayProbes".into(), serde_json::json!(crate::ui::probe::all_overlay()));
        }
    }
    json
}

#[cfg(test)]
mod tests {
    use super::pending_commands;

    #[test]
    fn cursor_consumes_only_complete_commands_once_even_after_a_read_failure() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("commands.txt");
        let head = "page code\r\n";
        let next = "search café\ntrial run\n";
        let all = format!("{head}{next}");
        // Stop in the middle of a two-byte UTF-8 character.
        let split = all.find('é').unwrap() + 1;
        std::fs::write(&file, &all.as_bytes()[..split]).unwrap();
        let first = pending_commands(&file, 0).unwrap();
        assert_eq!(first, head);
        let offset = first.len() as u64;
        assert!(pending_commands(&file, offset).unwrap().is_empty());
        std::fs::remove_file(&file).unwrap();
        assert!(pending_commands(&file, offset).is_err());
        std::fs::write(&file, &all).unwrap();
        assert_eq!(pending_commands(&file, offset).unwrap(), next);
        assert!(pending_commands(&file, all.len() as u64).unwrap().is_empty());
    }
}
