//! The section "Members" of Settings (`docs/WORKBENCH.md`, "People and invitations"): who is in the workspace by
//! role, the pending invitations, the invite form and its two dialogs. Everything GitHub says is
//! shown as plain text, and the texts come from `crate::people`.
use commit_bird_core::workbench::WorkspaceKind;
use commit_bird_platform::gh::Permission;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::Store;
use crate::github::{self, Spot, Work};
use crate::model::AppState;
use crate::people::{self, CancelDialog, InviteDialog, Note, Pending, People, Person};
use crate::theme as t;
use crate::ui::board::{act, send};
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::github::{self as github_ui, blocked};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::settings::Section;
use crate::ui::shared::ago;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, WorkbenchState, now_ms};

/// A row with a name and a line under it.
const TWO_LINES: Pixels = px(56.);

pub struct PeopleView {
    who: Entity<InputState>,
    team: SelectBox,
    permission: SelectBox,
    repository: SelectBox,
    /// The count of sent invitations the form was last emptied for.
    sent: u64,
}

fn team_options(w: &WorkbenchState) -> Vec<Opt> {
    let mut options = vec![Opt::new("", "No team")];
    let teams = w.people.people.as_ref().and_then(|p| p.teams.as_ref().ok());
    options.extend(teams.into_iter().flat_map(|t| t.rows.iter()).map(|t| Opt::new(t.id.to_string(), t.name.clone())));
    options
}

fn repository_options(w: &WorkbenchState) -> Vec<Opt> {
    people::repositories(w).into_iter().map(|name| Opt::new(name.clone(), name)).collect()
}

fn permission_options() -> Vec<Opt> {
    people::PERMISSIONS.iter().map(|(_, id, text)| Opt::new(*id, *text)).collect()
}

impl PeopleView {
    pub fn new(state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        let w = &state.workbench;
        Self {
            who: fields::new_input("", "Who to invite", false, window, cx),
            team: fields::new_select(team_options(w), "", window, cx),
            permission: fields::new_select(permission_options(), "read", window, cx),
            repository: fields::new_select(repository_options(w), &w.people.repository, window, cx),
            sent: w.people.sent,
        }
    }

