//! The parts of the Board that belong to shared tickets (GitHub Issues): the toolbar with
//! Refresh and Publish, the Publish panel, the marks on cards and the shared section of an
//! open ticket with its conflict panel. All texts that came from GitHub are plain text.
use copilot_core::workbench::{Ticket, WorkspaceKind};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::github::{self, BoardCheck};
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::board::{act, send};
use crate::ui::kit::{self, Tone, icons};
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
    let reading = w.github.work == Some(github::Work::Board);
    let line = match (w.github.work, last) {
        (Some(github::Work::Board), _) => "Reading GitHub".to_string(),
        (Some(github::Work::Write), _) => "Writing to GitHub".to_string(),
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
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(kit::button("board-refresh", "Refresh").icon(icons::REFRESH).working(reading).disabled(busy(state)).probe("boardRefresh").on_click(act(store, WorkbenchAction::RefreshBoard)))
                    .child(kit::button("board-publish", publish_label).icon(icons::PUBLISH).disabled(busy(state) || selected == 0 || shared.publish.is_some()).probe("boardPublish").on_click(act(store, WorkbenchAction::OpenPublish { ids })))
                    .child(kit::help(line).flex_1().min_w_0().cut()),
            )
            .children(w.github.errors.get(&github::Spot::Board).map(|text| kit::banner(Tone::Bad, text.clone())))
            .children(notes.into_iter().map(kit::help))
            .when(shared.hidden > 0, |d| {
                let store = store.clone();
                let text = if shared.hidden == 1 { "1 shared ticket is hidden because your account cannot see its board any more.".to_string() } else { format!("{} shared tickets are hidden because your account cannot see their board any more.", shared.hidden) };
                let remove = kit::confirm("Remove these tickets from this PC? The issues stay on GitHub.", move |cx| send(&store, WorkbenchAction::RemoveHidden, cx));
                d.child(kit::banner(Tone::Warn, text).action(kit::button("board-remove-hidden", "Remove them here").danger().on_click(remove)))
            }),
    )
}

