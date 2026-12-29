//! The session of a ticket: its terminals as tabs, the one that is open, and what can be done
//! with the session.
use std::collections::HashMap;

use commit_bird_core::workbench::sessions::CodeSession;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::keys::TabKey;
use super::page::code;
use super::setup;
use super::terminal::{TerminalEvent, TerminalView};
use crate::controller::Store;
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, MenuEntry, Status, Tip, Tone, icons, menu_row, menu_separator};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::code::{CliKind, CodeAction, CodeLocation, CodeState, Tab, TabKind, TicketMove};

/// The views of the live terminals, one for each tab that was open once.
#[derive(Default)]
pub struct Views {
    views: HashMap<String, (Entity<TerminalView>, Subscription)>,
    /// The tab that was on the page in the last frame.
    shown: Option<String>,
    strip: ScrollHandle,
}

impl Views {
    /// The view of the active tab, made when there is none yet. A tab that was started again has
    /// another terminal and gets a new view. A tab that comes to the page gets the keyboard.
    fn follow(&mut self, store: &Entity<Store>, code: &CodeState, window: &mut Window, cx: &mut App) -> Option<Entity<TerminalView>> {
        self.views.retain(|id, _| code.tab(id).is_some());
        let terminal = code.active.clone().and_then(|id| self.terminal(store, code, id, true, window, cx));
        // A launcher or a stopped tab took focus. Returning to a live pane must
        // focus it even when it was the last terminal drawn.
        if terminal.is_none() {
            self.leave();
        }
        terminal
    }
    fn terminal(
        &mut self,
        store: &Entity<Store>,
        code: &CodeState,
        id: String,
        active: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Entity<TerminalView>> {
        let Some(session) = store.read(cx).terminal(&id) else {
            return super::bench::sample(&id, cx);
        };
        let known = self
            .views
            .get(&id)
            .is_some_and(|(view, _)| std::sync::Arc::ptr_eq(view.read(cx).session(), &session));
        if !known {
            let view = TerminalView::open(store, &id, window, cx)?;
            let keys = {
                let (store, id) = (store.clone(), id.clone());
                cx.subscribe(&view, move |_, event, cx| {
                    if let TerminalEvent::Tab(key) = event {
                        key_of_tabs(*key, &id, &store, cx);
                    }
                })
            };
            self.views.insert(id.clone(), (view, keys));
        }
        let view = self.views.get(&id)?.0.clone();
        if known && code.unnamed_cli_folder(&id).is_none() {
            view.update(cx, |v, _| v.stop_naming());
        }
        if active && (!known || self.shown.as_ref() != Some(&id)) {
            // After this picture: a focus that moves while one is made is not told to the view.
            let focus = view.read(cx).focus_handle();
            window.defer(cx, move |window, cx| {
                if !kit::dialog_is_open(cx) {
                    window.focus(&focus, cx);
                }
            });
            if let Some(at) = code
                .tab(&id)
                .and_then(|tab| code.tabs_of(&tab.session).iter().position(|t| t.id == id))
            {
                self.strip.scroll_to_item(at);
            }
            self.shown = Some(id);
        }
        Some(view)
    }

    /// No terminal is on the page.
    pub(super) fn leave(&mut self) {
        self.shown = None;
    }
}

fn send(store: &Entity<Store>, action: CodeAction, cx: &mut App) {
    Store::dispatch(store, code(action), cx);
}

fn key_of_tabs(key: TabKey, tab: &str, store: &Entity<Store>, cx: &mut App) {
    let session = store.read(cx).state.workbench.code.tab(tab).map(|t| t.session.clone());
    let action = match (key, session) {
        (TabKey::New, Some(session)) => CodeAction::OpenShell(session),
        (TabKey::New, None) => return,
        (TabKey::Close, _) => CodeAction::CloseTab { id: tab.to_string(), confirmed: false },
        (TabKey::Previous, _) => CodeAction::PreviousTab,
        (TabKey::Next, _) => CodeAction::NextTab,
    };
    send(store, action, cx);
}

/// What fills the page: what happened to the ticket, the tabs, the terminal, how it ended.
pub(super) fn session(view: &mut WorkspaceView, state: &AppState, id: &str, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Div {
    let c = &state.workbench.code;
    let store = view.store.clone();
    let terminal = view.code.views.follow(&store, c, window, cx);
    let session = c.session(id);
    let tabs = c.tabs_of(id);
    let active = c.active.as_deref().and_then(|id| c.tab(id)).filter(|t| t.session == id);
    let instructions = active.and_then(|tab| {
        let text = view.code.instructions.get(&tab.id)?.clone();
        let target = terminal.clone()?;
        let (v, key) = (view.view.clone(), tab.id.clone());
        let dismiss = kit::icon_button("dismiss-task", icons::CLOSE, "Dismiss instructions")
            .probe("dismissTask")
            .on_click(move |_, _, cx| {
                let _ = v.update(cx, |v, cx| {
                    v.code.instructions.remove(&key);
                    cx.notify();
                });
            });
        let copy = kit::button("copy-ready-task", "Copy")
            .quiet()
            .on_click(view.act(crate::controller::Action::CopyText(text.clone())));
        let (owner, id) = (store.clone(), tab.id.clone());
        let paste = kit::button("review-task", "Review and paste")
            .raised()
            .icon(icons::FILE_CODE)
            .probe("pasteAction")
            .on_click(move |_, window, cx| review_instructions(&owner, &id, &target, &text, window, cx));
        Some(
            kit::banner(Tone::Info, format!("Instructions ready for {}.", tab.name))
                .action(copy)
                .action(paste)
                .action(dismiss),
        )
    });
    let body = match (active, terminal) {
        _ if tabs.is_empty() => match session {
            Some(ticket) => nothing_open(view, state, ticket),
            None => project_launcher(view, c, id),
        }
        .into_any_element(),
        (Some(tab), terminal) => {
            use crate::ui::desktop::{Panel, handle};
            let mut main = pane(&store, tab, terminal, true, cx);
            let views = &mut view.code.views;
            let pairs = &mut view.desktop.layout.splits;
            let before = pairs.len();
            pairs.retain(|session, (a, b, _)| a != b && [a, b].iter().all(|id| c.tab(id).is_some_and(|t| t.session == *session)));
            let replaced = if let Some((a, b, _)) = pairs.get_mut(id) && tab.id != *a && tab.id != *b {
                *b = tab.id.clone();
                true
            } else { false };
            if replaced || before != pairs.len() { view.desktop.flush(); }
            if let Some((a, b, stack)) = view.desktop.layout.splits.get(id) {
                let (first, stack) = (*a == tab.id, *stack);
                let other = if first { b.clone() } else { a.clone() };
                if let Some(second) = c.tab(&other).filter(|t| t.session == id && t.id != tab.id) {
                    let secondary = views.terminal(&store, c, other, false, window, cx);
                    main = main.border_color(t::brand());
                    let secondary = pane(&store, second, secondary, false, cx);
                    let (left, right) = if first { (main, secondary) } else { (secondary, main) };
                    let fraction = view.desktop.layout.split_size(id, stack);
                    let total = div().relative().flex_1().min_w_0().min_h_0().flex().when(stack, |d| d.flex_col());
                    let left = left
                        .flex_none()
                        .map(|d| if stack { d.h(relative(fraction)) } else { d.w(relative(fraction)) });
                    total
                        .child(left)
                        .child(handle(if stack { Panel::Stacked } else { Panel::Across }, cx))
                        .child(right)
                        .into_any_element()
                } else {
                    main.into_any_element()
                }
            } else {
                main.into_any_element()
            }
        }
        (None, _) => surface().into_any_element(),
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(8.))
        .children(c.folder(id).map(|f| super::sessions::bar(view, c, f)))
        .children(session.and_then(|s| moved(view, c, &s.ticket_id)))
        .children(session.and_then(|s| super::pair::bar(view, state, s)))
        .children(instructions)
        .when(!tabs.is_empty(), |d| d.child(strip(view, state, id, &tabs)))
        .child(body)
        .children(active.filter(|t| !t.running && !t.starting).map(|t| ended(view, t)))
}

/// A meeting handoff is stricter than ordinary terminal paste. The shell can stay open after a CLI exits.
fn review_instructions(store: &Entity<Store>, id: &str, target: &Entity<TerminalView>, text: &str, window: &mut Window, cx: &mut App) {
    const KEY: &str = "review-instructions";
    let (store, id, target) = (store.clone(), id.to_owned(), target.clone());
    let text: String = text
        .trim_end()
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    kit::open_dialog(KEY, window, cx, move |_, cx| {
        let dialog = kit::dialog("Paste these instructions?").width(680.);
        let session = target.read(cx).session().clone();
        let Some((own, kind, folder)) = store.read(cx).handoff_shell_size(&id, &session) else {
            return dialog
                .sentence("The assistant is no longer active. Nothing was pasted.")
                .done("Close");
        };
        let (store, id, target, prompt) = (store.clone(), id.clone(), target.clone(), text.clone());
        let paste = kit::button("paste-instructions", "Paste")
            .primary()
            .probe("terminalPasteNow")
            .on_click(move |_, window, cx| {
                kit::close_dialog(KEY, window, cx);
                let (store, id, target, prompt) = (store.clone(), id.clone(), target.clone(), prompt.clone());
                let (check, original, folder) = (session.clone(), session.clone(), folder.clone());
                window
                    .spawn(cx, async move |cx| {
                        let ready = cx.background_executor().spawn(async move {
                            let cli = commit_bird_term::find_cli(kind).ok_or_else(|| format!("Install {} and retry.", kind.name()))?;
                            commit_bird_term::verify_subscription(&cli, kind, &folder)?;
                            Ok::<_, String>(check.processes().len() > own)
                        }).await;
                        let _ = cx.update(|_, cx| {
                            if let Err(reason) = ready {
                                store.update(cx, |s,cx| s.notify_user(reason, true, cx));
                            } else if ready == Ok(true) && store.read(cx).handoff_shell_size(&id, &original).is_some() {
                                target.update(cx, |v, cx| v.paste_now(&prompt, cx));
                            } else {
                                store.update(cx, |s, cx| {
                                    s.notify_user("The assistant is not ready. Nothing was pasted.", true, cx)
                                });
                            }
                        });
                    })
                    .detach();
            });
        dialog
            .sentence("Check that the assistant is ready for a new task. It may act on multiple lines immediately.")
            .body(
                div()
                    .type_code()
                    .p(px(12.))
                    .bg(t::chrome())
                    .rounded(t::RADIUS_8)
                    .child(text.clone()),
            )
            .action(paste)
    });
}

fn pane(store: &Entity<Store>, tab: &Tab, terminal: Option<Entity<TerminalView>>, active: bool, cx: &mut App) -> Div {
    let pane = surface().relative().p(px(8.));
    if let Some(terminal) = terminal {
        pane.child(super::slot(terminal.into(), cx))
            .child(probe(if active { "codeTerminal" } else { "secondTerminal" }))
    } else if tab.starting || tab.running {
        pane.child(super::terminal::waiting(&tab.name))
    } else {
        let (store, id) = (store.clone(), tab.id.clone());
        pane.flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap(px(10.))
            .child(kit::icon(icons::CODE, 24.).text_color(t::brand()))
            .child(kit::section_title(tab.name.clone()))
            .child(kit::help("Saved tab · Process stopped"))
            .when(!active, |d| {
                d.child(kit::button("resume-secondary", "Reopen").raised().on_click(move |_, _, cx| {
                    send(&store, CodeAction::SelectTab(id.clone()), cx);
                    send(&store, CodeAction::RestartTab(id.clone()), cx);
                }))
            })
    }
}

/// What a terminal lies on.
fn surface() -> Div {
    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .rounded(t::RADIUS_8)
        .bg(t::chrome())
        .border_1()
        .border_color(t::border())
}

/// The move of the ticket to IN PROGRESS, while it is not there yet.
fn moved(view: &WorkspaceView, c: &CodeState, ticket: &str) -> Option<kit::Banner> {
    Some(match c.moves.get(ticket)? {
        TicketMove::Waiting => kit::banner(Tone::Info, "The ticket moves to In progress after the current action on GitHub."),
        TicketMove::Running => kit::banner(Tone::Info, "The ticket is moving to In progress…"),
        TicketMove::Failed(why) => kit::banner(Tone::Warn, why.clone())
            .title("The ticket did not move to In progress")
            .action(kit::button("code-retry-move", "Try again").raised().probe("codeRetryMove").on_click(view.act(code(CodeAction::RetryMove(ticket.to_string()))))),
    })
}

/// A provider can change its own terminal title at any time. Session labels
/// follow the current metadata, including after a restore or a manual rename.
pub(crate) fn tab_label(state: &AppState, tab: &Tab) -> String {
    if tab.kind == TabKind::Shell {
        return short(&tab.title);
    }
    let w = &state.workbench;
    if let Some(f) = w.code.folder(&tab.session) {
        return f.name.clone();
    }
    w.code.session(&tab.session)
        .and_then(|s| w.session_ticket(s).map(|ticket| s.label(ticket)))
        .unwrap_or_else(|| tab.name.clone())
}

fn strip(view: &WorkspaceView, state: &AppState, session: &str, tabs: &[&Tab]) -> Div {
    let c = &state.workbench.code;
    let store = &view.store;
    let tab = |(n, tab): (usize, &&Tab)| {
        let (status, says) = match tab {
            Tab { starting: true, .. } => (Some(Status::Working), "It is being opened."),
            Tab { running: false, .. } => (Some(Status::Offline), "It has ended."),
            Tab { program: true, bell: true, .. } => (Some(Status::Ready), "It rang."),
            Tab { program: true, .. } => (Some(Status::Ready), "A program is running."),
            Tab { bell: true, .. } => (None, "It rang."),
            _ => (None, "No program is running."),
        };
        let (open, close) = ((store.clone(), tab.id.clone()), (store.clone(), tab.id.clone()));
        let label = tab_label(state, tab);
        let tip = match tab.kind {
            TabKind::Cli(kind) => Tip::new(label.clone()).line(format!("{} · {says}", kind.label())),
            TabKind::Shell => Tip::new(tab.title.clone()).line(says),
        };
        let button = kit::tab(SharedString::from(format!("terminal-{}", tab.id)), label)
            .icon(match tab.kind { TabKind::Cli(kind) => icons::Mark::from(kind), TabKind::Shell => icons::CODE.into() })
            .status(status)
            .selected(c.active.as_ref() == Some(&tab.id))
            .unread(tab.bell)
            .tip(tip)
            .probe(format!("codeTab{}", n + 1))
            .on_press(move |_, cx| send(&open.0, CodeAction::SelectTab(open.1.clone()), cx))
            .on_close("Close terminal", move |_, cx| send(&close.0, CodeAction::CloseTab { id: close.1.clone(), confirmed: false }, cx));
        let target = if c.folder(session).is_some() {
            CodeLocation::Folder(session.to_owned())
        } else {
            CodeLocation::Session(session.to_owned())
        };
        super::sessions::context_menu(store, &state.workbench.active_workspace, target, Some(&tab.id), button)
    };
    let split = |stack: bool| {
        let (v, session) = (view.view.clone(), session.to_string());
        let on = view.desktop.layout.splits.get(&session).is_some_and(|(_, _, s)| *s == stack);
        let (key, icon, tip) = if stack {
            ("splitDown", icons::ROWS, "Stack terminals")
        } else {
            ("splitRight", icons::COLUMNS, "Side by side")
        };
        kit::icon_button(key, icon, if on { "Return to one pane" } else { tip })
            .probe(key)
            .on(on)
            .on_click(move |_, _, cx| {
                let _ = v.update(cx, |v, cx| {
                    if on {
                        v.desktop.layout.splits.remove(&session);
                    } else if let Some(pair) = v.desktop.layout.splits.get_mut(&session) {
                        pair.2 = stack;
                    } else {
                        let c = &v.store.read(cx).state.workbench.code;
                        let Some(active) = c.active.clone() else { return };
                        if c.tabs_of(&session).len() == 1 {
                            send(&v.store, CodeAction::OpenShell(session.clone()), cx);
                        }
                        let c = &v.store.read(cx).state.workbench.code;
                        if let Some(other) = c.tabs_of(&session).iter().rev().find(|t| t.id != active) {
                            let (a, b) = if c.tabs_of(&session).first().is_some_and(|t| t.id == active) {
                                (active, other.id.clone())
                            } else {
                                (other.id.clone(), active)
                            };
                            v.desktop.layout.splits.insert(session.clone(), (a, b, stack));
                        }
                    }
                    v.desktop.flush();
                    v.desktop.changed(cx);
                });
            })
    };
    let more = kit::icon_button("code-add", icons::ADD, "New terminal").probe("codeAdd").menu(add_menu(view, c, session));
    div()
        .flex_none()
        .w_full()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(
            div()
                .id("code-tabs")
                .flex_initial()
                .min_w_0()
                .overflow_x_scroll()
                .track_scroll(&view.code.views.strip)
                .flex()
                .gap(px(4.))
                .children(tabs.iter().enumerate().map(tab)),
        )
        .child(more)
        .child(split(false))
        .child(split(true))
}

/// The title of a tab without the folders before it: the cmd of Windows puts its own path, and
/// the path of the program it runs, in front of what a person looks for.
fn short(title: &str) -> String {
    let title = match title.split_once(" - ") {
        Some((shell, runs)) if shell.to_ascii_lowercase().ends_with(".exe") && !runs.trim().is_empty() => runs.trim(),
        _ => title,
    };
    let Some(rest) = title.strip_prefix('"') else { return title.into() };
    let (path, more) = rest.split_once('"').unwrap_or((rest, ""));
    format!("{}{more}", path.rsplit(['\\', '/']).next().unwrap_or(path))
}

/// What can be opened in a session, and with which shell.
fn add_menu(view: &WorkspaceView, c: &CodeState, session: &str) -> impl Fn(&mut Window, &mut App) -> Vec<MenuEntry> + 'static + use<> {
    let (store, id) = (view.store.clone(), session.to_owned());
    let tracked = c.session(session);
    let shell = tracked.and_then(|s| s.shell.clone()).or_else(|| c.folder(session).and_then(|f| f.shell.clone()));
    let plans = tracked.is_some();
    let (clis, shells) = (c.clis.clone(), c.shells.clone());
    move |_, _| {
        let act = |action: CodeAction| {
            let store = store.clone();
            move |_: &mut Window, cx: &mut App| send(&store, action.clone(), cx)
        };
        let tool = |kind: CliKind, plan_only: bool| {
            let (store, id) = (store.clone(), id.clone());
            move |_: &mut Window, cx: &mut App| {
                send(&store, CodeAction::SetCli(kind), cx);
                send(&store, CodeAction::OpenCli { session: id.clone(), plan_only }, cx);
            }
        };
        let there = |kind: CliKind| clis.iter().any(|c| c.kind == kind && c.path.is_some());
        let mut rows: Vec<MenuEntry> = vec![menu_row("New terminal").icon(icons::CODE).hint(if cfg!(target_os = "macos") { "Cmd+T" } else { "Ctrl+Shift+T" }).probe("menuNewTerminal").on_pick(act(CodeAction::OpenShell(id.clone()))).into()];
        for kind in CliKind::ALL {
            let why = (!there(kind)).then_some("It is not installed on this PC.");
            rows.push(menu_row(format!("Start {}", kind.label())).icon(kind).blocked(why).probe(format!("menuOpen-{}", kind.id())).on_pick(tool(kind, false)).into());
        }
        for kind in CliKind::ALL.into_iter().filter(|kind| plans && there(*kind)) {
            rows.push(menu_row(format!("Plan with {}", kind.label())).icon(kind).probe(format!("menuOpenPlan-{}", kind.id())).on_pick(tool(kind, true)).into());
        }
        if shells.len() > 1 {
            rows.push(menu_separator());
            rows.push(MenuEntry::Heading("Shell for new terminals".into()));
            rows.extend(shells.iter().enumerate().map(|(n, s)| {
                let chosen = shell.as_ref().map_or(n == 0, |id| *id == s.id);
                MenuEntry::from(menu_row(s.name.clone()).checked(chosen).probe(format!("menuShell-{}", s.id)).on_pick(act(CodeAction::SetShell(s.id.clone()))))
            }));
        }
        rows
    }
}

/// The menu of the session, in the header.
pub(super) fn session_menu(view: &WorkspaceView, session: &CodeSession) -> impl Fn(&mut Window, &mut App) -> Vec<MenuEntry> + 'static + use<> {
    let (store, id, owner) = (view.store.clone(), session.id.clone(), session.workspace.clone());
    move |_, _| {
        let (s, key) = (store.clone(), id.clone());
        let copy = menu_row("Copy folder").icon(icons::COPY).probe("menuCopyFolder")
            .on_pick(move |_, cx| send(&s, CodeAction::CopySessionPath(key.clone()), cx));
        let mut items = vec![copy.into(), menu_separator()];
        items.extend(super::sessions::actions(&store, &owner, &CodeLocation::Session(id.clone())));
        items
    }
}

