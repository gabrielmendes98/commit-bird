//! The parts of the Board that belong to shared tickets (GitHub Issues): the toolbar with
//! Refresh and Publish, the Publish panel, the marks on cards and the shared section of an
//! open ticket with its conflict panel. All texts that came from GitHub are plain text.
use copilot_core::workbench::{Ticket, WorkspaceKind};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::github::{self, BoardCheck};
use crate::model::AppState;
use crate::theme as t;
use crate::ui::board::{act, send};
use crate::ui::kit;
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::shared::{conflict_diffs, issue_url};
use crate::workbench::{WorkbenchAction, WorkbenchState, now_ms, one_line};

/// "just now", "5 min ago" for the toolbar.
pub fn ago(now: u64, then: u64) -> String {
    let seconds = now.saturating_sub(then) / 1000;
    match seconds {
        0..=9 => "just now".into(),
        10..=59 => format!("{seconds} s ago"),
        60..=3599 => format!("{} min ago", seconds / 60),
        _ => format!("{} h ago", seconds / 3600),
    }
}

/// The line on a card or in a ticket: where the ticket lives.
pub fn where_text(ticket: &Ticket) -> String {
    match ticket.remote.as_ref() {
        None => "Only on this PC".into(),
        Some(r) => match r.owner.as_deref() {
            Some(owner) => format!("Shared #{} · owner {}", r.number, one_line(owner)),
            None => format!("Shared #{} · no owner yet", r.number),
        },
    }
}

/// The small marks that follow the line: a conflict, a change to save, an issue that is gone.
pub fn state_marks(ticket: &Ticket) -> Vec<&'static str> {
    let mut marks = Vec::new();
    if let Some(r) = ticket.remote.as_ref() {
        if r.theirs.is_some() {
            marks.push("Conflict");
        } else if ticket.changed_here() {
            marks.push("Not saved to GitHub");
        }
        if r.gone {
            marks.push("Not visible on GitHub");
        }
    }
    marks
}

fn github_workspace(w: &WorkbenchState) -> bool {
    w.active().kind != WorkspaceKind::Personal
}

fn busy(state: &AppState) -> bool {
    state.focus_active() || state.workbench.github.work.is_some()
}

