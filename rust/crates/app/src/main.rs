//! Commit Bird desktop application. Rust and GPUI with native platform services.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod diagnostics;
mod agents;
mod assets;
mod access;
mod automation;
mod avatars;
mod call_detection;
mod clipboard;
mod codex;
mod controller;
mod github;
mod library;
mod listening;
mod meetings;
mod model;
mod people;
mod readiness;
mod updates;
mod profile;
mod recorder;
mod rooms;
mod services;
mod shortcuts;
mod shots;
mod theme;
mod timing;
mod tray;
mod ui;
mod win;
mod windows;
mod workbench;

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

use controller::{Action, Store, StoreEvent};
use model::Page;
use windows::AppWindows;

/// Keep the system sample separate from the saved choice, the Settings draft
/// and the palette currently on screen. Never read the OS from a render pass.
#[derive(Clone, Copy, Default)]
struct SystemPalette(theme::Appearance);

impl Global for SystemPalette {}

impl SystemPalette {
    fn observe(&mut self, light: Option<bool>) {
        if let Some(light) = light {
            self.0 = if light { theme::Appearance::White } else { theme::Appearance::Dark };
        }
    }

    fn resolve(self, saved: theme::Appearance) -> theme::Appearance {
        if saved == theme::Appearance::Auto { self.0 } else { saved }
    }
}

fn system_palette(cx: &App) -> theme::Appearance {
    cx.try_global::<SystemPalette>().copied().unwrap_or_default().0
}

/// Called before creating the first window, after a successful save, and on
/// appearance or activation events. The slow retry also works with only the tray.
fn sync_theme(saved: theme::Appearance, cx: &mut App) {
    let prior = cx.try_global::<SystemPalette>().copied();
    let mut system = prior.unwrap_or_default();
    system.observe(commit_bird_platform::appearance::apps_use_light());
    let changed = prior.is_none_or(|old| old.0 != system.0);
    if changed { cx.set_global(system); }
    let choice = system.resolve(saved);
    if prior.is_some() && choice == theme::appearance() {
        if changed { cx.refresh_windows(); } // Update the Auto preview under an explicit theme.
        return;
    }
    theme::set_appearance(choice);
    Theme::change(if choice == theme::Appearance::White { ThemeMode::Light } else { ThemeMode::Dark }, None, cx);
    let theme = Theme::global_mut(cx);
    theme.font_family = theme::FONT.into();
    theme.font_size = px(14.);
    theme.mono_font_family = theme::MONO.into();
    theme.window_border = transparent_black();
    theme.muted_foreground = theme::placeholder().into();
    theme.input = theme::border().into();
    theme.popover = theme::menu().into();
    theme.popover_foreground = theme::text().into();
    theme.border = theme::border().into();
    theme.background = theme::page().into();
    theme.foreground = theme::text().into();
    theme.primary = theme::brand().into();
    theme.primary_foreground = theme::on_brand().into();
    theme.selection = theme::terminal_selection().into();
    theme.caret = theme::text().into();
    if let Some(hwnd) = cx.try_global::<AppWindows>().and_then(|w| w.workspace.as_ref()).map(|w| w.2) {
        win::set_workspace_icons(hwnd, cx);
    }
    // A settings save may still hold a mutable borrow of the store.
    if cx.has_global::<tray::TrayState>() { cx.defer(tray::refresh); }
    cx.refresh_windows();
}

fn main() {
    if commit_bird_term::service::requested() {
        commit_bird_term::service::serve();
        return;
    }
    let shot = shots::parse_args();
    // `app.requestSingleInstanceLock()` + `second-instance` (`src/main.ts:1011`).
    let instance = if shot.is_none() {
        match commit_bird_platform::single_instance::acquire(&instance_name(std::env::var_os("COMMIT_BIRD_DATA_DIR").as_deref())) {
            Ok(instance) => Some(instance),
            Err(running) => {
                if let Err(e) = running.signal() {
                    eprintln!("{e}");
                }
                return;
            }
        }
    } else {
        None
    };
    gpui_kit::application().with_assets(ui::kit::icons::AppAssets).with_quit_mode(QuitMode::Explicit).run(move |cx: &mut App| {
        #[cfg(target_os = "macos")]
        commit_bird_platform::window::register_app_icon();
        gpui_kit::init(cx);
        match shot {
            Some(args) => run_shot(args, cx),
            None => run_app(instance, cx),
        }
    });
}