/// Starting a tool here sends no task. The path is visible before anything starts.
fn project_launcher(view: &WorkspaceView, c: &CodeState, session: &str) -> Div {
    let mut buttons = div().flex().flex_wrap().justify_center().gap(px(8.));
    for kind in [CliKind::Codex, CliKind::Claude] {
        let (store, id) = (view.store.clone(), session.to_owned());
        let installed = c.clis.iter().any(|cli| cli.kind == kind && cli.path.is_some());
        let tool = kit::button(SharedString::from(format!("start-{}", kind.id())), format!("Start {}", kind.label()))
            .icon(kind)
            .blocked((!installed).then(|| format!("{} was not found. Check the installation in Settings → Code and reviews.", kind.label())))
            .probe(format!("projectStart-{}", kind.id()))
            .on_click(move |_, _, cx| {
                send(&store, CodeAction::SetCli(kind), cx);
                send(&store, CodeAction::OpenCli { session: id.clone(), plan_only: false }, cx);
            });
        buttons = buttons.child(if Some(kind) == c.cli.or_else(|| c.clis.iter().find(|cli| cli.path.is_some()).map(|cli| cli.kind)) {
            tool.primary()
        } else { tool.raised() });
    }
    let shell = kit::button("code-open-shell", "New terminal").icon(icons::CODE).tip(kit::Tip::new("Open your shell in this folder")).probe("codeOpenShell")
        .on_click(view.act(code(CodeAction::OpenShell(session.to_owned()))));
    let folder = c.folder(session).map(|f| f.path().display().to_string()).unwrap_or_default();
    div().flex_1().min_h_0().flex().flex_col().items_center().justify_center().gap(px(16.))
        .child(kit::empty_state(icons::CODE, "Work in this folder", if c.folder(session).is_some_and(|f| f.isolated.is_some()) { "Commit changes in this isolated workspace, then review and merge into the parent branch." } else { "Changes go directly into the local folder. No ticket or new branch is created." })
            .child(kit::small(folder).cut().max_w_full()).child(buttons.child(shell)))
        .children(setup::missing(view, c, None))
}

