//! The session of a ticket: its terminals as tabs, the one that is open, and what can be done
//! with the session.
use std::collections::HashMap;

use copilot_core::workbench::sessions::CodeSession;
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
use crate::workbench::code::{CliKind, CodeAction, CodeState, Tab, TabKind, TicketMove};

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
        let id = code.active.clone()?;
        let Some(session) = store.read(cx).terminal(&id) else { return super::bench::sample(&id, cx) };
        let known = self.views.get(&id).is_some_and(|(view, _)| std::sync::Arc::ptr_eq(view.read(cx).session(), &session));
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
        if !known || self.shown.as_ref() != Some(&id) {
            // After this picture: a focus that moves while one is made is not told to the view.
            let focus = view.read(cx).focus_handle();
            window.defer(cx, move |window, cx| {
                if !kit::dialog_is_open(cx) {
                    window.focus(&focus, cx);
                }
            });
            if let Some(at) = code.tab(&id).and_then(|tab| code.tabs_of(&tab.session).iter().position(|t| t.id == id)) {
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
    let body = match (active, terminal) {
        _ if tabs.is_empty() => match session {
            Some(ticket) => nothing_open(view, state, ticket),
            None => project_launcher(view, c, id),
        }.into_any_element(),
        (Some(_), Some(terminal)) => surface().relative().p(px(8.)).child(super::slot(terminal.into(), cx)).child(probe("codeTerminal")).into_any_element(),
        (tab, _) => surface().children(tab.filter(|t| t.starting || t.running).map(|t| super::terminal::waiting(&t.name))).into_any_element(),
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(8.))
        .children(session.and_then(|s| moved(view, c, &s.ticket_id)))
        .children(session.and_then(|s| super::pair::bar(view, state, s)))
        .when(!tabs.is_empty(), |d| d.child(strip(view, c, id, &tabs)))
        .child(body)
        .children(active.filter(|t| !t.running && !t.starting).map(|t| ended(view, t)))
}

/// What a terminal lies on.
fn surface() -> Div {
    div().flex_1().min_h_0().overflow_hidden().rounded(t::RADIUS_8).bg(t::chrome()).border_1().border_color(t::border())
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

fn strip(view: &WorkspaceView, c: &CodeState, session: &str, tabs: &[&Tab]) -> Div {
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
        kit::tab(SharedString::from(format!("terminal-{}", tab.id)), short(&tab.title))
            .icon(match tab.kind { TabKind::Cli(kind) => icons::Mark::from(kind), TabKind::Shell => icons::CODE.into() })
            .status(status)
            .selected(c.active.as_ref() == Some(&tab.id))
            .unread(tab.bell)
            .tip(Tip::new(tab.title.clone()).line(says))
            .probe(format!("codeTab{}", n + 1))
            .on_press(move |_, cx| send(&open.0, CodeAction::SelectTab(open.1.clone()), cx))
            .on_close("Close terminal", move |_, cx| send(&close.0, CodeAction::CloseTab { id: close.1.clone(), confirmed: false }, cx))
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
        let mut rows: Vec<MenuEntry> = vec![menu_row("New terminal").icon(icons::CODE).hint("Ctrl+Shift+T").probe("menuNewTerminal").on_pick(act(CodeAction::OpenShell(id.clone()))).into()];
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
    let (store, id) = (view.store.clone(), session.id.clone());
    move |_, _| {
        let act = |action: CodeAction| {
            let store = store.clone();
            move |_: &mut Window, cx: &mut App| send(&store, action.clone(), cx)
        };
        vec![
            menu_row("Copy folder").icon(icons::COPY).probe("menuCopyFolder").on_pick(act(CodeAction::CopySessionPath(id.clone()))).into(),
            menu_separator(),
            menu_row("Close session").icon(icons::DELETE).danger().probe("menuCloseSession").on_pick(act(CodeAction::AskClose(id.clone()))).into(),
        ]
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
    let folder = c.folder(session).map(|f| f.folder.display().to_string()).unwrap_or_default();
    div().flex_1().min_h_0().flex().flex_col().items_center().justify_center().gap(px(16.))
        .child(kit::empty_state(icons::CODE, "Work in this folder", "Changes go directly into the local folder. No ticket or new branch is created.")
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
        Some(exit) if !exit.killed && exit.code != 0 => format!("This terminal ended with the code {}.", exit.code),
        _ => "This terminal has ended.".to_string(),
    };
    let close = kit::button("code-ended-close", "Close").raised().probe("codeEndedClose").on_click(view.act(code(CodeAction::CloseTab { id: tab.id.clone(), confirmed: true })));
    let again = kit::button("code-restart", "Start again").raised().probe("codeRestart").on_click(view.act(code(CodeAction::RestartTab(tab.id.clone()))));
    kit::banner(Tone::Plain, text).action(close).action(again)
}

#[cfg(test)]
mod tests {
    use super::short;
    use core::prelude::v1::test;

    #[test]
    fn a_tab_shows_the_program_and_not_its_folder() {
        assert_eq!(short(r#"C:\Windows\System32\cmd.exe - "C:\Tools\py\python.exe" build.py"#), "python.exe build.py");
        assert_eq!(short(r"C:\Windows\system32\cmd.exe - npm test"), "npm test");
        assert_eq!(short("Claude Code"), "Claude Code");
        assert_eq!(short("fix - the retry"), "fix - the retry");
        assert_eq!(short(""), "");
    }
}