/// One instance per data folder: an isolated test run never takes over, or hands its
/// launch to, the user's own running app.
fn instance_name(data_dir: Option<&std::ffi::OsStr>) -> String {
    use std::hash::{Hash, Hasher};
    match data_dir {
        None => "CommitBird".into(),
        Some(dir) => {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            dir.to_string_lossy().to_lowercase().hash(&mut hasher);
            format!("CommitBird-{:016x}", hasher.finish())
        }
    }
}

fn initial_state() -> model::AppState {
    let mut state = shots::base_state();
    state.languages = commit_bird_core::settings::MEETING_LANGUAGES.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    state.displays = commit_bird_platform::screen::displays()
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(i, d)| (d.index.to_string(), if d.name.is_empty() { format!("Display {}", i + 1) } else { d.name.clone() }))
        .collect();
    state
}

fn run_app(instance: Option<commit_bird_platform::single_instance::Instance>, cx: &mut App) {
    if std::env::var_os("COMMIT_BIRD_DATA_DIR").is_none() {
        cx.background_executor().spawn(async { commit_bird_core::capture_temp::cleanup_interrupted() }).detach();
    }
    // Test isolation: COMMIT_BIRD_DATA_DIR replaces the normal profile folder and keeps keys in memory.
    let (secrets, data_dir): (Arc<dyn commit_bird_core::SecretStore>, std::path::PathBuf) = match std::env::var_os("COMMIT_BIRD_DATA_DIR") {
        Some(dir) => (Arc::new(commit_bird_core::MemorySecretStore::default()), dir.into()),
        None => (Arc::new(commit_bird_platform::secrets::KeyringSecretStore::new()), commit_bird_core::paths::app_data_dir()),
    };
    if let Err(reason) = profile::check(&data_dir) {
        profile::show_error(reason, cx);
        return;
    }
    let Ok(profile) = account::client::open(data_dir.clone(), secrets) else {
        profile::show_error("Cannot safely open this profile. Unlock your credential store and check the local account link.", cx);
        return;
    };
    if let Err(reason) = profile::check(&profile.dir) {
        profile::show_error(reason, cx);
        return;
    }
    let isolated = profile.dir != data_dir;
    let mut services = services::Services::new(profile.secrets, profile.dir, isolated);
    services.account.client = Some(profile.client);
    let network = std::env::var_os("COMMIT_BIRD_DATA_DIR").is_none().then(|| services.runtime.handle().clone());
    avatars::init(&services.data_dir, network, cx);
    let mut store_value = Store::with_services(initial_state(), services);
    store_value.start_workbench();
    store_value.state.access = access::Gate::Checking;
    sync_theme(store_value.state.workbench.settings.appearance.unwrap_or_default(), cx);
    store_value.state.overlay_opacity = {
        let p: i32 = store_value.state.setting("OVERLAY_OPACITY").parse().unwrap_or(100);
        if (30..=100).contains(&p) { p as f32 / 100. } else { 1. }
    };
    let store = cx.new(|_| store_value);
    cx.subscribe(&store, |_, event: &StoreEvent, cx| windows::on_store_event(event, cx)).detach();
    cx.observe(&store, |_, cx| tray::refresh(cx)).detach();
    cx.observe(&store, |store, cx| store.update(cx, |s, cx| s.sync_focus(cx))).detach();

    let overlay = windows::create_overlay(store.clone(), false, None, cx).ok();
    if let Some((_, _, hwnd)) = &overlay {
        win::hide(*hwnd);
    }
    cx.set_global(AppWindows { store: store.clone(), workspace: None, overlay });
    ui::recorder::install(store.clone(), cx);
    // Place the overlay on the preferred display (`selectedDisplay()`).
    windows::on_store_event(&StoreEvent::ResetOverlay, cx);
    windows::open_workspace(cx);
    windows::start_overlay_autosize(cx);
    windows::intercept_keys(cx);
    tray::create(cx);
    // Subscribe once for all popup lifetimes, including after leaving stealth.
    cx.on_window_closed(|cx, id| {
        if cx.try_global::<tray::TrayState>().and_then(|s| s.panel).is_some_and(|(h, _)| h.window_id() == id) {
            cx.global_mut::<tray::TrayState>().panel = None;
        }
    }).detach();

    // Hotkeys live on the main thread, which pumps their Win32 messages.
    store.update(cx, |s, cx| {
        match commit_bird_platform::hotkeys::Hotkeys::new() {
            Ok(h) => s.services.as_mut().unwrap().hotkeys = Some(h),
            Err(e) => s.notify_user(e, true, cx),
        }
        s.register_hotkeys(cx);
        if let Some(error) = instance.as_ref().and_then(|i| i.error()) {
            s.notify_user(error, true, cx);
        }
        s.refresh_from_services();
        s.inspect_speech(cx);
        s.check_device_access(cx);
    });

    automation::start(store.clone(), cx);

    // One loop polls hotkeys, the tray menu and second-instance signals.
    cx.spawn(async move |cx| {
        let mut palette_check = std::time::Instant::now();
        let mut previous_poll = std::time::SystemTime::now();
        loop {
            cx.background_executor().timer(Duration::from_millis(30)).await;
            let open_requested = instance.as_ref().is_some_and(|i| i.poll_signals());
            // The monotonic clock can pause during sleep on Mac. Recheck on
            // the first poll after a long gap even if no window was activated.
            let now = std::time::SystemTime::now();
            let resumed = now.duration_since(previous_poll).is_ok_and(|gap| gap >= Duration::from_secs(10));
            previous_poll = now;
            cx.update(|cx| {
                if resumed { store.update(cx, |s, cx| s.check_device_access(cx)); }
                if palette_check.elapsed() >= Duration::from_secs(5) {
                    let saved = store.read(cx).state.workbench.settings.appearance.unwrap_or_default();
                    sync_theme(saved, cx);
                    palette_check = std::time::Instant::now();
                }
                if open_requested {
                    let stealth = store.read(cx).state.stealth;
                    if !stealth {
                        windows::open_workspace(cx);
                    }
                }
                let window_shown = cx.global::<AppWindows>().workspace.as_ref().is_some_and(|x| win::visible(x.2));
                store.update(cx, |s, cx| {
                    s.follow_recording(window_shown, cx);
                    s.poll_calls(resumed, cx);
                });
                let (overlay_in_front, workspace_in_front) = {
                    let fg = win::foreground();
                    let w = cx.global::<AppWindows>();
                    (w.overlay.as_ref().is_some_and(|x| x.2 == fg), w.workspace.as_ref().is_some_and(|x| x.2 == fg))
                };
                store.update(cx, |s, _| s.update_contextual_hotkeys(overlay_in_front, workspace_in_front));
                store.update(cx, |s, cx| s.resume_quiet_turn(cx));
                let pressed = store.update(cx, |s, _| s.services.as_mut().and_then(|svc| svc.hotkeys.as_mut()).map(|h| h.poll()).unwrap_or_default());
                for (name, state) in pressed {
                    if state != commit_bird_platform::hotkeys::Pressed::Down {
                        continue;
                    }
                    if std::env::var_os("COMMIT_BIRD_DEBUG").is_some() {
                        eprintln!("hotkey {name}");
                    }
                    if let Some(action) = shortcuts::action_for(&name).or_else(|| workbench::hotkey_action(&name)) {
                        Store::dispatch(&store, action, cx);
                    }
                }
                for id in tray::poll(cx) {
                    let action = match id.as_str() {
                        "companion" => { ui::companion::show(cx); None }
                        "toggle" if store.read(cx).state.session_open() => Some(Action::OverlayAudio),
                        "toggle" => { ui::companion::show(cx); None }
                        "open" => Some(Action::OpenWorkspace),
                        "stealth" => Some(Action::ToggleStealth),
                        "settings" => Some(Action::OpenPage(Page::Settings)),
                        "history" => Some(Action::OpenPage(Page::History)),
                        "stop" => Some(Action::EndSession),
                        "quit" => {
                            if let Some((handle, _, _)) = cx.global::<AppWindows>().workspace.clone() {
                                let _ = handle.update(cx, |_, window, cx| windows::request_close(window, cx));
                            } else {
                                Store::dispatch(&store, Action::Quit, cx);
                            }
                            None
                        }
                        _ => None,
                    };
                    if let Some(action) = action {
                        Store::dispatch(&store, action, cx);
                    }
                }
            });
        }
    })
    .detach();

    cx.on_app_quit(|cx| {
        // `before-quit`: save the meeting, then detach or stop the terminals. Windows
        // shutting down comes here too, without the question of `Action::Quit`.
        let store = cx.global::<AppWindows>().store.clone();
        store.update(cx, |s, _| s.end_on_quit());
        async {}
    })
    .detach();
}