fn nothing_open(view: &WorkspaceView, state: &AppState, session: &CodeSession) -> Div {
    let c = &state.workbench.code;
    let there = |kind: &CliKind| c.clis.iter().any(|c| c.kind == *kind && c.path.is_some());
    let author = session.author_cli.as_deref().and_then(|names| names.split(',').next()).and_then(CliKind::named);
    let saved = state.workbench.settings.code_cli.as_deref().and_then(CliKind::named);
    // The button names its tool, so another one than the wanted one is no surprise.
    let tool = c.cli.or(author).or(saved).filter(there).or_else(|| CliKind::ALL.into_iter().find(there)).map(|kind| {
        let (store, id) = (view.store.clone(), session.id.clone());
        kit::button("code-open-cli", format!("Start {}", kind.label())).icon(kind).probe("codeOpenCli").on_click(move |_, _, cx| {
            // The tool that the button names, also when another one was used last.
            send(&store, CodeAction::SetCli(kind), cx);
            send(&store, CodeAction::OpenCli { session: id.clone(), plan_only: false }, cx);
        })
    });
    let shell = kit::button("code-open-shell", "New terminal").primary().probe("codeOpenShell").on_click(view.act(code(CodeAction::OpenShell(session.id.clone()))));
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(kit::empty_state(icons::CODE, "No terminal is open", "The session is still open, with its folders and branches.").child(div().flex().gap(px(8.)).child(shell).children(tool)))
        .children(setup::missing(view, c, None))
}

