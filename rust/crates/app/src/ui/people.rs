//! The "People" section of Settings (`docs/WORKBENCH.md`, step 4): who is in the workspace, the
//! pending invitations, the invite form and the two confirm panels. Everything GitHub says is
//! shown as plain text, and the texts come from `crate::people`.
use copilot_core::workbench::WorkspaceKind;
use copilot_platform::gh::Permission;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::github::{self, Spot, Work};
use crate::model::AppState;
use crate::people::{self, CancelDialog, InviteDialog, Note, People, Place};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::board::{act, send};
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::github::blocked;
use crate::ui::kit::{self, Tone};
use crate::ui::shared::ago;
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

fn heading(text: String) -> Div {
    kit::small(text).mt(px(16.)).mb(px(4.))
}

fn line(text: impl Into<SharedString>, color: Rgba) -> Div {
    kit::help(text).mt(px(8.)).text_color(color)
}

fn row(title: &str, under: Option<String>) -> Div {
    div()
        .min_h(px(48.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .border_t_1()
        .border_color(t::divider())
        .child(kit::avatar(title.to_string(), 32.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().cut().type_label().font_weight(t::WEIGHT_ROW).text_color(t::text()).child(title.to_string()))
                .children(under.map(|text| div().type_small().text_color(t::muted()).child(text))),
        )
}

/// What a check or a write said, with the command that adds the scope when that is the reason.
fn note(note: &Note, id: &'static str, store: &Entity<Store>) -> Div {
    let store = store.clone();
    div().mt(px(12.)).child(kit::banner(if note.error { Tone::Bad } else { Tone::Good }, note.text.clone())).when(note.scope, |d| {
        d.child(
            div()
                .mt(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().px(px(12.)).py(px(8.)).rounded(t::RADIUS_8).bg(t::code()).border_1().border_color(t::code_border()).type_code().text_color(t::text()).child(people::SCOPE_COMMAND))
                .child(kit::button(id, "Copy").raised().probe("copyScope").on_click(move |_, _, cx| Store::dispatch(&store, Action::CopyText(people::SCOPE_COMMAND.into()), cx))),
        )
    })
}

fn panel(title: String) -> Div {
    div().mt(px(16.)).p(px(16.)).flex().flex_col().gap(px(8.)).rounded(t::RADIUS_8).bg(t::panel()).border_1().border_color(t::border()).child(kit::section_title(title))
}

/// The confirm panel of an invitation: a step of its own that names everything.
fn invite_panel(dialog: &InviteDialog, state: &AppState, store: &Entity<Store>) -> Div {
    let warn = people::seats_warn(&dialog.ready);
    let detail = |label: &'static str, value: String| div().flex().gap(px(8.)).type_label().child(div().w(px(96.)).flex_none().text_color(t::muted()).child(label)).child(div().flex_1().min_w_0().text_color(t::text()).child(value));
    panel("Confirm this invitation".into())
        .children(people::confirm_rows(&dialog.ready).into_iter().map(|(label, value)| detail(label, value)))
        .children(people::confirm_notes(&dialog.ready).into_iter().enumerate().map(|(n, text)| {
            let strong = n == 0 && dialog.ready.place().is_organization();
            kit::help(text).when(strong, |d| d.font_weight(t::WEIGHT_ATTENTION).text_color(if warn { t::yellow() } else { t::text() }))
        }))
        .child(kit::checkbox("invite-understood", dialog.understood, people::TICK_TEXT).probe("inviteTick").on_change({
            let click = act(store, WorkbenchAction::InviteUnderstood(!dialog.understood));
            move |_, window, cx| click(&ClickEvent::default(), window, cx)
        }))
        .child(
            div()
                .mt(px(8.))
                .flex()
                .gap(px(8.))
                .child(kit::button("invite-confirm", "Send the invitation").primary().disabled(!dialog.understood || blocked(state)).probe("inviteConfirm").on_click(act(store, WorkbenchAction::InviteConfirm)))
                .child(kit::button("invite-cancel", "Back").raised().probe("inviteCancel").on_click(act(store, WorkbenchAction::InviteCancel))),
        )
}

fn cancel_panel(dialog: &CancelDialog, state: &AppState, store: &Entity<Store>) -> Div {
    panel("Cancel an invitation".into()).child(kit::help(people::cancel_text(dialog))).child(
        div()
            .mt(px(8.))
            .flex()
            .gap(px(8.))
            .child(kit::button("cancel-invitation-confirm", "Cancel the invitation").danger().disabled(blocked(state)).probe("cancelConfirm").on_click(act(store, WorkbenchAction::CancelInvitationConfirm)))
            .child(kit::button("cancel-invitation-keep", "Keep it").raised().probe("cancelKeep").on_click(act(store, WorkbenchAction::KeepInvitation))),
    )
}

/// The invite form, for those who may invite.
fn form(view: &WorkspaceView, state: &AppState, read: &People, entity: &Entity<WorkspaceView>, cx: &App) -> Div {
    let empty = fields::input_value(&view.people.who, cx).trim().is_empty();
    let checking = state.workbench.github.work == Some(Work::PeopleCheck);
    let e = entity.clone();
    let organization = read.place.is_organization();
    div()
        .mt(px(16.))
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().child(kit::text_field(&view.people.who).label(if organization { "GitHub login or e-mail" } else { "GitHub login" })))
                .when(organization, |d| d.child(div().w(px(180.)).flex_none().child(kit::select(&view.people.team).label("Team, optional"))))
                .when(!organization, |d| d.child(div().w(px(150.)).flex_none().child(kit::select(&view.people.permission).label("Permission"))))
                .child(kit::button("invite-open", "Invite").primary().large().working(checking).disabled(empty || blocked(state)).probe("inviteOpen").on_click(move |_, _, cx| e.update(cx, |v, cx| invite_pressed(v, cx)))),
        )
        .child(kit::help(if organization { "Role: Member. The next step shows the invitation before anything is sent." } else { "The next step shows the invitation before anything is sent." }).mt(px(8.)))
        .when(organization && read.teams.is_err(), |d| d.child(line(format!("The teams could not be read. {}", read.teams.as_ref().err().map(github::error_text).unwrap_or_default()), t::muted())))
        .children(read.teams.as_ref().ok().and_then(|r| people::more_text(r, "teams")).map(|text| line(text, t::yellow())))
}

