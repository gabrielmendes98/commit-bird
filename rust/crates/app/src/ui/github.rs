//! Connecting a GitHub repository owner, the accounts in the GitHub
//! section of Settings, and the workspace of a saved meeting. Everything GitHub says is shown
//! as plain text. Nothing here writes to GitHub (the People section is `ui::people`, the
//! repositories of a project are in `ui::repositories`).
use commit_bird_core::workbench::{Workspace, WorkspaceKind};
use commit_bird_platform::gh::GhError;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::github::{self, AccountView, Connection, Spot};
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::repositories::RepositoriesView;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, WorkbenchState};

pub struct GithubView {
    add_account: SelectBox,
    pub meeting_workspace: SelectBox,
    pub repositories: RepositoriesView,
}

fn workspaces(w: &WorkbenchState) -> Vec<Workspace> {
    if w.workspaces.is_empty() { vec![Workspace::personal()] } else { w.workspaces.to_vec() }
}

/// The choices of a workspace select, Personal first.
pub fn workspace_options(w: &WorkbenchState) -> Vec<Opt> {
    workspaces(w).iter().map(|x| Opt::new(x.id.clone(), github::workspace_label(x))).collect()
}

fn account_options(accounts: &[String]) -> Vec<Opt> {
    accounts.iter().map(|a| Opt::new(a.clone(), a.clone())).collect()
}

impl GithubView {
    pub fn new(state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        let w = &state.workbench;
        let add = w.github.add.as_ref();
        Self {
            add_account: fields::new_select(add.map(|p| account_options(&p.accounts)).unwrap_or_default(), add.map(|p| p.account.as_str()).unwrap_or(""), window, cx),
            meeting_workspace: fields::new_select(workspace_options(w), PERSONAL, window, cx),
            repositories: RepositoriesView::new(window, cx),
        }
    }