/// Under a terminal whose shell is gone.
fn ended(view: &WorkspaceView, tab: &Tab) -> kit::Banner {
    let text = match tab.exit {
        None if tab.started_at == 0 => format!("{} tab restored. Start a fresh process in this folder to continue.", tab.name),
        Some(exit) if !exit.killed && exit.code != 0 => format!("This terminal ended with the code {}.", exit.code),
        _ => "This terminal has ended.".to_string(),
    };
    let close = kit::button("code-ended-close", "Close").raised().probe("codeEndedClose").on_click(view.act(code(CodeAction::CloseTab { id: tab.id.clone(), confirmed: true })));
    let again = kit::button("code-restart", if tab.started_at == 0 { "Reopen" } else { "Start again" })
        .raised()
        .probe("codeRestart")
        .on_click(view.act(code(CodeAction::RestartTab(tab.id.clone()))));
    let banner = kit::banner(Tone::Plain, text).action(close).action(again);
    if matches!(tab.kind, TabKind::Cli(_)) {
        banner.action(kit::button("code-resume-chat", "Resume chat").primary().probe("codeResumeChat")
            .on_click(view.act(code(CodeAction::ResumeChat(tab.id.clone())))))
    } else {
        banner
    }
}

#[cfg(test)]
mod tests {
    use super::short;
    use core::prelude::v1::test;