fn people_list(view: &WorkspaceView, read: &People) -> Div {
    let organization = read.place.is_organization();
    match &read.people {
        Err(error) => div().child(heading(if organization { "Members" } else { "Collaborators" }.into())).child(line(github::error_text(error), t::red_text())),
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
                    .children(rows.rows.iter().map(|p| row(&p.login, None).child(kit::tag(p.role.clone(), Tone::Plain)))),
            )
            .children(people::more_text(rows, if organization { "members" } else { "collaborators" }).map(|text| line(text, t::yellow()))),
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
                let open = kit::button(SharedString::from(format!("cancel-invitation-{}", i.id)), "Cancel invitation").raised().disabled(blocked(state)).probe(format!("cancelInvitation{}", i.id)).on_click(act(store, WorkbenchAction::OpenCancelInvitation(i.id)));
                row(i.who.text(), Some(people::pending_line(i))).child(open)
            })))
            .children(people::more_text(rows, "pending invitations").map(|text| line(text, t::yellow()))),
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
        return card.child(kit::help(people::PERSONAL_TEXT));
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
    let title = read.map(|r| &r.place).filter(|place| matches!(place, Place::Repository(_))).map(|place| place.name().to_string());
    card.child(kit::help(github::workspace_line(&active)).mb(px(12.)))
        .when(owner && !no_repository, |d| d.child(div().w(px(320.)).mb(px(12.)).child(kit::select(&view.people.repository).label("Repository"))))
        .when(no_repository, |d| d.child(line("The projects of this workspace have no GitHub repository yet. Add one in Projects.", t::muted())))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(kit::button("people-load", label).raised().icon(kit::icons::REFRESH).working(reading).disabled(blocked(state) || here.is_none()).probe("loadPeople").on_click(act(store, WorkbenchAction::LoadPeople)))
                .child(kit::help(when).flex_1().min_w_0().cut()),
        )
        .children(w.github.errors.get(&Spot::People).map(|text| line(text.clone(), t::red_text())))
        .children(p.note.as_ref().map(|n| note(n, "people-copy-scope", store)))
        .when(p.stale && w.github.work.is_none(), |d| d.child(line("This list is older than what was sent last. Choose Refresh.", t::yellow())))
        .children(p.dialog.as_ref().filter(|d| d.workspace == active.id).map(|d| invite_panel(d, state, store)))
        .children(p.cancel.as_ref().filter(|d| d.workspace == active.id).map(|d| cancel_panel(d, state, store)))
        .when_some(read, |d, read| {
            let only = people::only_text(read);
            let asking = p.dialog.is_some() || p.cancel.is_some();
            d.children(title.map(heading))
                .children(only.clone().map(|text| line(text, t::text())))
                .when(only.is_none() && !asking, |d| d.child(form(view, state, read, entity, cx)))
                .child(people_list(view, read))
                .child(pending_list(view, state, read))
        })
}
