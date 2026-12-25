//! Auto-review: the other CLI reads the changes and says what it found. A verdict moves nothing and
//! posts nothing. Posting goes through a dialog with the exact text, as a comment.
use commit_bird_core::workbench::reviews::{Finding, Review, Severity, Verdict, cli_label};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::open::{Subject, plain};
use super::{Opened, Part, PullsView, act, age, plural, send};
use crate::controller::{Action, Store};
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::code::tool_mark;
use crate::workbench::pulls::{PullSpot, PullWork};
use crate::workbench::code::CodeAction;
use crate::workbench::{PullAction, PullsState, WorkbenchAction, WorkbenchState, now_ms, one_line};

/// Who reviews this ticket, or why nobody can.
fn reviewer(s: &PullsState, about: &Subject) -> Result<&'static str, String> {
    match s.reviewer.get(&about.ticket) {
        Some(Ok(cli)) => Ok(cli),
        Some(Err(reason)) => Err(reason.clone()),
        None if about.ticket.is_empty() => Err("The ticket of this pull request is not on this PC.".into()),
        None => Err("Looking for Claude Code and Codex.".into()),
    }
}

/// "Review with Codex": starts it and shows where the answer will be. While it runs, the way to
/// stop it.
pub(super) fn button(view: &Entity<PullsView>, store: &Entity<Store>, s: &PullsState, about: &Subject) -> kit::Button {
    if let Some(run) = s.review_run.as_ref().filter(|run| run.ticket == about.ticket) {
        return kit::button("review-cancel", "Cancel review").working(run.cancelling).probe("reviewCancel").on_click(act(store, PullAction::CancelReview));
    }
    start(view, store, s, about, "review-start").probe("reviewStart")
}

fn start(view: &Entity<PullsView>, store: &Entity<Store>, s: &PullsState, about: &Subject, id: &'static str) -> kit::Button {
    let who = reviewer(s, about);
    let again = s.reviews.iter().any(|r| r.ticket_id == about.ticket);
    let label = match &who {
        Ok(cli) if again => format!("Review again with {}", cli_label(cli)),
        Ok(cli) => format!("Review with {}", cli_label(cli)),
        Err(_) => "Auto-review".to_string(),
    };
    let busy = s.review_run.is_some() || s.work.contains(&PullWork::Review);
    let mark = tool_mark(who.as_ref().ok().copied());
    let blocked = who.err().or_else(|| busy.then(|| "Another review runs. Wait for it, or cancel it.".to_string()));
    let (view, store, ticket) = (view.clone(), store.clone(), about.ticket.clone());
    kit::button(id, label).icon(mark).blocked(blocked).on_click(move |_, _, cx| {
        view.update(cx, |p, cx| {
            p.part = Part::Review;
            cx.notify();
        });
        send(&store, PullAction::StartReview(ticket.clone()), cx);
    })
}

/// What the reviews of the ticket say, the newest first, under the one that runs.
pub(super) fn body(view: &Entity<PullsView>, store: &Entity<Store>, w: &WorkbenchState, about: &Subject) -> Div {
    let s = &w.pulls;
    let reviews: Vec<&Review> = s.reviews.iter().filter(|r| r.ticket_id == about.ticket).collect();
    let run = s.review_run.as_ref().filter(|run| run.ticket == about.ticket);
    let post = s.errors.get(&PullSpot::Post).filter(|_| s.post.is_none()).map(|text| kit::banner(Tone::Bad, text.clone()));
    let body = div().flex().flex_col().gap(px(16.)).children(post);
    if reviews.is_empty() && run.is_none() {
        let sentence = match reviewer(s, about) {
            Ok(cli) => format!("{} reads the changes in a folder of its own and says what it finds. It changes nothing, and nothing is posted before you say so.", cli_label(cli)),
            Err(reason) => reason,
        };
        return body.child(kit::empty_state(icons::AGENT, "Not reviewed yet", sentence).child(start(view, store, s, about, "review-first").primary().probe("reviewFirst")));
    }
    let running = run.map(|run| {
        let seconds = now_ms().saturating_sub(run.started_at) / 1000;
        let words = if run.cancelling { "Stopping the review".to_string() } else { format!("Reading the changes of ticket #{}", about.number) };
        let card = kit::barred(Tone::Info)
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(kit::spinner(20.))
                    .child(div().flex_1().min_w_0().type_heading().text_color(t::strong()).child(words))
                    .child(div().flex_none().type_label().text_color(t::help()).child(format!("{}:{:02}", seconds / 60, seconds % 60))),
            )
            .child(kit::help("It works in a folder of its own. You can keep working meanwhile."))
            .child(div().flex().child(kit::button("review-stop", "Cancel review").raised().working(run.cancelling).probe("reviewStop").on_click(act(store, PullAction::CancelReview))));
        message(("review-run", 0usize), run.reviewer).body(beside(card))
    });
    body.child(div().mx(px(-16.)).flex().flex_col().gap(px(20.)).children(running).children(reviews.into_iter().enumerate().map(|(n, review)| entry(view, store, w, about, n, review))))
}