    pub fn subscriptions(&self, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Vec<Subscription> {
        let mut subscriptions = self.repositories.subscriptions(window, cx);
        subscriptions.extend([
            cx.subscribe_in(&self.add_account, window, |this, select, _: &fields::Picked, _, cx| {
                let account = fields::select_value(select, cx);
                let current = this.store.read(cx).state.workbench.github.add.as_ref().map(|p| p.account.clone());
                if !account.is_empty() && current.as_deref() != Some(account.as_str()) {
                    send(&this.store, WorkbenchAction::OpenAddWorkspace { account: Some(account) }, cx);
                }
            }),
            cx.subscribe_in(&self.meeting_workspace, window, |this, select, _: &fields::Picked, window, cx| change_meeting_workspace(this, select, window, cx)),
        ]);
        subscriptions
    }
}

const PERSONAL: &str = commit_bird_core::workbench::PERSONAL_WORKSPACE;

pub(super) fn send(store: &Entity<Store>, action: WorkbenchAction, cx: &mut App) {
    Store::dispatch(store, Action::Workbench(action), cx);
}

pub(super) fn act(store: &Entity<Store>, action: WorkbenchAction) -> kit::Click {
    let store = store.clone();
    Box::new(move |_, _, cx| send(&store, action.clone(), cx))
}

/// The workspace of the saved meeting that is open, the way the select shows it.
fn selected_meeting_workspace(v: &WorkspaceView, w: &WorkbenchState) -> String {
    v.page_state.selected_meeting.as_deref().map(|m| w.meeting_workspace(m)).unwrap_or_else(|| PERSONAL.into())
}

/// A choice in the "Workspace" select of a saved meeting. When the meeting has tickets the
/// person confirms first, and the tickets stay where they are.
fn change_meeting_workspace(v: &mut WorkspaceView, select: &SelectBox, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let (Some(meeting), chosen) = (v.page_state.selected_meeting.clone(), fields::select_value(select, cx)) else { return };
    let w = v.store.read(cx).state.workbench.clone();
    if chosen.is_empty() || chosen == w.meeting_workspace(&meeting) {
        return;
    }
    let existing = w.meeting_count(&meeting);
    let store = v.store.clone();
    let set = move |confirmed: bool, cx: &mut App| send(&store, WorkbenchAction::SetMeetingWorkspace { meeting: meeting.clone(), workspace: chosen.clone(), confirmed }, cx);
    if existing == 0 {
        return set(false, cx);
    }
    let count = if existing == 1 { "1 ticket".to_string() } else { format!("{existing} tickets") };
    let (set, view) = (std::rc::Rc::new(set), cx.entity());
    kit::open_dialog("meeting-workspace", window, cx, move |_, _| {
        let (set, view) = (set.clone(), view.clone());
        kit::dialog("Change the workspace for new tickets?")
            .sentence(format!("This meeting has {count}. They stay in their workspace and are not moved."))
            // Back to what is stored.
            .on_close(move |window, cx| view.update(cx, |v, cx| reload(v, window, cx)))
            .action(kit::button("meeting-workspace-change", "Change").primary().on_click(move |_, window, cx| {
                kit::close_dialog("meeting-workspace", window, cx);
                set(true, cx)
            }))
    });
}

/// Follows a change of the stored workspaces and of the panels.
pub fn reload(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let w = v.store.read(cx).state.workbench.clone();
    let options = workspace_options(&w);
    let meeting = selected_meeting_workspace(v, &w);
    fields::set_select(&v.github.meeting_workspace, Some(options), &meeting, window, cx);
    if let Some(panel) = &w.github.add {
        fields::set_select(&v.github.add_account, Some(account_options(&panel.accounts)), &panel.account, window, cx);
    }
    v.github.repositories.follow(&w);
    cx.notify();
}

pub(super) fn inline_error(state: &AppState, spot: Spot) -> Option<Div> {
    state.workbench.github.errors.get(&spot).map(|text| div().my(px(12.)).child(kit::banner(Tone::Bad, text.clone())))
}

pub(crate) fn blocked(state: &AppState) -> bool {
    state.workbench.github.work.is_some() || state.focus_active()
}

// ---------- Connect a repository owner ----------

/// The body of the dialog: the account, its organizations, the owners that shared repositories,
/// and its own repositories.
pub fn add_body(entity: &Entity<WorkspaceView>, view: &WorkspaceView, state: &AppState) -> Div {
    let w = &state.workbench;
    let Some(panel) = w.github.add.as_ref() else { return div() };
    let exists = |kind: WorkspaceKind, login: &str, account: &str| w.workspaces.iter().any(|x| x.kind == kind && x.account.as_deref() == Some(account) && x.login.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(login)));
    let row = |kind: WorkspaceKind, login: &str, role: &'static str, account: &str| {
        let added = exists(kind, login, account);
        let (entity, account, target) = (entity.clone(), account.to_owned(), login.to_owned());
        let add = kit::button(SharedString::from(format!("connect-owner-{account}-{login}")), "Connect")
            .raised().disabled(blocked(state))
            .probe(format!("connectOwner-{account}-{login}"))
            .on_click(move |_, _, cx| {
                let view = entity.read(cx);
                let store = view.store.clone();
                let state = &store.read(cx).state;
                if blocked(state) || state.work_locked()
                    || !state.workbench.github.add.as_ref().is_some_and(|p| p.offers(&account, kind, &target))
                {
                    return store.update(cx, |s,cx| s.notify_user("This owner list changed. Refresh GitHub accounts and choose again.", true, cx));
                }
                if view.has_unsaved_edits(None, cx) {
                    return store.update(cx, |s,cx| s.notify_user("Save or discard your edits before connecting a repository owner.", false, cx));
                }
                send(&store, WorkbenchAction::AddWorkspace { kind, account: account.clone(), login: target.clone() }, cx);
            });
        kit::name_row(kit::avatar(login.to_string(), 32.).github(), login.to_string(), "")
            .child(kit::row_end(role))
            .child(kit::row_action(if added { kit::icon_tag(icons::CHECK, "Connected", Tone::Good).into_any_element() } else { add.into_any_element() }))
    };
    let group = |text: &'static str| div().mt(px(16.)).child(kit::group_name(text));
    div()
        .when(panel.accounts.len() > 1, |d| d.child(kit::select(&view.github.add_account).label("GitHub account").disabled(blocked(state)).probe("ownerAccount")))
        .when(!panel.account.is_empty() && panel.accounts.len() == 1, |d| d.child(kit::help(format!("Signed in as @{}", panel.account))))
        .when(panel.loading, |d| d.child(div().mt(px(12.)).flex().items_center().gap(px(8.)).text_color(t::help()).child(kit::spinner(16.)).child(kit::help("Reading from GitHub"))))
        .children(inline_error(state, Spot::AddWorkspace))
        .when_some(panel.candidates.as_ref(), |d, found| {
            let account = found.account.clone();
            d.child(group("Personal").child(row(WorkspaceKind::Owner, &account, "", &account)))
                .child(
                    group("Organizations")
                        .when(found.organizations.is_empty(), |d| d.child(kit::help("This account is in none.").mt(px(8.))))
                        .children(found.organizations.iter().map(|o| row(WorkspaceKind::Organization, &o.login, if o.role.can_invite() { "Owner" } else { "Member" }, &account))),
                )
                .child(
                    group("Shared with you")
                        .when(found.owners.is_empty(), |d| d.child(kit::help("Nobody shared a repository with this account.").mt(px(8.))))
                        .children(found.owners.iter().map(|owner| row(WorkspaceKind::Owner, owner, "", &account))),
                )
        })
}

// ---------- Settings: GitHub ----------

const LOGIN: &str = "gh auth login";

