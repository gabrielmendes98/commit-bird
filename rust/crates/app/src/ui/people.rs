//! The "People" section of Settings (`docs/WORKBENCH.md`, step 4): who is in the workspace, the
//! pending invitations, the invite form and the two confirm panels. Everything GitHub says is
//! shown as plain text, and the texts come from `crate::people`.
use copilot_core::workbench::WorkspaceKind;
use copilot_platform::gh::Permission;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::SelectEvent;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::github::{self, Spot, Work};
use crate::model::AppState;
use crate::people::{self, CancelDialog, InviteDialog, Note, People, Place};
use crate::theme as t;
use crate::ui::board::{act, send};
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::github::{blocked, tag};
use crate::ui::kit;
use crate::ui::probe::probe;
use crate::ui::shared::{ago, tick};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, WorkbenchState, now_ms};

pub struct PeopleView {
    who: Entity<InputState>,
    team: SelectBox,
    permission: SelectBox,
    repository: SelectBox,
    /// The count of sent invitations the form was last emptied for.
    sent: u64,
    people_scroll: ScrollHandle,
    pending_scroll: ScrollHandle,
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
            people_scroll: ScrollHandle::new(),
            pending_scroll: ScrollHandle::new(),
        }
    }

    pub fn subscriptions(&self, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Vec<Subscription> {
        vec![
            cx.subscribe_in(&self.repository, window, |this, select, _: &SelectEvent<Vec<Opt>>, _, cx| {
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

fn heading(text: String) -> Div {
    div().mt(px(16.)).mb(px(8.)).text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(t::label_small()).child(text)
}

fn line(text: impl Into<SharedString>, color: Rgba) -> Div {
    div().mt(px(8.)).text_size(px(12.)).line_height(relative(1.5)).text_color(color).child(text.into())
}

fn row(title: &str, under: Option<String>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .bg(t::file_row())
        .border_1()
        .border_color(t::line())
        .rounded(px(10.))
        .px(px(15.))
        .py(px(10.))
        .mb(px(8.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_size(px(12.)).font_weight(FontWeight(550.)).truncate().child(title.to_string()))
                .children(under.map(|text| div().mt(px(3.)).text_size(px(11.)).line_height(relative(1.5)).text_color(t::muted()).child(text))),
        )
}

/// What a check or a write said, with the command that adds the scope when that is the reason.
fn note(note: &Note, id: &'static str, store: &Entity<Store>) -> Div {
    let store = store.clone();
    div().child(line(note.text.clone(), if note.error { t::danger_text() } else { t::badge_text() })).when(note.scope, |d| {
        d.child(
            div()
                .mt(px(8.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().px(px(10.)).py(px(6.)).rounded(px(7.)).border_1().border_color(t::line()).bg(t::file_row()).font_family(t::MONO).text_size(px(12.)).child(people::SCOPE_COMMAND))
                .child(kit::text_button(id, "Copy", None, false, Box::new(move |_, _, cx| Store::dispatch(&store, Action::CopyText(people::SCOPE_COMMAND.into()), cx))).relative().child(probe("copyScope"))),
        )
    })
}

fn panel(title: String) -> Div {
    div()
        .mt(px(14.))
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .border_1()
        .border_color(t::input_border())
        .rounded(px(12.))
        .bg(t::file_row())
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title))
}

/// The confirm panel of an invitation: a step of its own that names everything.
fn invite_panel(dialog: &InviteDialog, state: &AppState, store: &Entity<Store>) -> Div {
    let warn = people::seats_warn(&dialog.ready);
    let detail = |label: &'static str, value: String| div().flex().gap(px(8.)).text_size(px(12.)).child(div().w(px(92.)).flex_none().text_color(t::muted()).child(label)).child(div().flex_1().min_w_0().child(value));
    panel("Confirm this invitation".into())
        .children(people::confirm_rows(&dialog.ready).into_iter().map(|(label, value)| detail(label, value)))
        .children(people::confirm_notes(&dialog.ready).into_iter().enumerate().map(|(n, text)| {
            let strong = n == 0 && dialog.ready.place().is_organization();
            div().text_size(px(12.)).line_height(relative(1.5)).when(strong, |d| d.font_weight(FontWeight(550.))).text_color(if strong && warn { t::warning_text() } else { t::secondary_text() }).child(text)
        }))
        .child(tick("invite-understood", dialog.understood, people::TICK_TEXT, act(store, WorkbenchAction::InviteUnderstood(!dialog.understood))).relative().child(probe("inviteTick")))
        .child(
            div()
                .mt(px(6.))
                .flex()
                .gap(px(10.))
                .child(kit::primary_button("invite-confirm", "Send the invitation", None, !dialog.understood || blocked(state), act(store, WorkbenchAction::InviteConfirm)).relative().child(probe("inviteConfirm")))
                .child(kit::secondary_button("invite-cancel", "Back", None, false, act(store, WorkbenchAction::InviteCancel)).relative().child(probe("inviteCancel"))),
        )
}

fn cancel_panel(dialog: &CancelDialog, state: &AppState, store: &Entity<Store>) -> Div {
    panel("Cancel an invitation".into()).child(div().text_size(px(12.)).line_height(relative(1.5)).child(people::cancel_text(dialog))).child(
        div()
            .mt(px(6.))
            .flex()
            .gap(px(10.))
            .child(kit::danger_button("cancel-invitation-confirm", "Cancel the invitation", true, blocked(state), act(store, WorkbenchAction::CancelInvitationConfirm)).px(px(12.)).relative().child(probe("cancelConfirm")))
            .child(kit::secondary_button("cancel-invitation-keep", "Keep it", None, false, act(store, WorkbenchAction::KeepInvitation)).relative().child(probe("cancelKeep"))),
    )
}

/// The invite form, for those who may invite.
fn form(view: &WorkspaceView, state: &AppState, read: &People, entity: &Entity<WorkspaceView>, cx: &App) -> Div {
    let empty = fields::input_value(&view.people.who, cx).trim().is_empty();
    let checking = state.workbench.github.work == Some(Work::PeopleCheck);
    let e = entity.clone();
    let organization = read.place.is_organization();
    div()
        .mt(px(14.))
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(12.))
                .child(kit::field(if organization { "GitHub login or e-mail" } else { "GitHub login" }, fields::input_el(&view.people.who)).flex_1().min_w_0())
                .when(organization, |d| d.child(kit::field("Team, optional", fields::select_el(&view.people.team)).w(px(190.)).flex_none()))
                .when(!organization, |d| d.child(kit::field("Permission", fields::select_el(&view.people.permission)).w(px(150.)).flex_none()))
                .child(kit::secondary_button("invite-open", if checking { "Checking…" } else { "Invite" }, None, empty || blocked(state), Box::new(move |_, _, cx| e.update(cx, |v, cx| invite_pressed(v, cx)))).relative().child(probe("inviteOpen"))),
        )
        .child(div().mt(px(6.)).child(kit::small_hint(if organization { "Role: Member. The next step shows the invitation before anything is sent." } else { "The next step shows the invitation before anything is sent." })))
        .when(organization && read.teams.is_err(), |d| d.child(line(format!("The teams could not be read. {}", read.teams.as_ref().err().map(github::error_text).unwrap_or_default()), t::muted())))
        .children(read.teams.as_ref().ok().and_then(|r| people::more_text(r, "teams")).map(|text| line(text, t::warning_text())))
}

fn people_list(view: &WorkspaceView, read: &People) -> Div {
    let organization = read.place.is_organization();
    match &read.people {
        Err(error) => div().child(heading(if organization { "Members" } else { "Collaborators" }.into())).child(line(github::error_text(error), t::danger_text())),
        Ok(rows) => div()
            .child(heading(format!("{} ({})", if organization { "Members" } else { "Collaborators" }, rows.rows.len())))
            .when(rows.rows.is_empty(), |d| d.child(line("Nobody is listed.", t::muted())))
            .child(
                div()
                    .id("people-rows")
                    .flex()
                    .flex_col()
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .track_scroll(&view.people.people_scroll)
                    .children(rows.rows.iter().map(|p| row(&p.login, None).child(tag(&p.role)))),
            )
            .children(people::more_text(rows, if organization { "members" } else { "collaborators" }).map(|text| line(text, t::warning_text()))),
    }
}

fn pending_list(view: &WorkspaceView, state: &AppState, read: &People) -> Div {
    let store = &view.store;
    let body = match &read.pending {
        None => div().child(line(people::pending_text(&read.place), t::muted())),
        Some(Err(error)) => note(&people::invitation_note(&read.place, &read.account, error), "pending-copy-scope", store),
        Some(Ok(rows)) => div()
            .when(rows.rows.is_empty(), |d| d.child(line("No invitation is pending.", t::muted())))
            .child(div().id("pending-rows").flex().flex_col().max_h(px(300.)).overflow_y_scroll().track_scroll(&view.people.pending_scroll).children(rows.rows.iter().map(|i| {
                let open = kit::small_button(SharedString::from(format!("cancel-invitation-{}", i.id)), "Cancel invitation", blocked(state), act(store, WorkbenchAction::OpenCancelInvitation(i.id)));
                row(i.who.text(), Some(people::pending_line(i))).child(open.relative().child(probe(format!("cancelInvitation{}", i.id))))
            })))
            .children(people::more_text(rows, "pending invitations").map(|text| line(text, t::warning_text()))),
    };
    let count = read.pending.as_ref().and_then(|p| p.as_ref().ok()).map(|r| format!(" ({})", r.rows.len())).unwrap_or_default();
    div().child(heading(format!("Pending invitations{count}"))).child(body)
}

/// The "People" section of the settings page.
pub fn settings_section(view: &WorkspaceView, state: &AppState, entity: &Entity<WorkspaceView>, cx: &App) -> Div {
    let w = &state.workbench;
    let store = &view.store;
    let active = w.active();
    let card = kit::settings_card().child(kit::settings_heading(
        "People",
        Some("Who is in the active workspace, and invitations. Nothing is read until you ask, and nothing is sent until you confirm it."),
    ));
    if active.kind == WorkspaceKind::Personal {
        return card.child(div().id("people-personal").text_size(px(12.)).text_color(t::secondary_text()).child(people::PERSONAL_TEXT));
    }
    let p = &w.people;
    let here = people::place(w);
    let read = p.people.as_ref().filter(|r| here.as_ref().is_some_and(|(place, account)| r.place == *place && r.account == *account));
    let owner = active.kind == WorkspaceKind::Owner;
    let no_repository = owner && people::repositories(w).is_empty();
    let label = match (w.github.work, read.is_some()) {
        (Some(Work::People), _) => "Reading…",
        (_, true) => "Refresh",
        (_, false) => "Load people",
    };
    let when = match (w.github.work, read.is_some()) {
        (Some(Work::Invite), _) => "Writing to GitHub…".to_string(),
        (_, true) => format!("Last read {}", ago(now_ms(), p.read_at)),
        (_, false) => "Not read in this run".to_string(),
    };
    let title = read.map(|r| &r.place).filter(|place| matches!(place, Place::Repository(_))).map(|place| place.name().to_string());
    card.child(div().id("people-workspace").mb(px(12.)).text_size(px(12.)).text_color(t::secondary_text()).child(github::workspace_line(&active)))
        .when(owner && !no_repository, |d| d.child(kit::field("Repository", fields::select_el(&view.people.repository)).w(px(320.)).mb(px(12.))))
        .when(no_repository, |d| d.child(line("The projects of this workspace have no GitHub repository yet. Add one in Projects.", t::muted())))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(kit::secondary_button("people-load", label, None, blocked(state) || here.is_none(), act(store, WorkbenchAction::LoadPeople)).relative().child(probe("loadPeople")))
                .child(div().id("people-read").flex_1().min_w_0().truncate().text_size(px(12.)).text_color(t::muted()).child(when)),
        )
        .children(w.github.errors.get(&Spot::People).map(|text| line(text.clone(), t::danger_text())))
        .children(p.note.as_ref().map(|n| note(n, "people-copy-scope", store)))
        .when(p.stale && w.github.work.is_none(), |d| d.child(line("This list is older than what was sent last. Choose Refresh.", t::warning_text())))
        .children(p.dialog.as_ref().filter(|d| d.workspace == active.id).map(|d| invite_panel(d, state, store)))
        .children(p.cancel.as_ref().filter(|d| d.workspace == active.id).map(|d| cancel_panel(d, state, store)))
        .when_some(read, |d, read| {
            let only = people::only_text(read);
            let asking = p.dialog.is_some() || p.cancel.is_some();
            d.children(title.map(heading))
                .children(only.clone().map(|text| div().id("people-only").child(line(text, t::secondary_text()))))
                .when(only.is_none() && !asking, |d| d.child(form(view, state, read, entity, cx)))
                .child(people_list(view, read))
                .child(pending_list(view, state, read))
        })
}