    pub fn subscriptions(&self, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Vec<Subscription> {
        vec![
            cx.subscribe_in(&self.repository, window, |this, select, _: &fields::Picked, _, cx| {
                let name = fields::select_value(select, cx);
                if !name.is_empty() && name != this.store.read(cx).state.workbench.people.repository {
                    send(&this.store, WorkbenchAction::ChoosePeopleRepository(name), cx);
                }
            }),
            cx.subscribe_in(&self.who, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            fields::on_enter(&self.who, window, cx, |this, _, cx| invite_pressed(this, cx)),
        ]
    }

    /// Test automation: what a person would type in the form.
    pub fn type_who(&self, text: String, window: &mut Window, cx: &mut App) {
        self.who.update(cx, |i, cx| i.set_value(text, window, cx));
    }
}

/// Follows a change of the stored state: the choices of the selects, and an empty form after
/// an invitation was sent.
pub fn reload(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let w = v.store.read(cx).state.workbench.clone();
    let teams = team_options(&w);
    let chosen = fields::select_value(&v.people.team, cx);
    let keep = if teams.iter().any(|o| o.value.as_ref() == chosen) { chosen } else { String::new() };
    fields::set_select(&v.people.team, Some(teams), &keep, window, cx);
    fields::set_select(&v.people.repository, Some(repository_options(&w)), &w.people.repository, window, cx);
    if v.people.sent != w.people.sent {
        v.people.sent = w.people.sent;
        if w.people.sent > 0 {
            v.people.who.update(cx, |i, cx| i.set_value("", window, cx));
            fields::set_select(&v.people.team, None, "", window, cx);
        }
    }
    cx.notify();
}

/// The Invite button and Enter in its field.
fn invite_pressed(v: &WorkspaceView, cx: &mut Context<WorkspaceView>) {
    if blocked(&v.store.read(cx).state) {
        return;
    }
    let who = fields::input_value(&v.people.who, cx);
    let team = fields::select_value(&v.people.team, cx).parse::<u64>().ok();
    let permission = people::permission_named(&fields::select_value(&v.people.permission, cx)).unwrap_or(Permission::Read);
    send(&v.store, WorkbenchAction::OpenInvite { who, team, permission }, cx);
}

/// A list with its name and how many are in it, like the groups of a list of people.
fn group(name: &str, count: Option<usize>) -> Div {
    let text = match count {
        Some(n) => format!("{name} ({n})"),
        None => name.to_string(),
    };
    div().mt(px(24.)).child(kit::listed(kit::group_name(text).pb(px(8.))))
}

fn line(text: impl Into<SharedString>, color: Rgba) -> Div {
    kit::help(text).mt(px(8.)).text_color(color)
}

/// What a check or a write said, with the command that adds the scope when that is the reason.
fn note(note: &Note, id: &'static str, store: &Entity<Store>) -> Div {
    div().mt(px(16.)).child(kit::banner(if note.error { Tone::Bad } else { Tone::Good }, note.text.clone())).when(note.scope, |d| d.child(github_ui::command(id, people::SCOPE_COMMAND, "copyScope", store).mt(px(8.))))
}

// ---------- the dialogs ----------

/// The two steps that ask first. They belong to the workspace they were opened in, and are only
/// shown where the people are.
pub fn dialogs(view: &WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let p = &state.workbench.people;
    let active = state.workbench.active().id;
    let here = view.settings.place.section == Section::People;
    let store = view.store.clone();
    let invite = p.dialog.clone().filter(|d| here && d.workspace == active);
    let of = store.clone();
    kit::dialog_when(invite.is_some(), "invite", window, cx, move |_, cx| match &invite {
        Some(dialog) => invite_dialog(dialog, blocked(&of.read(cx).state), &of),
        None => kit::dialog(""),
    });
    let cancel = p.cancel.clone().filter(|d| here && d.workspace == active);
    kit::dialog_when(cancel.is_some(), "cancel-invitation", window, cx, move |_, cx| match &cancel {
        Some(dialog) => cancel_dialog(dialog, blocked(&store.read(cx).state), &store),
        None => kit::dialog(""),
    });
}

/// Everything the invitation is, the seats, and a tick, before the button can be pressed.
fn invite_dialog(dialog: &InviteDialog, waits: bool, store: &Entity<Store>) -> kit::Dialog {
    let ready = &dialog.ready;
    let notes = people::confirm_notes(ready).into_iter().enumerate().map(|(n, text)| {
        let seats = n == 0 && ready.place().is_organization();
        kit::banner(if seats && people::seats_warn(ready) { Tone::Warn } else { Tone::Info }, text)
    });
    let tick = act(store, WorkbenchAction::InviteUnderstood(!dialog.understood));
    let back = act(store, WorkbenchAction::InviteCancel);
    kit::dialog("Confirm this invitation")
        .sentence("GitHub sends it when you press the button.")
        .body(
            div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(kit::facts(people::confirm_rows(ready)))
                .children(notes)
                .child(kit::checkbox("invite-understood", dialog.understood, people::TICK_TEXT).probe("inviteTick").on_change(move |_, window, cx| tick(&ClickEvent::default(), window, cx))),
        )
        .cancel("Back")
        .action(kit::button("invite-confirm", "Send the invitation").primary().disabled(!dialog.understood || waits).probe("inviteConfirm").on_click(act(store, WorkbenchAction::InviteConfirm)))
        .on_close(move |window, cx| back(&ClickEvent::default(), window, cx))
}

fn cancel_dialog(dialog: &CancelDialog, waits: bool, store: &Entity<Store>) -> kit::Dialog {
    let keep = act(store, WorkbenchAction::KeepInvitation);
    kit::dialog("Cancel an invitation")
        .sentence(people::cancel_text(dialog))
        .cancel("Keep it")
        .action(kit::button("cancel-invitation-confirm", "Cancel the invitation").danger().disabled(waits).probe("cancelConfirm").on_click(act(store, WorkbenchAction::CancelInvitationConfirm)))
        .on_close(move |window, cx| keep(&ClickEvent::default(), window, cx))
}

// ---------- the section ----------

/// The invite form, for those who may invite.
fn form(view: &WorkspaceView, state: &AppState, read: &People, entity: &Entity<WorkspaceView>, cx: &App) -> Div {
    let empty = fields::input_value(&view.people.who, cx).trim().is_empty();
    let checking = state.workbench.github.work == Some(Work::PeopleCheck);
    let e = entity.clone();
    let organization = read.place.is_organization();
    div()
        .mt(px(24.))
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().child(kit::text_field(&view.people.who).probe("inviteWho").label(if organization { "Invite by GitHub login or e-mail" } else { "Invite by GitHub login" })))
                .when(organization, |d| d.child(div().w(px(180.)).flex_none().child(kit::select(&view.people.team).label("Team (optional)").probe("inviteTeam"))))
                .when(!organization, |d| d.child(div().w(px(150.)).flex_none().child(kit::select(&view.people.permission).label("Permission"))))
                .child(kit::button("invite-open", "Invite").primary().large().working(checking).disabled(empty || blocked(state)).probe("inviteOpen").on_click(move |_, _, cx| e.update(cx, |v, cx| invite_pressed(v, cx)))),
        )
        .child(kit::small("You see the whole invitation before it is sent.").mt(px(8.)))
        .when(organization && read.teams.is_err(), |d| d.child(line(format!("The teams could not be read. {}", read.teams.as_ref().err().map(github::error_text).unwrap_or_default()), t::muted())))
        .children(read.teams.as_ref().ok().and_then(|r| people::more_text(r, "teams")).map(|text| line(text, t::yellow())))
}