/// Refresh, the time of the last read, Publish for the selected drafts, and what is wrong.
pub fn toolbar(view: &WorkspaceView, state: &AppState) -> Option<Div> {
    let w = &state.workbench;
    if !github_workspace(w) {
        return None;
    }
    let store = &view.store;
    let shared = &w.shared;
    let last = w.projects.iter().filter_map(|p| p.board_repository.as_deref()).filter_map(|b| shared.last_read.get(&b.to_lowercase()).copied()).min();
    let line = match (w.github.work, last) {
        (Some(github::Work::Board), _) => "Reading GitHub…".to_string(),
        (Some(github::Work::Write), _) => "Writing to GitHub…".to_string(),
        (_, Some(at)) => format!("Last read {}", ago(now_ms(), at)),
        (_, None) => "Not read in this run".to_string(),
    };
    let selected = shared.selected.len();
    let publish_label = if selected == 0 { "Publish".to_string() } else { format!("Publish {selected} selected") };
    let ids: Vec<String> = shared.selected.iter().cloned().collect();
    let notes: Vec<String> = shared.notes.values().cloned().collect();
    Some(
        div()
            .mb(px(16.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(kit::secondary_button("board-refresh", "Refresh", None, busy(state), act(store, WorkbenchAction::RefreshBoard)).relative().child(probe("boardRefresh")))
                    .child(kit::secondary_button("board-publish", publish_label, None, busy(state) || selected == 0 || shared.publish.is_some(), act(store, WorkbenchAction::OpenPublish { ids })).relative().child(probe("boardPublish")))
                    .child(div().id("board-last-read").flex_1().min_w_0().truncate().text_size(px(12.)).text_color(t::muted()).child(line)),
            )
            .children(w.github.errors.get(&github::Spot::Board).map(|text| div().id("board-error").mt(px(8.)).text_size(px(12.)).line_height(relative(1.4)).text_color(t::danger_text()).child(text.clone())))
            .children(notes.into_iter().map(|text| div().mt(px(6.)).text_size(px(12.)).text_color(t::muted()).child(text)))
            .when(shared.hidden > 0, |d| {
                let store = store.clone();
                let text = if shared.hidden == 1 { "1 shared ticket is hidden because your account cannot see its board any more.".to_string() } else { format!("{} shared tickets are hidden because your account cannot see their board any more.", shared.hidden) };
                d.child(
                    div()
                        .id("board-hidden")
                        .mt(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(t::warning_text()).child(text))
                        .child(kit::danger_button(
                            "board-remove-hidden",
                            "Remove them here",
                            true,
                            false,
                            kit::confirm("Remove these tickets from this PC? The issues stay on GitHub.", move |cx| send(&store, WorkbenchAction::RemoveHidden, cx)),
                        )),
                )
            }),
    )
}

/// One tick box with its label.
pub(crate) fn tick(id: impl Into<ElementId>, on: bool, label: impl Into<SharedString>, click: kit::Click) -> Stateful<Div> {
    div().id(id).flex().items_center().gap(px(8.)).cursor_pointer().on_click(click).child(kit::checkbox_square(on, 14.)).child(div().text_size(px(12.)).child(label.into()))
}

/// The confirm panel of Publish: where, as whom, how many, whether it is private.
pub fn publish_panel(view: &WorkspaceView, state: &AppState) -> Option<Div> {
    let w = &state.workbench;
    let d = w.shared.publish.as_ref()?;
    let store = &view.store;
    let tickets: Vec<&Ticket> = d.ids.iter().filter_map(|id| w.tickets.iter().find(|t| &t.id == id)).collect();
    let count = tickets.len();
    let check_text = match &d.check {
        None => "Reading the repository…".to_string(),
        Some(BoardCheck::Private) => format!("{} is private. Only people with access to it can see these tickets.", d.repo),
        Some(BoardCheck::Public) => format!("{} is public. Everyone can see these tickets.", d.repo),
        Some(BoardCheck::NoAccess) => format!("Your account cannot see {}. Nothing can be published there.", d.repo),
    };
    let public = d.check == Some(BoardCheck::Public);
    let allowed = match &d.check {
        Some(BoardCheck::Private) => true,
        Some(BoardCheck::Public) => d.understood,
        _ => false,
    };
    let line = |label: &'static str, value: String| div().flex().gap(px(8.)).text_size(px(12.)).child(div().w(px(92.)).flex_none().text_color(t::muted()).child(label)).child(div().flex_1().min_w_0().child(value));
    Some(
        div()
            .mb(px(18.))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .border_1()
            .border_color(t::input_border())
            .rounded(px(12.))
            .bg(rgb(0x2d2a28))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(format!("Publish {count} {} to GitHub", if count == 1 { "ticket" } else { "tickets" })))
            .child(line("Destination", d.repo.clone()))
            .child(line("Account", d.account.clone()))
            .child(line("Project", d.project.clone()))
            .child(line("Tickets", count.to_string()))
            .child(div().id("publish-check").text_size(px(12.)).font_weight(FontWeight(550.)).text_color(if matches!(d.check, Some(BoardCheck::Private)) { t::badge_text() } else { t::warning_text() }).child(check_text))
            .child(kit::small_hint("What leaves this PC: title, description, acceptance, questions, the names of the repositories and the project. Never the transcript, the notes, the meeting title or a local path."))
            .children(tickets.iter().map(|ticket| {
                let on = d.excerpt.contains(&ticket.id);
                let id = ticket.id.clone();
                let row = div().flex().items_center().gap(px(12.)).child(div().flex_1().min_w_0().truncate().text_size(px(12.)).child(format!("#{}  {}", ticket.number, one_line(&ticket.title))));
                if ticket.excerpt.trim().is_empty() {
                    row
                } else {
                    row.child(tick(SharedString::from(format!("excerpt-{}", ticket.id)), on, "Include the meeting excerpt", act(store, WorkbenchAction::PublishToggleExcerpt(id))))
                }
            }))
            .when(public, |d2| d2.child(tick("publish-understood", d.understood, "I understand that everyone can see these tickets", act(store, WorkbenchAction::PublishUnderstood(!d.understood)))))
            .child(
                div()
                    .mt(px(6.))
                    .flex()
                    .gap(px(10.))
                    .child(kit::primary_button("publish-confirm", "Publish", None, !allowed || busy(state), act(store, WorkbenchAction::PublishConfirm)))
                    .child(kit::secondary_button("publish-cancel", "Cancel", None, false, act(store, WorkbenchAction::PublishCancel))),
            ),
    )
}