fn message(id: impl Into<ElementId>, cli: &str) -> kit::Message {
    let name = cli_label(cli);
    kit::message(id, name).picture(kit::avatar(name, 40.).icon(tool_mark(Some(cli)))).tag("AI")
}

/// A card under the name of who says it.
fn beside(card: Div) -> Div {
    div().w_full().max_w(px(760.)).pt(px(6.)).child(card)
}

fn tone(verdict: Verdict) -> Tone {
    match verdict {
        Verdict::Ready => Tone::Good,
        Verdict::NeedsChanges => Tone::Bad,
        Verdict::Unsure => Tone::Warn,
    }
}

/// The findings in the order they are shown: the worst first, then by place.
fn in_order(findings: &[Finding]) -> Vec<&Finding> {
    let rank = |severity: Severity| match severity {
        Severity::High => 0,
        Severity::Medium => 1,
        Severity::Low => 2,
    };
    let mut all: Vec<&Finding> = findings.iter().collect();
    all.sort_by(|a, b| (rank(a.severity), &a.repository, &a.path, a.line).cmp(&(rank(b.severity), &b.repository, &b.path, b.line)));
    all
}

/// One review that is kept: the verdict in words and colour, the findings, and what can be done.
fn entry(view: &Entity<PullsView>, store: &Entity<Store>, w: &WorkbenchState, about: &Subject, n: usize, review: &Review) -> kit::Message {
    let s = &w.pulls;
    let stale = s.stale.contains(&review.id);
    let posted = about.pull.as_ref().filter(|pull| review.posted.iter().any(|(to, at)| to.eq_ignore_ascii_case(&pull.repository) && *at == pull.number));
    let several = review.heads.len() > 1;
    let findings = in_order(&review.findings);
    let verdict = tone(review.verdict);
    let top = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(kit::icon(verdict.icon(), 20.).flex_none().text_color(if stale { t::muted() } else { verdict.ink() }))
        .child(div().flex_1().cut().type_title().text_color(t::strong()).child(review.verdict.label()))
        .when(stale, |d| d.child(kit::icon_tag(icons::WARNING, "Out of date", Tone::Warn)))
        .children(posted.map(|pull| kit::icon_tag(icons::CHECK, format!("Posted to #{}", pull.number), Tone::Good)));
    let found = match findings.is_empty() {
        true => div().mt(px(12.)).child(kit::help("No findings.")),
        false => div()
            .mt(px(16.))
            .flex()
            .flex_col()
            .child(div().mb(px(4.)).type_small().text_color(t::muted()).child(plural(findings.len(), "finding", "findings")))
            .child(div().mx(px(-8.)).flex().flex_col().children(findings.into_iter().enumerate().map(|(i, finding)| found(view, store, w, about, (n, i), finding, several)))),
    };
    let card = kit::barred(if stale { Tone::Plain } else { verdict })
        .child(top)
        .when(stale, |d| d.child(div().mt(px(8.)).child(kit::help("The code changed after this review. What it says may not be true any more."))))
        .when(!review.summary.trim().is_empty(), |d| d.child(plain(&review.summary).mt(px(8.)).type_body().text_color(t::text())))
        .child(found)
        .child(actions(store, w, about, review, stale, posted.is_some()));
    message(("review", n), &review.reviewer).time(basis(review, several)).body(beside(card)).probe(format!("review{n}"))
}