/// The people with those who manage the place first, then in the order GitHub gave them.
fn owners_first(rows: &[Person]) -> Vec<&Person> {
    let rank = |role: &str| ["Owner", "Admin", "Maintain", "Write", "Triage", "Read"].iter().position(|r| *r == role).unwrap_or(1);
    let mut rows: Vec<_> = rows.iter().collect();
    rows.sort_by_key(|p| rank(&p.role));
    rows
}

/// The role of a person at the right end of the row, where all of them end.
fn role_tag(role: &str) -> Div {
    kit::row_action(kit::quiet_tag(role.to_string()))
}

fn people_list(read: &People) -> Div {
    let all = if read.place.is_organization() { "Members" } else { "Collaborators" };
    match &read.people {
        Err(error) => group(all, None).child(line(github::error_text(error), t::red_text())),
        Ok(rows) => group(all, Some(rows.rows.len()))
            .when(rows.rows.is_empty(), |d| d.child(line("Nobody is listed.", t::muted())))
            .children(owners_first(&rows.rows).into_iter().map(|p| kit::listed(kit::name_row(kit::avatar(p.login.clone(), 32.).github(), p.login.clone(), "").child(role_tag(&p.role)))))
            .children(people::more_text(rows, &all.to_lowercase()).map(|text| line(text, t::yellow()))),
    }
}

/// "3 days ago", and how long something in the future takes: "in 4 days". What is past counts
/// whole days, what is to come the nearest one: 3 days and 23 hours are "in 4 days".
fn days(seconds: i64) -> String {
    let seconds = if seconds <= -86_400 { seconds - 43_200 } else { seconds };
    let (n, word) = match seconds.abs() {
        0..=3_599 => return if seconds >= 0 { "just now".into() } else { "within the hour".into() },
        s @ 3_600..=86_399 => (s / 3_600, "hour"),
        s => (s / 86_400, "day"),
    };
    let text = if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") };
    if seconds >= 0 { format!("{text} ago") } else { format!("in {text}") }
}

/// GitHub drops an invitation that nobody answered after this many seconds (seven days).
const EXPIRES: i64 = 7 * 86_400;

/// "Invited by alice 3 days ago, expires in 4 days". The state of the checks keeps the
/// date as GitHub gives it (`people::pending_line`).
fn pending_words(pending: &Pending, now_ms: u64) -> String {
    let sent = chrono::DateTime::parse_from_rfc3339(&pending.date).ok().map(|d| now_ms as i64 / 1000 - d.timestamp());
    let mut invited = "Invited".to_string();
    if !pending.inviter.is_empty() {
        invited.push_str(&format!(" by {}", pending.inviter));
    }
    if let Some(ago) = sent {
        invited.push_str(&format!(" {}", days(ago.max(0))));
    }
    let mut parts = vec![invited];
    match sent {
        _ if pending.expired => parts.push("expired".into()),
        Some(ago) if ago < EXPIRES => parts.push(format!("expires {}", days(ago.max(0) - EXPIRES))),
        // Older than that and GitHub still lists it: it knows better.
        _ => {}
    }
    parts.join(", ")
}

fn pending_list(view: &WorkspaceView, state: &AppState, read: &People) -> Div {
    let store = &view.store;
    let name = "Pending invitations";
    match &read.pending {
        None => group(name, None).child(line(people::pending_text(&read.place), t::muted())),
        Some(Err(error)) => group(name, None).child(note(&people::invitation_note(&read.place, &read.account, error), "pending-copy-scope", store)),
        Some(Ok(rows)) => group(name, Some(rows.rows.len()))
            .when(rows.rows.is_empty(), |d| d.child(line("No invitation is pending.", t::muted())))
            .children(rows.rows.iter().map(|i| {
                let open = kit::button(SharedString::from(format!("cancel-invitation-{}", i.id)), "Cancel invitation").disabled(blocked(state)).raised().probe(format!("cancelInvitation{}", i.id)).on_click(act(store, WorkbenchAction::OpenCancelInvitation(i.id)));
                let picture = kit::avatar(i.who.text().to_string(), 32.);
                let picture = if matches!(&i.who, people::Who::Login(_)) { picture.github() } else { picture };
                kit::listed(kit::name_row(picture, i.who.text().to_string(), pending_words(i, now_ms())).h(TWO_LINES).child(role_tag(&i.role)).child(div().flex_none().child(open)))
            }))
            .children(people::more_text(rows, "pending invitations").map(|text| line(text, t::yellow()))),
    }
}

