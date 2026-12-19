//! Workspaces and GitHub in the pages: "Add workspace" (a dialog of the shell), the GitHub
//! section of Settings, and the workspace of a saved meeting. Everything GitHub says is shown
//! as plain text. Nothing here writes to GitHub (the People section is `ui::people`, the
//! repositories of a project are in `ui::repositories`).
use copilot_core::workbench::{Workspace, WorkspaceKind};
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

const PERSONAL: &str = copilot_core::workbench::PERSONAL_WORKSPACE;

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

// ---------- "Add workspace" ----------

/// The body of the dialog: the account, its organizations, the owners that shared repositories,
/// and its own repositories.
pub fn add_body(view: &WorkspaceView, state: &AppState) -> Div {
    let w = &state.workbench;
    let Some(panel) = w.github.add.as_ref() else { return div() };
    let store = &view.store;
    let exists = |kind: WorkspaceKind, login: &str, account: &str| w.workspaces.iter().any(|x| x.kind == kind && x.account.as_deref() == Some(account) && x.login.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(login)));
    let row = |kind: WorkspaceKind, login: &str, note: String, account: &str| {
        let added = exists(kind, login, account);
        let add = kit::button(SharedString::from(format!("add-ws-{login}")), "Add").raised().disabled(blocked(state)).probe(format!("addWs{login}")).on_click(act(store, WorkbenchAction::AddWorkspace { kind, account: account.to_string(), login: login.to_string() }));
        div()
            .min_h(px(48.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(kit::avatar(login.to_string(), 32.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().cut().type_label().font_weight(t::WEIGHT_ROW).text_color(t::text()).child(login.to_string()))
                    .child(div().cut().type_small().text_color(t::muted()).child(note)),
            )
            .child(if added { kit::icon_tag(icons::CHECK, "Added", Tone::Good).into_any_element() } else { add.into_any_element() })
    };
    let heading = |text: &'static str| kit::small(text).mt(px(16.)).mb(px(4.));
    div()
        .when(panel.accounts.len() > 1, |d| d.child(kit::select(&view.github.add_account).label("GitHub account")))
        .when(!panel.account.is_empty() && panel.accounts.len() == 1, |d| d.child(kit::help(format!("Account: {}", panel.account))))
        .when(panel.loading, |d| d.child(div().mt(px(12.)).flex().items_center().gap(px(8.)).text_color(t::help()).child(kit::spinner(16.)).child(kit::help("Reading from GitHub"))))
        .children(inline_error(state, Spot::AddWorkspace))
        .when_some(panel.candidates.as_ref(), |d, found| {
            let account = found.account.clone();
            d.child(heading("Organizations"))
                .when(found.organizations.is_empty(), |d| d.child(kit::help("This account is in no organization.")))
                .children(found.organizations.iter().map(|o| row(WorkspaceKind::Organization, &o.login, format!("You are {} of this organization", if o.role.can_invite() { "an owner" } else { "a member" }), &account)))
                .child(heading("Owners that shared repositories with you"))
                .when(found.owners.is_empty(), |d| d.child(kit::help("No other owner shared a repository with this account.")))
                .children(found.owners.iter().map(|owner| row(WorkspaceKind::Owner, owner, "Repositories shared with you".into(), &account)))
                .child(heading("Your own account"))
                .child(row(WorkspaceKind::Owner, &account, "Your own repositories".into(), &account))
        })
}

// ---------- Settings: GitHub ----------

fn account_row(account: &AccountView) -> Div {
    let ok = matches!(account.ready, Some(Ok(())));
    div()
        .min_h(px(56.))
        .flex()
        .items_center()
        .gap(px(12.))
        .border_t_1()
        .border_color(t::divider())
        .child(kit::avatar(account.login.clone(), 32.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().cut().type_label().font_weight(t::WEIGHT_ROW).text_color(t::text()).child(account.login.clone()))
                .child(div().type_small().text_color(if ok { t::muted() } else { t::red_text() }).child(github::ready_text(&account.ready))),
        )
        .when(account.active, |d| d.child(kit::tag("Active in gh", Tone::Plain)))
        .child(if ok { kit::icon_tag(icons::CHECK, "Ready", Tone::Good) } else { kit::icon_tag(icons::WARNING, "Needs attention", Tone::Warn) })
}

/// The "GitHub" section of the settings page.
pub fn settings_section(view: &WorkspaceView, state: &AppState) -> Div {
    let g = &state.workbench.github;
    let store = &view.store;
    let connecting = g.work == Some(github::Work::Connect);
    let label = if connecting { "Connecting" } else if matches!(g.connection, Connection::Unchecked) { "Connect" } else { "Refresh" };
    let status = github::status_text(g);
    let not_signed_in = matches!(g.connection, Connection::Problem(copilot_platform::gh::GhError::NotSignedIn));
    kit::settings_card()
        .child(kit::settings_heading(
            "GitHub",
            Some("Meeting Copilot uses your gh login and stores no token. It reads when you ask, and changes something on GitHub only when you press a button that says so. The only thing kept is the login of each workspace you use."),
        ))
        .child(
            div()
                .mb(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(kit::button("github-connect", label).raised().icon(icons::GITHUB).working(connecting).disabled(blocked(state)).probe("ghConnect").on_click(act(store, WorkbenchAction::GhConnect)))
                .when(not_signed_in, |d| {
                    let store = store.clone();
                    d.child(kit::button("github-copy-login", "Copy command").link().on_click(move |_, _, cx| Store::dispatch(&store, Action::CopyText("gh auth login".into()), cx)))
                })
                .when(matches!(g.connection, Connection::Connected(_)), |d| {
                    d.child(kit::button("github-add-workspace", "Add workspace").link().disabled(blocked(state)).on_click(act(store, WorkbenchAction::OpenAddWorkspace { account: None })))
                }),
        )
        .children(status.map(|text| kit::help(text).id("github-status").mb(px(12.))))
        .when_some(match &g.connection {
            Connection::Connected(accounts) => Some(accounts.clone()),
            _ => None,
        }, |d, accounts| d.child(div().children(accounts.iter().map(account_row))))
        .children(inline_error(state, Spot::Settings))
}