/// The shared part of an open ticket: where it is, its owner, what is not saved, the conflict.
pub fn ticket_section(view: &WorkspaceView, ticket: &Ticket, w: &WorkbenchState, busy_now: bool) -> Div {
    let store = &view.store;
    let Some(remote) = ticket.remote.as_ref() else {
        return kit::settings_card().mt(px(16.)).child(div().text_size(px(12.)).text_color(t::muted()).child("Only on this PC. Publish it from the Board to share it as an issue in the board repository of its project."));
    };
    let url = issue_url(&remote.repository, remote.number);
    let (id, number) = (ticket.id.clone(), ticket.number);
    let conflict = conflict_diffs(ticket);
    let taken_by = w.shared.assigned_to.get(&ticket.id).cloned();
    let stop = {
        let (store, id) = (store.clone(), id.clone());
        kit::confirm("Stop sharing this ticket on this PC? The issue stays on GitHub and is not read in again.", move |cx| send(&store, WorkbenchAction::StopSharing(id.clone()), cx))
    };
    let take = taken_by.as_ref().map(|login| {
        let (store, id) = (store.clone(), id.clone());
        let message = format!("Start ticket #{number} although {login} has it? Their assignment on GitHub will be replaced by yours.");
        kit::danger_button("ticket-take-over", "Take over", true, busy_now, kit::confirm(message, move |cx| send(&store, WorkbenchAction::TakeOver(id.clone()), cx)))
    });
    let mut section = kit::settings_card()
        .mt(px(16.))
        .child(div().text_size(px(13.)).font_weight(FontWeight(550.)).child("Shared on GitHub"))
        .child(div().id("shared-where").mt(px(6.)).text_size(px(12.)).text_color(t::secondary_text()).child(format!("{} · issue #{} · {}", remote.repository, remote.number, where_text(ticket).split(" · ").last().unwrap_or(""))))
        .child(div().mt(px(4.)).text_size(px(12.)).text_color(t::muted()).truncate().child(url));
    if remote.gone {
        section = section.child(div().id("shared-gone").mt(px(8.)).text_size(px(12.)).text_color(t::warning_text()).child("This issue is no longer visible on GitHub. Your copy stays here; nothing was deleted."));
    }
    if let Some(login) = &taken_by {
        section = section.child(div().id("shared-assigned").mt(px(8.)).text_size(px(12.)).text_color(t::danger_text()).child(format!("{} already has this ticket. Take over only if you agreed with them.", one_line(login))));
    }
    if ticket.changed_here() && remote.theirs.is_none() {
        section = section.child(div().id("shared-unsaved").mt(px(8.)).text_size(px(12.)).text_color(t::muted()).child("This version is not on GitHub yet."));
    }
    if remote.theirs.is_some() {
        section = section.child(
            div()
                .id("conflict-panel")
                .mt(px(12.))
                .p(px(12.))
                .border_1()
                .border_color(t::warning_border())
                .rounded(px(8.))
                .bg(t::warning_bg())
                .child(div().text_size(px(12.)).font_weight(FontWeight(550.)).text_color(t::warning_text()).child("Both this PC and GitHub changed this ticket. Choose which version to keep."))
                .children(conflict.iter().map(|d| {
                    div()
                        .mt(px(8.))
                        .child(div().text_size(px(11.)).text_color(t::muted()).child(d.field))
                        .child(div().text_size(px(12.)).line_height(relative(1.4)).child(format!("Yours: {}", short(&d.mine))))
                        .child(div().text_size(px(12.)).line_height(relative(1.4)).child(format!("Theirs: {}", short(&d.theirs))))
                }))
                .child(
                    div()
                        .mt(px(10.))
                        .flex()
                        .gap(px(8.))
                        .child(kit::secondary_button("conflict-keep", "Keep mine", None, false, act(store, WorkbenchAction::ResolveConflict { id: id.clone(), take_theirs: false })))
                        .child(kit::secondary_button("conflict-theirs", "Take theirs", None, false, act(store, WorkbenchAction::ResolveConflict { id: id.clone(), take_theirs: true }))),
                ),
        );
    }
    let save = ticket.changed_here() && remote.theirs.is_none();
    section.child(
        div()
            .mt(px(12.))
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(kit::primary_button("shared-save", "Save to GitHub", None, !save || busy_now, act(store, WorkbenchAction::SaveShared(id.clone()))))
            .child(kit::secondary_button("shared-copy", "Open on GitHub", None, false, act(store, WorkbenchAction::CopyIssueLink(id.clone()))))
            .children(take)
            .child(kit::secondary_button("shared-stop", "Stop sharing", None, false, stop)),
    )
}

/// A field value cut for the conflict panel.
fn short(text: &str) -> String {
    let one = one_line(text);
    if one.is_empty() {
        return "(empty)".into();
    }
    if one.chars().count() > 160 { format!("{}…", one.chars().take(159).collect::<String>()) } else { one }
}