/// When it was, which commit it is about, and who wrote that.
fn basis(review: &Review, several: bool) -> String {
    let short = |sha: &str| sha.get(..7).unwrap_or(sha).to_string();
    let commits: Vec<String> = review.heads.iter().map(|(name, sha)| if several { format!("{name} at {}", short(sha)) } else { short(sha) }).collect();
    let wrote = review.author.as_deref().map(|author| format!("code by {}", cli_label(author)));
    [Some(age(review.created_at)), Some(commits.join(", ")).filter(|text| !text.is_empty()), wrote].into_iter().flatten().collect::<Vec<_>>().join("  ·  ")
}

/// What can be done with it. Delete stands apart, at the other end.
fn actions(store: &Entity<Store>, w: &WorkbenchState, about: &Subject, review: &Review, stale: bool, posted: bool) -> Div {
    let s = &w.pulls;
    let post = about.pull.as_ref().filter(|_| review.heads.iter().any(|(name, _)| *name == about.name)).map(|_| {
        let why = match (posted, stale) {
            (true, _) => Some("This review is on the pull request already."),
            (_, true) => Some("The code changed after this review. Review it again before you post."),
            _ => s.post.is_some().then_some("The dialog is open."),
        };
        let open = PullAction::OpenPost { review: review.id.clone(), repository: about.name.clone() };
        kit::button(SharedString::from(format!("post-{}", review.id)), "Post review").primary().blocked(why).probe("reviewPost").on_click(act(store, open))
    });
    let (to, id) = (store.clone(), review.id.clone());
    let delete = kit::confirm("Delete this review? It leaves this PC. A comment that was posted stays on GitHub.", move |cx| send(&to, PullAction::DeleteReview(id.clone()), cx));
    // Where the change is made: the session of the ticket, or the plan of one.
    let code = w.tickets.iter().any(|ticket| ticket.id == about.ticket).then(|| {
        let (store, ticket) = (store.clone(), about.ticket.clone());
        kit::button(SharedString::from(format!("code-{}", review.id)), "Open in Code").raised().probe("reviewCode").on_click(move |_, _, cx| {
            Store::dispatch(&store, Action::Workbench(WorkbenchAction::Code(CodeAction::Choose(ticket.clone()))), cx)
        })
    });
    div()
        .mt(px(16.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .child(kit::small("This is the opinion of an AI tool, not an approval.").w_full().mb(px(4.)))
        .children(post)
        .children(code)
        .child(div().flex_1())
        .child(kit::button(SharedString::from(format!("delete-{}", review.id)), "Delete").quiet_danger().raised().probe("reviewDelete").on_click(delete))
}

/// How bad a finding is, in a column as wide as the longest word, so that the titles line up.
fn severity(severity: Severity) -> Div {
    let (sign, tone) = match severity {
        Severity::High => (icons::ERROR, Tone::Bad),
        Severity::Medium => (icons::WARNING, Tone::Warn),
        Severity::Low => (icons::INFO, Tone::Plain),
    };
    div().flex_none().w(px(68.)).child(kit::quiet_state(Some(sign), severity.label(), tone).font_weight(t::WEIGHT_TAG).text_color(tone.ink()))
}

/// A finding. A press shows its line, also when it is about another repository of the ticket.
fn found(view: &Entity<PullsView>, store: &Entity<Store>, w: &WorkbenchState, about: &Subject, id: (usize, usize), finding: &Finding, several: bool) -> kit::Post {
    let place = finding.line.map_or_else(|| finding.path.clone(), |line| format!("{}:{line}", finding.path));
    let place = if several { format!("{}  {place}", finding.repository) } else { place };
    let (view, store) = (view.clone(), store.clone());
    let (path, line) = (finding.path.clone(), finding.line);
    let elsewhere = (finding.repository != about.name).then(|| match w.pulls.list.iter().find(|row| row.ticket == about.ticket && row.name == finding.repository) {
        Some(row) => (Opened::Pull(row.pull.repository.clone(), row.pull.number), PullAction::Open { repository: row.pull.repository.clone(), number: row.pull.number }),
        None => (Opened::Changes(about.ticket.clone(), finding.repository.clone()), PullAction::OpenChanges { ticket: about.ticket.clone(), repository: finding.repository.clone() }),
    });
    kit::post(SharedString::from(format!("finding-{}-{}", id.0, id.1)))
        .flat()
        .probe(format!("finding{}-{}", id.0, id.1))
        .on_click(move |_, _, cx| {
            let (to, open) = elsewhere.clone().unzip();
            view.update(cx, |p, cx| {
                // Shown now, or as soon as those files were read.
                if let Some(to) = to.or_else(|| p.opened.clone()) {
                    p.jump = Some((to, path.clone(), line));
                }
                cx.notify();
            });
            if let Some(open) = open {
                send(&store, open, cx);
            }
        })
        .child(severity(finding.severity))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    // The place goes under the title when it does not fit beside it.
                    div()
                        .min_h(px(20.))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(8.))
                        .child(div().min_w_0().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(one_line(&finding.title)))
                        .child(kit::place(place).max_w_full()),
                )
                .when(!finding.detail.trim().is_empty(), |d| d.child(plain(&finding.detail).type_label().text_color(t::help()))),
        )
}

