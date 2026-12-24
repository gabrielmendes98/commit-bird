//! The bar of pair programming over the terminals of a session: what the other CLI says about the
//! committed work, and the one press that comes next. Not there while it is off in Settings.
use commit_bird_core::workbench::reviews::cli_label;
use commit_bird_core::workbench::sessions::{CodeSession, PAIR_ROUNDS};
use gpui_kit::*;

use super::page::code;
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::ui::kit::{self, Tone};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::code::pair::{Pair, PairStep, pair_of};
use crate::workbench::code::{CliKind, CodeAction};
use crate::workbench::pulls::PullWork;
use crate::workbench::{PullAction, WorkbenchAction};

fn pull(action: PullAction) -> Action {
    Action::Workbench(WorkbenchAction::Pull(action))
}

fn count(n: usize, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

/// What a review does not read, as a sentence of its own.
fn left_out(pair: &Pair) -> String {
    let open = match pair.open_files {
        0 => String::new(),
        1 => " 1 file is not committed yet, so it is left out.".into(),
        n => format!(" {n} files are not committed yet, so they are left out."),
    };
    let unpushed = if pair.unpushed { " The pull request does not have the newest commits. Push them first: the review reads it there." } else { "" };
    format!("{open}{unpushed}")
}

/// The line in semibold, and the words under it.
pub(crate) fn words(pair: &Pair) -> (String, String) {
    let reviewer = match &pair.reviewer {
        Some(Ok(id)) => cli_label(id),
        _ => "The other tool",
    };
    let author = pair.author.map_or("the author", CliKind::label);
    let found = if pair.findings == 0 { "It says what is missing.".to_string() } else { format!("{}.", count(pair.findings, "finding", "findings")) };
    let round = |n: usize| format!("Round {n} of {PAIR_ROUNDS}.");
    match &pair.step {
        _ if pair.error.is_some() => ("The review did not come".into(), pair.error.clone().unwrap_or_default()),
        PairStep::Ask { .. } if matches!(pair.reviewer, Some(Err(_))) => ("Nobody can review this yet".into(), pair.reviewer.clone().and_then(Result::err).unwrap_or_default()),
        PairStep::Ask { again: false } => ("Pair programming".into(), format!("{reviewer} can review what is committed here. It changes nothing.{}", left_out(pair))),
        PairStep::Ask { again: true } => ("The code changed since the last review".into(), format!("{reviewer} can read it again.{}", left_out(pair))),
        PairStep::Reading { cancelling: true } => ("Stopping the review".into(), String::new()),
        PairStep::Reading { .. } => (format!("{reviewer} is reading the changes"), "You can keep working meanwhile.".into()),
        PairStep::Found => (format!("{reviewer}: {}", pair.verdict.map_or("", |v| v.label())), format!("{found} {}", round(pair.sent + 1))),
        PairStep::Sent => (format!("{author} has the findings"), format!("When the fix is committed, ask for the next review. {}{}", round(pair.sent.max(1)), left_out(pair))),
        PairStep::Ready => (format!("{reviewer}: Looks ready"), format!("No findings.{}", left_out(pair))),
        PairStep::Enough => (format!("{PAIR_ROUNDS} rounds are done"), format!("{reviewer} still has something: {found} Read it and decide.")),
    }
}

pub(super) fn bar(view: &WorkspaceView, state: &AppState, session: &CodeSession) -> Option<kit::Banner> {
    let w = &state.workbench;
    let pair = pair_of(w, session)?;
    let (title, text) = words(&pair);
    let tone = match pair.step {
        _ if pair.error.is_some() => Tone::Bad,
        PairStep::Ready => Tone::Good,
        PairStep::Found | PairStep::Enough => Tone::Warn,
        _ => Tone::Info,
    };
    let (ticket, id) = (session.ticket_id.clone(), session.id.clone());
    let busy = w.pulls.review_run.is_some() || w.pulls.work.contains(&PullWork::Review);
    let review = |label: String| {
        let blocked = pair.reviewer.clone().and_then(Result::err).or_else(|| busy.then(|| "Another review runs. Wait for it, or cancel it.".to_string()));
        let mark = super::tool_mark(pair.reviewer.as_ref().and_then(|result| result.as_ref().ok().copied()));
        kit::button("pair-review", label).icon(mark).blocked(blocked).probe("pairReview").on_click(view.act(pull(PullAction::StartReview(ticket.clone()))))
    };
    let read = || {
        let (store, ticket) = (view.store.clone(), ticket.clone());
        kit::button("pair-read", "Read").raised().probe("pairRead").on_click(move |_, _, cx| {
            Store::dispatch(&store, pull(PullAction::ReadReview(ticket.clone())), cx);
            Store::dispatch(&store, Action::OpenPage(Page::Pulls), cx);
        })
    };
    let send = |label: String| {
        let blocked = pair.author.is_none().then(|| "The review does not say which tool wrote this code.".to_string());
        let mark = super::tool_mark(pair.author.map(CliKind::id));
        kit::button("pair-send", label).icon(mark).blocked(blocked).probe("pairSend").on_click(view.act(code(CodeAction::PairSend { session: id.clone(), close: false })))
    };
    let by = match &pair.reviewer {
        Some(Ok(id)) => format!(" with {}", cli_label(id)),
        _ => String::new(),
    };
    let banner = kit::banner(tone, text).title(title);
    Some(match &pair.step {
        PairStep::Reading { cancelling } => banner.action(kit::button("pair-cancel", "Cancel review").raised().working(*cancelling).probe("pairCancel").on_click(view.act(pull(PullAction::CancelReview)))),
        _ if pair.error.is_some() => banner.action(review("Try again".into()).raised()),
        PairStep::Ask { again } => banner.action(review(format!("Review{}{by}", if *again { " again" } else { "" })).primary()),
        PairStep::Found => banner.action(read()).action(send(format!("Send to {}", pair.author.map_or("the author", CliKind::label))).primary()),
        PairStep::Sent => banner.action(send("Send again".into()).raised()).action(review("Review again".into()).primary()),
        PairStep::Ready => banner.action(read()),
        PairStep::Enough => banner.action(read()).action(kit::button("pair-go-on", "Go on").primary().probe("pairGoOn").on_click(view.act(code(CodeAction::PairGoOn(id.clone()))))),
    })
}