/// The confirm panel of Publish: where, as whom, how many, whether it is private.
pub fn publish_panel(view: &WorkspaceView, state: &AppState) -> Option<Div> {
    let w = &state.workbench;
    let d = w.shared.publish.as_ref()?;
    let store = &view.store;
    let tickets: Vec<&Ticket> = d.ids.iter().filter_map(|id| w.tickets.iter().find(|t| &t.id == id)).collect();
    let count = tickets.len();
    let check_text = match &d.check {
        None => "Reading the repository".to_string(),
        Some(BoardCheck::Private) => format!("{} is private. Only people with access to it can see these tickets.", d.repo),
        Some(BoardCheck::Public) => format!("{} is public. Everyone can see these tickets.", d.repo),
        Some(BoardCheck::NoAccess) => format!("Your account cannot see {}. Nothing can be published there.", d.repo),
    };
    let tone = match d.check {
        None => Tone::Plain,
        Some(BoardCheck::Private) => Tone::Good,
        Some(BoardCheck::Public) => Tone::Warn,
        Some(BoardCheck::NoAccess) => Tone::Bad,
    };
    let public = d.check == Some(BoardCheck::Public);
    let allowed = match &d.check {
        Some(BoardCheck::Private) => true,
        Some(BoardCheck::Public) => d.understood,
        _ => false,
    };
    let line = |label: &'static str, value: String| div().flex().gap(px(8.)).type_label().child(div().w(px(96.)).flex_none().text_color(t::muted()).child(label)).child(div().flex_1().min_w_0().text_color(t::text()).child(value));
    Some(
        kit::card()
            .mb(px(16.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .border_color(t::border())
            .child(kit::section_title(format!("Publish {count} {} to GitHub", if count == 1 { "ticket" } else { "tickets" })))
            .child(line("Destination", d.repo.clone()))
            .child(line("Account", d.account.clone()))
            .child(line("Project", d.project.clone()))
            .child(line("Tickets", count.to_string()))
            .child(kit::banner(tone, check_text))
            .child(kit::help("What leaves this PC: title, description, acceptance, questions, the names of the repositories and the project. Never the transcript, the notes, the meeting title or a local path."))
            .children(tickets.iter().map(|ticket| {
                let on = d.excerpt.contains(&ticket.id);
                let click = act(store, WorkbenchAction::PublishToggleExcerpt(ticket.id.clone()));
                let row = div().min_h(px(24.)).flex().items_center().gap(px(12.)).child(div().flex_1().min_w_0().cut().type_label().text_color(t::text()).child(format!("#{}  {}", ticket.number, one_line(&ticket.title))));
                if ticket.excerpt.trim().is_empty() {
                    row
                } else {
                    row.child(kit::checkbox(SharedString::from(format!("excerpt-{}", ticket.id)), on, "Include the meeting excerpt").on_change(move |_, window, cx| click(&ClickEvent::default(), window, cx)))
                }
            }))
            .when(public, |el| {
                let click = act(store, WorkbenchAction::PublishUnderstood(!d.understood));
                el.child(kit::checkbox("publish-understood", d.understood, "I understand that everyone can see these tickets").on_change(move |_, window, cx| click(&ClickEvent::default(), window, cx)))
            })
            .child(
                div()
                    .mt(px(8.))
                    .flex()
                    .gap(px(8.))
                    .child(kit::button("publish-confirm", "Publish").primary().disabled(!allowed || busy(state)).probe("publishConfirm").on_click(act(store, WorkbenchAction::PublishConfirm)))
                    .child(kit::button("publish-cancel", "Cancel").raised().probe("publishCancel").on_click(act(store, WorkbenchAction::PublishCancel))),
            ),
    )
}

/// The shared part of an open ticket: where it is, its owner, what is not saved, the conflict.
pub fn ticket_section(view: &WorkspaceView, ticket: &Ticket, w: &WorkbenchState, busy_now: bool) -> Div {
    let store = &view.store;
    let Some(remote) = ticket.remote.as_ref() else {
        return kit::help("Only on this PC. Publish it from the Board to share it as an issue in the board repository of its project.").mt(px(16.));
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
        let message = format!("Take over ticket #{number} from {login}? Their assignment on GitHub will be replaced by yours.");
        kit::button("ticket-take-over", "Take over").danger().disabled(busy_now).on_click(kit::confirm(message, move |cx| send(&store, WorkbenchAction::TakeOver(id.clone()), cx)))
    });
    let owner = match remote.owner.as_deref() {
        Some(owner) => format!("owner {}", one_line(owner)),
        None => "no owner yet".to_string(),
    };
    let save = ticket.changed_here() && remote.theirs.is_none();
    let mut section = kit::settings_card()
        .mt(px(16.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .child(kit::section_title("Shared on GitHub"))
                .child(kit::help(format!("{}, issue #{}, {owner}", remote.repository, remote.number)).mt(px(4.)))
                .child(kit::small(url).cut()),
        );
    if remote.gone {
        section = section.child(kit::banner(Tone::Warn, "This issue is no longer visible on GitHub. Your copy stays here; nothing was deleted."));
    }
    if let Some(login) = &taken_by {
        section = section.child(kit::banner(Tone::Bad, format!("{} already has this ticket. Take over only if you agreed with them.", one_line(login))));
    }
    if save {
        section = section.child(kit::help("This version is not on GitHub yet."));
    }
    if remote.theirs.is_some() {
        section = section.child(
            div()
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .rounded(t::RADIUS_8)
                .bg(t::wash(t::yellow()))
                .border_1()
                .border_color(t::wash_border(t::yellow()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(kit::icon(icons::WARNING, 20.).flex_none().text_color(t::yellow()))
                        .child(div().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child("Both this PC and GitHub changed this ticket. Choose which version to keep.")),
                )
                .children(conflict.iter().map(|d| {
                    let line = |who: &str, text: &str| div().type_label().text_color(t::text()).child(format!("{who}: {}", short(text)));
                    div().child(kit::small(d.field)).child(line("Yours", &d.mine)).child(line("Theirs", &d.theirs))
                }))
                .child(
                    div()
                        .mt(px(4.))
                        .flex()
                        .gap(px(8.))
                        .child(kit::button("conflict-keep", "Keep mine").raised().probe("conflictKeep").on_click(act(store, WorkbenchAction::ResolveConflict { id: id.clone(), take_theirs: false })))
                        .child(kit::button("conflict-theirs", "Take theirs").raised().probe("conflictTheirs").on_click(act(store, WorkbenchAction::ResolveConflict { id: id.clone(), take_theirs: true }))),
                ),
        );
    }
    section.child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(kit::button("shared-save", "Save to GitHub").primary().disabled(!save || busy_now).on_click(act(store, WorkbenchAction::SaveShared(id.clone()))))
            .child(kit::button("shared-copy", "Open on GitHub").raised().icon(icons::OPEN).on_click(act(store, WorkbenchAction::CopyIssueLink(id.clone()))))
            .children(take)
            .child(kit::button("shared-stop", "Stop sharing").raised().on_click(stop)),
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