// ---------- the dialog ----------

/// "Post to the pull request": the exact text, who posts it, and the press that sends it.
pub(super) fn dialog(view: &Entity<PullsView>, state: &AppState, window: &mut Window, cx: &mut App) {
    let open = state.workbench.pulls.post.is_some() && !state.focus_active();
    let view = view.clone();
    kit::dialog_when(open, "pull-post", window, cx, move |_, cx| {
        let p = view.read(cx);
        let store = p.store.clone();
        let s = &store.read(cx).state.workbench.pulls;
        let Some(d) = s.post.as_ref() else { return kit::dialog("Post to the pull request") };
        let error = s.errors.get(&PullSpot::Post).cloned();
        let (number, place) = (d.pull.number, format!("posts to {} #{}", d.pull.repository, d.pull.number));
        let action = kit::button("post-confirm", "Post comment").primary().working(d.sending).probe("postConfirm").on_click(act(&store, PullAction::ConfirmPost));
        let who = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .type_label()
            .text_color(t::help())
            .child(kit::avatar(d.account.clone(), 24.).github())
            .child(div().flex_none().font_weight(t::WEIGHT_NAME).text_color(t::text()).child(d.account.clone()))
            .child(div().flex_1().cut().child(place));
        let text = kit::text_area(&p.post, 280.).label("Comment").help("Anyone with access to the repository can read this comment. Review the text before posting.").error(error).disabled(d.sending).in_dialog().probe("postText");
        let focus = p.post.read(cx).focus_handle(cx);
        kit::dialog(format!("Post to pull request #{number}"))
            .sentence("It is a comment for everyone who can see the pull request. It never approves it.")
            .body(div().flex().flex_col().gap(px(16.)).child(who).child(text))
            .width(640.)
            .focus_first(focus)
            .action(action)
            .on_close(move |_, cx| send(&store, PullAction::ClosePost, cx))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn the_worst_findings_come_first() {
        let finding = |severity, path: &str, line| Finding { repository: "api".into(), path: path.into(), line, severity, title: "t".into(), detail: String::new() };
        let all = [finding(Severity::Low, "a", None), finding(Severity::High, "b", Some(9)), finding(Severity::High, "b", Some(2)), finding(Severity::Medium, "a", Some(1))];
        assert_eq!(in_order(&all).iter().map(|f| (f.severity.label(), f.line)).collect::<Vec<_>>(), [("High", Some(2)), ("High", Some(9)), ("Medium", Some(1)), ("Low", None)]);
    }

    #[test]
    fn a_review_says_when_it_was_and_what_it_is_about() {
        let review = crate::shots::shot("S44").0.workbench.pulls.reviews[0].clone();
        let said = basis(&review, false);
        assert_eq!(said, format!("12 min ago  ·  {}  ·  code by Claude Code", &review.heads[0].1[..7]));
        assert!(basis(&review, true).contains(&format!("{} at ", review.heads[0].0)));
    }
}