/// A command to run in a terminal, with a button that copies it and says so.
pub(super) fn command(id: impl Into<ElementId>, text: &'static str, probe: impl Into<String>, store: &Entity<Store>) -> Div {
    let store = store.clone();
    kit::command_chip(text, kit::icon_button(id, icons::COPY, "Copy").size(28., 16.).probe(probe).on_click(move |_, _, cx| Store::dispatch(&store, Action::CopyText(text.into()), cx)))
}

/// An account of `gh`: whether it works, and the workspaces that use it.
fn account_card(account: &AccountView, view: &WorkspaceView, state: &AppState) -> Div {
    let used: Vec<String> = state.workbench.workspaces.iter().filter(|w| w.account.as_deref() == Some(account.login.as_str())).map(|w| w.login.clone().unwrap_or_else(|| w.name.clone())).collect();
    let sign_in = matches!(&account.ready, Some(Err(GhError::Expired | GhError::NotSignedIn)));
    // The one place that says how the account is.
    let tag = match &account.ready {
        Some(Ok(())) => kit::icon_tag(icons::CHECK, "Ready", Tone::Good),
        Some(Err(_)) if sign_in => kit::icon_tag(icons::WARNING, "Sign-in expired", Tone::Warn),
        Some(Err(_)) => kit::icon_tag(icons::WARNING, "Needs attention", Tone::Warn),
        None => kit::icon_tag(icons::CLOCK, "Not checked yet", Tone::Plain),
    };
    let part = |title: &'static str, text: String| div().flex_1().min_w_0().flex().flex_col().gap(px(4.)).child(div().type_label().font_weight(t::WEIGHT_NAME).text_color(t::text()).child(title)).child(kit::help(text));
    let head = kit::person_row(kit::avatar(account.login.clone(), 40.).github(), account.login.clone(), if account.active { "Default account of the GitHub CLI" } else { "" }).py(px(16.)).child(tag);
    let body = div().py(px(16.)).flex().items_center().gap(px(16.));
    kit::head_card(
        head,
        match &account.ready {
            // Nothing can be added before the sign-in works again.
            Some(Err(error)) => {
                let says = if sign_in { "Run this in a terminal to sign in again.".into() } else { github::error_text(error) };
                body.flex_col().items_start().gap(px(12.)).child(kit::help(says)).when(sign_in, |d| {
                    let again = kit::button(SharedString::from(format!("check-login-{}", account.login)), "Check again")
                        .raised()
                        .disabled(blocked(state))
                        .probe(format!("checkLogin{}", account.login))
                        .on_click(act(&view.store, WorkbenchAction::GhConnect));
                    d.child(div().flex().items_center().gap(px(8.)).child(command(SharedString::from(format!("copy-login-{}", account.login)), LOGIN, format!("copyLogin{}", account.login), &view.store)).child(again))
                })
            }
            _ => {
                let add = kit::button(SharedString::from(format!("connect-repository-owner-{}", account.login)), "Connect repository owner")
                    .raised()
                    .disabled(blocked(state))
                    .probe(format!("connectOwnerFor-{}", account.login))
                    .on_click(act(&view.store, WorkbenchAction::OpenAddWorkspace { account: Some(account.login.clone()) }));
                body.child(part("Repository owners", if used.is_empty() { "No connected owners yet.".into() } else { used.join(", ") })).child(div().flex_none().child(add))
            }
        },
    )
}

/// The section "GitHub accounts" of Settings.
pub fn settings_section(view: &WorkspaceView, state: &AppState) -> Div {
    let g = &state.workbench.github;
    let store = &view.store;
    let connecting = g.work == Some(github::Work::Connect);
    let unchecked = matches!(g.connection, Connection::Unchecked);
    let label = if connecting { "Connecting" } else if unchecked { "Connect" } else { "Refresh" };
    let not_signed_in = matches!(g.connection, Connection::Problem(GhError::NotSignedIn));
    let accounts = match &g.connection {
        Connection::Connected(accounts) => accounts.as_slice(),
        _ => &[],
    };
    let says = github::status_text(g).unwrap_or_else(|| match accounts.len() {
        1 => "1 account on this PC.".into(),
        n => format!("{n} accounts on this PC."),
    });
    let connect = kit::button("github-connect", label).icon(if unchecked { icons::GITHUB } else { icons::REFRESH }).working(connecting).disabled(blocked(state)).probe("ghConnect").on_click(act(store, WorkbenchAction::GhConnect));
    div()
        .child(
            div()
                .min_h(px(40.))
                .flex()
                .items_center()
                .gap(px(16.))
                .child(div().flex_1().min_w_0().child(kit::help(says)))
                .child(div().flex_none().child(if unchecked { connect.primary() } else { connect.raised() })),
        )
        .when(not_signed_in, |d| d.child(command("github-copy-login", LOGIN, "copyLogin", store).mt(px(12.))))
        .children(inline_error(state, Spot::Settings))
        .child(div().mt(px(16.)).flex().flex_col().gap(px(16.)).children(accounts.iter().map(|account| account_card(account, view, state))))
}