/// The section "Members" of Settings.
pub fn settings_section(view: &WorkspaceView, state: &AppState, entity: &Entity<WorkspaceView>, cx: &App) -> Div {
    let w = &state.workbench;
    let store = &view.store;
    let active = w.active();
    if active.kind == WorkspaceKind::Personal {
        return div().child(kit::empty_state(icons::MEMBERS, "Nobody else is here", people::PERSONAL_TEXT));
    }
    let p = &w.people;
    let here = people::place(w);
    let read = p.people.as_ref().filter(|r| here.as_ref().is_some_and(|(place, account)| r.place == *place && r.account == *account));
    let owner = active.kind == WorkspaceKind::Owner;
    let no_repository = owner && people::repositories(w).is_empty();
    let reading = w.github.work == Some(Work::People);
    let label = if reading { "Reading" } else if read.is_some() { "Refresh" } else { "Load people" };
    let when = match (w.github.work, read.is_some()) {
        (Some(Work::Invite), _) => "Writing to GitHub…".to_string(),
        (_, true) => format!("Last read {}", ago(now_ms(), p.read_at)),
        (_, false) => "Not read in this run".to_string(),
    };
    let load = kit::button("people-load", label).icon(icons::REFRESH).working(reading).disabled(blocked(state) || here.is_none()).probe("loadPeople").on_click(act(store, WorkbenchAction::LoadPeople));
    let picture = match &active.login {
        Some(login) => kit::avatar(login.clone(), 40.).github(),
        None => kit::avatar(active.name.clone(), 40.),
    };
    let only = read.and_then(people::only_text);
    div()
        .child(
            kit::card()
                .child(
                    kit::person_row(picture, github::workspace_line(&active), when)
                        .min_h(px(40.))
                        .py(px(0.))
                        .child(div().flex_none().child(if read.is_some() || reading { load.raised() } else { load.primary() })),
                )
                .when(owner && !no_repository, |d| d.child(div().mt(px(16.)).child(kit::select(&view.people.repository).label("Repository"))))
                .when(no_repository, |d| d.child(line("The projects of this workspace have no GitHub repository yet. Add one in Projects.", t::muted()))),
        )
        .children(w.github.errors.get(&Spot::People).map(|text| div().mt(px(16.)).child(kit::banner(Tone::Bad, text.clone()))))
        .children(p.note.as_ref().map(|n| note(n, "people-copy-scope", store)))
        .when(p.stale && w.github.work.is_none(), |d| d.child(line("This list is older than what was sent last. Choose Refresh.", t::yellow())))
        .when_some(read, |d, read| {
            d.map(|d| match only {
                Some(text) => d.child(div().mt(px(16.)).child(kit::banner(Tone::Info, text))),
                None => d.child(form(view, state, read, entity, cx)),
            })
            .child(people_list(read))
            .child(pending_list(view, state, read))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::Who;
    use core::prelude::v1::test;

    const DAY: i64 = 86_400;

    #[test]
    fn dates_are_said_in_words() {
        for (seconds, words) in [(0, "just now"), (3_600, "1 hour ago"), (7_300, "2 hours ago"), (DAY, "1 day ago"), (3 * DAY + 5, "3 days ago"), (-60, "within the hour"), (-DAY, "in 1 day"), (-4 * DAY - 9, "in 4 days"), (60 - 4 * DAY, "in 4 days"), (3_600 - DAY, "in 23 hours"), (60 - 7 * DAY, "in 7 days")] {
            assert_eq!(days(seconds), words, "{seconds}");
        }
        let now = 1_767_225_600_000; // 2026-01-01
        let sent = |date: &str, expired: bool| Pending { id: 1, who: Who::Login("dave".into()), role: "Member".into(), inviter: "alice".into(), date: date.into(), expired };
        assert_eq!(pending_words(&sent("2025-12-29T00:00:00Z", false), now), "Invited by alice 3 days ago, expires in 4 days");
        assert_eq!(pending_words(&sent("2025-12-01T00:00:00Z", true), now), "Invited by alice 31 days ago, expired");
        assert_eq!(pending_words(&sent("2025-12-01T00:00:00Z", false), now), "Invited by alice 31 days ago");
        assert_eq!(pending_words(&Pending { inviter: String::new(), ..sent("soon", false) }, now), "Invited");
    }

    #[test]
    fn owners_come_first_and_the_others_in_the_order_they_came() {
        let person = |login: &str, role: &str| Person { login: login.into(), role: role.into(), manages: false };
        let first = |rows: &[Person]| owners_first(rows).iter().map(|p| p.login.clone()).collect::<Vec<_>>();
        assert_eq!(first(&[person("a", "Member"), person("b", "Owner"), person("c", "Member"), person("d", "Owner")]), ["b", "d", "a", "c"]);
        assert_eq!(first(&[person("a", "Read"), person("b", "Admin"), person("c", "Write")]), ["b", "c", "a"]);
    }
}
