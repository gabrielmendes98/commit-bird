//! The questions before something ends: a terminal, a session, the app.
use commit_bird_platform::git::{TreeCheck, TreeState};
use gpui_kit::*;

use super::page::code;
use crate::controller::Store;
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::code::{CloseQuestion, CodeAction, close_running_text, close_tab_text, quit_lines};

/// So many ignored files of a folder are named; the rest is counted.
const IGNORED_SHOWN: usize = 8;

/// Called in every frame of every page: quitting asks wherever the person is.
pub fn questions(view: &mut WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    super::changes::file_dialog(view, state, window, cx);
    let c = &state.workbench.code;
    if let Some(tab) = c.close_tab.as_deref().and_then(|id| c.tab(id)).filter(|_| !state.focus_active()) {
        let (store, id, text) = (view.store.clone(), tab.id.clone(), close_tab_text(tab));
        kit::dialog_when(true, "code-close-tab", window, cx, move |_, _| {
            let (close, id, keep) = (store.clone(), id.clone(), store.clone());
            let button = kit::button("code-close-tab", "Close terminal").danger().probe("codeCloseTabNow");
            kit::dialog("Close this terminal?")
                .sentence(text.clone())
                .cancel("Keep open")
                .action(button.on_click(move |_, _, cx| Store::dispatch(&close, code(CodeAction::CloseTab { id: id.clone(), confirmed: true }), cx)))
                .on_close(move |_, cx| Store::dispatch(&keep, code(CodeAction::DismissClose), cx))
        });
    }
    if let Some((session, kind)) = c.pair_ask.clone().filter(|_| !state.focus_active()) {
        let store = view.store.clone();
        kit::dialog_when(true, "code-pair", window, cx, move |_, _| {
            let press = |action: CodeAction| {
                let store = store.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| Store::dispatch(&store, code(action.clone()), cx)
            };
            let (name, keep) = (kind.label(), store.clone());
            let copy = kit::button("code-pair-copy", "Copy message").raised().probe("pairCopy").on_click(press(CodeAction::PairCopy(session.clone())));
            let close = kit::button("code-pair-close", "Close it and send").primary().probe("pairClose").on_click(press(CodeAction::PairSend { session: session.clone(), close: true }));
            kit::dialog(format!("{name} is still open"))
                .sentence(format!("The app can close it and start a new {name} with the findings. That ends what it is doing now, and the new one does not know this conversation."))
                .body(div().flex().flex_col().gap(px(12.)).child(kit::help(format!("Or copy the message and paste it into {name} yourself, when it waits for you. The app never types into an open terminal: a question there could take the text for an answer."))).child(div().flex().child(copy)))
                .action(close)
                .on_close(move |_, cx| Store::dispatch(&keep, code(CodeAction::DismissClose), cx))
        });
    }
    if let Some(question) = c.close.clone().filter(|_| !state.focus_active()) {
        let store = view.store.clone();
        let label = c.session(&question.session)
            .and_then(|s| state.workbench.session_ticket(s).map(|ticket| s.label(ticket)));
        kit::dialog_when(true, "code-close-session", window, cx, move |_, _| close_session(&store, label.as_deref(), &question));
    }
    quit_question(view, state, window, cx);
}

/// Also reachable when permissions are missing and other dialogs are hidden.
pub(crate) fn quit_question(view: &WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    if let Some(count) = state.workbench.code.quit {
        let (store, lines) = (view.store.clone(), quit_lines(count, state.session_open()));
        kit::dialog_when(true, "code-quit", window, cx, move |_, _| {
            let (quit, keep) = (store.clone(), store.clone());
            let background = store.clone();
            let resume = kit::button("code-keep-terminals", "Keep terminals running").primary().probe("codeKeepRunning")
                .on_click(move |_, _, cx| Store::dispatch(&background, code(CodeAction::QuitKeepingTerminals), cx));
            let button = kit::button("code-quit", "Stop and quit").danger().probe("codeQuitNow").on_click(move |_, _, cx| Store::dispatch(&quit, code(CodeAction::AnswerQuit(true)), cx));
            let rest = div().flex().flex_col().gap(px(8.)).children(lines.iter().skip(1).map(|line| kit::help(line.clone())));
            let rest = rest.child(button);
            kit::dialog("Quit Commit Bird?")
                .sentence(lines.first().cloned().unwrap_or_default())
                .body(rest)
                .cancel("Cancel")
                .action(resume)
                .on_close(move |_, cx| Store::dispatch(&keep, code(CodeAction::AnswerQuit(false)), cx))
        });
    }
}

fn close_session(store: &Entity<Store>, label: Option<&str>, question: &CloseQuestion) -> kit::Dialog {
    let (keep, agree, id) = (store.clone(), store.clone(), question.session.clone());
    let sentence = if question.checking {
        "Looking at the folders…"
    } else if question.closing {
        "The folders are being removed…"
    } else if question.can_close() {
        "The board ticket and Git branches stay. Review the session folders below."
    } else {
        "No folder can be removed yet."
    };
    let why = (!question.can_close()).then_some(sentence);
    let close = kit::button("code-close-session", "Delete session").danger().blocked(why).probe("codeCloseSessionNow");
    let running = close_running_text(question).map(|text| kit::banner(Tone::Warn, text));
    let trees = div().flex().flex_col().gap(px(16.)).children(running).children(question.trees.iter().map(folder));
    kit::dialog(label.map_or_else(|| "Delete this session?".into(), |name| format!("Delete session “{name}”?")))
        .sentence(sentence)
        .body(trees)
        .width(600.)
        .cancel("Keep open")
        .action(close.on_click(move |_, _, cx| Store::dispatch(&agree, code(CodeAction::CloseSession(id.clone())), cx)))
        .on_close(move |_, cx| Store::dispatch(&keep, code(CodeAction::DismissClose), cx))
}

/// What happens with one folder, and what would be lost with it.
fn folder(tree: &TreeCheck) -> Div {
    let none: &[String] = &[];
    let (tag, text, ignored) = match &tree.state {
        TreeState::Gone => (kit::tag("Gone", Tone::Plain), "The folder was deleted already.".to_string(), none),
        TreeState::Removable { ignored } if ignored.is_empty() => (kit::icon_tag(icons::DELETE, "Removed", Tone::Info), "Everything in it is committed and pushed, or nothing was done.".into(), none),
        TreeState::Removable { ignored } => (kit::icon_tag(icons::DELETE, "Removed", Tone::Warn), "Git ignores these files. They are deleted with the folder:".into(), ignored.as_slice()),
        TreeState::Stays { reason } => (kit::icon_tag(icons::LOCK, "Stays", Tone::Plain), reason.clone(), none),
    };
    let more = ignored.len().saturating_sub(IGNORED_SHOWN);
    let files = ignored.iter().take(IGNORED_SHOWN).cloned().chain((more > 0).then(|| format!("and {more} more")));
    let list = div().p(px(12.)).rounded(t::RADIUS_8).bg(t::chrome()).border_1().border_color(t::border()).type_code().text_color(t::text());
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().flex().items_center().gap(px(8.)).child(div().cut().type_heading().text_color(t::text()).child(tree.name.clone())).child(tag))
        .child(kit::small(tree.path.to_string_lossy().into_owned()))
        .child(kit::help(text))
        .children((!ignored.is_empty()).then(|| list.mt(px(4.)).children(files.map(|file| div().cut().child(file)))))
}