fn run_shot(args: shots::ShotArgs, cx: &mut App) {
    let (mut state, kind) = shots::shot(&args.id);
    // Stills may use offline avatar fixtures in an isolated data folder.
    if let Some(dir) = std::env::var_os("COMMIT_BIRD_DATA_DIR") {
        avatars::init(std::path::Path::new(&dir), None, cx);
    }
    // Stills never read or write a user's settings.
    let choice = match std::env::var("COMMIT_BIRD_SHOT_THEME").as_deref() {
        Ok("white" | "light") => theme::Appearance::White,
        Ok("original" | "dark") => theme::Appearance::Dark,
        Ok("auto") => theme::Appearance::Auto,
        _ => theme::Appearance::default(),
    };
    state.workbench.settings.appearance = Some(choice);
    sync_theme(choice, cx);
    let store = cx.new(|_| Store::new(state));
    let events = store.clone();
    let out = args.out.clone();
    match kind {
        shots::ShotWindow::Kit => run_kit_shot(out, cx),
        shots::ShotWindow::Workspace => {
            let modes_shot = match args.id.as_str() {
                "S10" => Some("general"),
                "P07" => Some("release-review"),
                _ => None,
            };
            let (_, view, hwnd) = windows::create_workspace(store, 60., 40., cx).expect("workspace");
            if args.id.starts_with("AUDIO-") {
                view.update(cx, |v, cx| ui::audio::open_for_still(v, &args.id, cx));
            }
            if args.id.starts_with("ONBOARD-") {
                view.update(cx, |v, _| ui::onboarding::open_for_still(v, &args.id));
            }
            if let Some(mode) = modes_shot {
                let _ = view_window_update(&view, mode, cx);
            }
            if args.id == "P07" {
                let view = view.clone();
                // Opening the editor ends with "nothing changed".
                cx.defer(move |cx| cx.defer(move |cx| view.update(cx, |v, _| v.page_state.mode_edited = true)));
            }
            if let Some(ticket) = shots::open_ticket_for(&args.id) {
                let opened = cx.windows().into_iter().next();
                let _ = opened.map(|window| window.update(cx, |_, window, cx| view.update(cx, |v, cx| ui::board::open_ticket(v, ticket, window, cx))));
            }
            if args.id == "S20P" {
                view.update(cx, |v, _| v.board.show_people());
            }
            if let Some((id, title, notes, transcript)) = shots::open_meeting_for(&args.id) {
                let event = StoreEvent::MeetingOpened { times: None, id: id.into(), title: title.into(), notes: notes.into(), transcript: transcript.into() };
                events.update(cx, |_, cx| cx.emit(event));
                if args.id.starts_with("RECAP-") {
                    let shot = args.id.clone();
                    let view = view.clone();
                    cx.defer(move |cx| {
                        if let Some(w) = cx.windows().into_iter().next() {
                            let _ = w.update(cx, |_, window, cx| view.update(cx, |v, cx| ui::home::recap_still(v, &shot, window, cx)));
                        }
                    });
                }
            }
            if let Some(section) = shots::section_for(&args.id) {
                let (unsaved, recording) = (args.id.starts_with("P08"), args.id == "P09R");
                let opened = cx.windows().into_iter().next();
                let _ = opened.map(|window| window.update(cx, |_, window, cx| view.update(cx, |v, cx| ui::settings::open_for_still(v, section, unsaved, recording, window, cx))));
            }
            if args.id == "S45" {
                let opened = cx.windows().into_iter().next();
                let _ = opened.map(|window| window.update(cx, |_, window, cx| ui::board::open_menu_for_still(&events, shots::BOARD_MENU_TICKET, window, cx)));
            }
            let terminals = matches!(args.id.as_str(), "TERM" | "S41");
            if args.id == "S41D" {
                view.update(cx, |v, _| v.code.changes.show_file(shots::SAMPLE_TICKET, "checkout-api", "src/payments/retry.rs"));
            }
            if terminals {
                ui::code::bench::open_for_still(&events, cx);
            }
            let scroll = shots::scroll_for(&args.id);
            if scroll > 0. {
                view.update(cx, |v, _| v.main_scroll.set_offset(point(px(0.), px(-scroll))));
            }
            // Keep other windows from covering the capture.
            win::show_no_activate(hwnd, true);
            if let Some((w, h)) = args.size {
                // A still of a whole screen starts at its corner.
                let (x, y) = if w >= 1920 { (0, 0) } else { (win::client_rect(hwnd).0, win::client_rect(hwnd).1) };
                win::set_client_bounds(hwnd, x, y, w, h, true);
            }
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_millis(if terminals { 5000 } else { 900 })).await;
                if scroll < 0. {
                    // The end is known once the page was laid out.
                    view.update(cx, |v, cx| {
                        let end = v.main_scroll.max_offset().y;
                        v.main_scroll.set_offset(point(px(0.), -(end + px(scroll)).max(px(0.))));
                        cx.notify();
                    });
                }
                cx.background_executor().timer(Duration::from_millis(900)).await;
                let (x, y, w, h) = win::client_rect(hwnd);
                let result = win::capture_screen(x, y, w, h).ok_or("capture failed".to_string()).and_then(|px| shots::save_png(&out, w as u32, h as u32, px));
                println!("shot {out}: {w}x{h} {result:?}");
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
        shots::ShotWindow::Overlay { transcript_open } => {
            let (_, view, hwnd) = windows::create_overlay(store, true, Some((60., 40., 900.)), cx).expect("overlay");
            let more = shots::more_open_for(&args.id);
            view.update(cx, |v, _| {
                v.open_transcript(transcript_open);
                v.set_more_open(more);
            });
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_millis(1800)).await;
                let height = cx.update(|cx| view.read(cx).content_height).max(160.).ceil() as i32;
                let (x, y, w, _) = win::client_rect(hwnd);
                let result = win::capture_screen(x, y, w, height).ok_or("capture failed".to_string()).and_then(|px| shots::save_png(&out, w as u32, height as u32, px));
                println!("shot {out}: {w}x{height} {result:?}");
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
    }
}