    #[test]
    fn cli_labels_follow_the_ticket_or_local_rename_even_after_an_osc_title_change() {
        use super::{CliKind, TabKind, tab_label};
        let mut state = crate::shots::shot("S41").0;
        let mut tab = state.workbench.code.tabs[0].clone();
        let ticket = state.workbench.session_ticket(state.workbench.code.current().unwrap()).unwrap().clone();
        let label = format!("#{} {}", ticket.number, ticket.title);
        tab.title = "Read and follow TICKET.md".into();
        for cli in [CliKind::Codex, CliKind::Claude] {
            tab.kind = TabKind::Cli(cli);
            assert_eq!(tab_label(&state, &tab), label);
            std::sync::Arc::make_mut(&mut state.workbench.code.sessions)[0].display_name = Some("QA".into());
            assert_eq!(tab_label(&state, &tab), format!("#{} QA", ticket.number));
            std::sync::Arc::make_mut(&mut state.workbench.code.sessions)[0].display_name = None;
        }
        tab.kind = TabKind::Shell;
        assert_eq!(tab_label(&state, &tab), tab.title);
    }

    #[test]
    fn a_tab_shows_the_program_and_not_its_folder() {
        assert_eq!(short(r#"C:\Windows\System32\cmd.exe - "C:\Tools\py\python.exe" build.py"#), "python.exe build.py");
        assert_eq!(short(r"C:\Windows\system32\cmd.exe - npm test"), "npm test");
        assert_eq!(short("Claude Code"), "Claude Code");
        assert_eq!(short("fix - the retry"), "fix - the retry");
        assert_eq!(short(""), "");
    }
}