/// The kit on one picture: the window takes it part by part, and the parts are put together.
fn run_kit_shot(out: String, cx: &mut App) {
    let (handle, view) = gpui_kit::open_window(windows::workspace_options(60., 40.), cx, |window, cx| cx.new(|cx| ui::kit::gallery::Gallery::new(window, cx))).expect("window");
    let hwnd = handle.update(cx, |_, window, _| win::hwnd_of(window)).ok().flatten().unwrap_or_default();
    win::show_no_activate(hwnd, true);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(1500)).await;
        let (x, y, w, h) = win::client_rect(hwnd);
        let more = cx.update(|cx| f32::from(view.read(cx).scroll.max_offset().y)).round() as i32;
        let (row, mut pixels, mut at) = (w as usize * 4, Vec::new(), 0);
        loop {
            cx.update(|cx| {
                view.update(cx, |v, cx| {
                    v.scroll.set_offset(point(px(0.), px(-at as f32)));
                    cx.notify();
                })
            });
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let Some(part) = win::capture_screen(x, y, w, h) else { break };
            // The last part overlaps the one before it.
            let known = pixels.len() / row;
            pixels.extend_from_slice(&part[(known - at as usize) * row..]);
            if at >= more {
                break;
            }
            at = (at + h).min(more);
        }
        let height = (pixels.len() / row) as u32;
        let result = shots::save_png(&out, w as u32, height, pixels);
        println!("shot {out}: {w}x{height} {result:?}");
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Reference still S10: the Modes page with the General editor open.
fn view_window_update(view: &Entity<ui::workspace::WorkspaceView>, mode: &str, cx: &mut App) -> Option<()> {
    let handle = cx.windows().into_iter().next()?;
    let _ = handle.update(cx, |_, window, cx| {
        view.update(cx, |v, cx| {
            let mode = v.store.read(cx).state.modes.iter().find(|m| m.id == mode).cloned();
            ui::pages::open_mode_editor(v, mode.as_ref(), window, cx);
        })
    });
    Some(())
}

#[cfg(test)]
mod tests {
    use super::{SystemPalette, instance_name};
    use std::ffi::OsStr;

    #[test]
    fn auto_retries_failed_reads_without_replacing_explicit_choices() {
        use crate::theme::Appearance::{Auto, Dark, White};
        let mut system = SystemPalette::default();
        for (read, expected) in [
            (None, Dark), (Some(true), White), (None, White),
            (Some(false), Dark), (None, Dark), (Some(true), White),
        ] {
            system.observe(read);
            assert_eq!(system.resolve(White), White);
            assert_eq!(system.resolve(Dark), Dark);
            assert_eq!(system.resolve(Auto), expected);
        }
    }

    #[test]
    fn a_test_data_folder_gets_its_own_instance() {
        assert_eq!(instance_name(None), "CommitBird");
        let a = instance_name(Some(OsStr::new("C:/Temp/a")));
        assert_ne!(a, instance_name(None));
        assert_ne!(a, instance_name(Some(OsStr::new("C:/Temp/b"))));
        // Windows paths ignore case.
        assert_eq!(a, instance_name(Some(OsStr::new("c:/temp/A"))));
    }
}
