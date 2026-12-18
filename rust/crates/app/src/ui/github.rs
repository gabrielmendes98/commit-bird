//! Workspaces and GitHub in the pages: the switcher on Board and Projects, "Add workspace",
//! the GitHub section of Settings, "Add from GitHub", and the workspace of a saved meeting.
//! Everything GitHub says is shown as plain text. Nothing here writes to GitHub (the People
//! section is `ui::people`).
use std::collections::BTreeSet;

use copilot_core::workbench::{Repository, Workspace, WorkspaceKind};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::SelectEvent;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::github::{self, AccountView, Connection, Spot};
use crate::model::AppState;
use crate::theme as t;
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::kit;
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, WorkbenchState, one_line};

pub struct GithubView {
    switcher: SelectBox,
    add_account: SelectBox,
    pub meeting_workspace: SelectBox,
    search: Entity<InputState>,
    /// Repositories of the list ticked to be added, by lower-case `owner/name`.
    picked: BTreeSet<String>,
    list_scroll: ScrollHandle,
}

fn workspaces(w: &WorkbenchState) -> Vec<Workspace> {
    if w.workspaces.is_empty() { vec![Workspace::personal()] } else { w.workspaces.to_vec() }
}

/// The choices of a workspace select, Personal first.
pub fn workspace_options(w: &WorkbenchState) -> Vec<Opt> {
    workspaces(w).iter().map(|x| Opt::new(x.id.clone(), github::workspace_label(x))).collect()
}

fn active_id(w: &WorkbenchState) -> String {
    w.active().id
}

fn account_options(accounts: &[String]) -> Vec<Opt> {
    accounts.iter().map(|a| Opt::new(a.clone(), a.clone())).collect()
}

impl GithubView {
    pub fn new(state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        let w = &state.workbench;
        let add = w.github.add.as_ref();
        Self {
            switcher: fields::new_select(workspace_options(w), &active_id(w), window, cx),
            add_account: fields::new_select(add.map(|p| account_options(&p.accounts)).unwrap_or_default(), add.map(|p| p.account.as_str()).unwrap_or(""), window, cx),
            meeting_workspace: fields::new_select(workspace_options(w), PERSONAL, window, cx),
            search: fields::new_input("", "Search these repositories", false, window, cx),
            picked: BTreeSet::new(),
            list_scroll: ScrollHandle::new(),
        }
    }

    pub fn subscriptions(&self, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Vec<Subscription> {
        vec![
            cx.subscribe_in(&self.switcher, window, |this, select, _: &SelectEvent<Vec<Opt>>, _, cx| {
                let id = fields::select_value(select, cx);
                if !id.is_empty() && id != active_id(&this.store.read(cx).state.workbench) {
                    send(&this.store, WorkbenchAction::SelectWorkspace(id), cx);
                }
            }),
            cx.subscribe_in(&self.add_account, window, |this, select, _: &SelectEvent<Vec<Opt>>, _, cx| {
                let account = fields::select_value(select, cx);
                let current = this.store.read(cx).state.workbench.github.add.as_ref().map(|p| p.account.clone());
                if !account.is_empty() && current.as_deref() != Some(account.as_str()) {
                    send(&this.store, WorkbenchAction::OpenAddWorkspace { account: Some(account) }, cx);
                }
            }),
            cx.subscribe_in(&self.meeting_workspace, window, |this, select, _: &SelectEvent<Vec<Opt>>, window, cx| change_meeting_workspace(this, select, window, cx)),
            cx.subscribe_in(&self.search, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ]
    }
}

const PERSONAL: &str = copilot_core::workbench::PERSONAL_WORKSPACE;

fn send(store: &Entity<Store>, action: WorkbenchAction, cx: &mut App) {
    Store::dispatch(store, Action::Workbench(action), cx);
}

fn act(store: &Entity<Store>, action: WorkbenchAction) -> kit::Click {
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
    let message = format!("This meeting has {count}. They stay in their workspace and are not moved. Change the workspace for new tickets?");
    let answer = window.prompt(PromptLevel::Warning, "Meeting Copilot", Some(message.as_str()), &["OK", "Cancel"], cx);
    cx.spawn_in(window, async move |this, cx| {
        if answer.await == Ok(0) {
            cx.update(|_, cx| set(true, cx)).ok();
        } else {
            // Back to what is stored.
            let _ = this.update_in(cx, reload);
        }
    })
    .detach();
}

/// Follows a change of the stored workspaces and of the panels.
pub fn reload(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let w = v.store.read(cx).state.workbench.clone();
    let options = workspace_options(&w);
    fields::set_select(&v.github.switcher, Some(options.clone()), &active_id(&w), window, cx);
    let meeting = selected_meeting_workspace(v, &w);
    fields::set_select(&v.github.meeting_workspace, Some(options), &meeting, window, cx);
    if let Some(panel) = &w.github.add {
        fields::set_select(&v.github.add_account, Some(account_options(&panel.accounts)), &panel.account, window, cx);
    }
    // What was ticked and is gone, or added, is no longer ticked.
    if let Some(list) = &w.github.list {
        v.github.picked.retain(|name| list.rows.iter().any(|r| r.full_name.to_lowercase() == *name));
    } else {
        v.github.picked.clear();
    }
    cx.notify();
}

fn inline_error(state: &AppState, spot: Spot) -> Option<Div> {
    state.workbench.github.errors.get(&spot).map(|text| div().mt(px(10.)).text_size(px(12.)).line_height(relative(1.5)).text_color(t::danger_text()).child(text.clone()))
}

pub(crate) fn blocked(state: &AppState) -> bool {
    state.workbench.github.work.is_some() || state.focus_active()
}

pub(crate) fn tag(text: &str) -> Div {
    div().flex_none().text_size(px(11.)).border_1().border_color(t::secondary_border()).bg(t::count_bg()).text_color(t::count_text()).rounded(px(6.)).px(px(7.)).py(px(3.)).child(text.to_string())
}

// ---------- the switcher on Board and Projects ----------

/// Which workspace is shown, how to change it, and "Add workspace".
pub fn switcher_bar(view: &WorkspaceView, state: &AppState, _cx: &mut Context<WorkspaceView>) -> Div {
    let w = &state.workbench;
    let store = &view.store;
    let active = w.active();
    let remove = {
        let store = store.clone();
        let id = active.id.clone();
        kit::confirm(format!("Remove the workspace {}? Its projects and tickets must be moved or deleted first, and nothing changes on GitHub.", github::workspace_label(&active)), move |cx| send(&store, WorkbenchAction::RemoveWorkspace(id.clone()), cx))
    };
    let adding = w.github.add.is_some();
    let open_add = if adding {
        act(store, WorkbenchAction::CloseAddWorkspace)
    } else {
        act(store, WorkbenchAction::OpenAddWorkspace { account: active.account.clone() })
    };
    div()
        .mb(px(20.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(div().w(px(250.)).flex_none().child(fields::select_el(&view.github.switcher)).relative().child(probe("workspaceSwitcher")))
                .child(kit::secondary_button("add-workspace", if adding { "Close" } else { "Add workspace" }, None, !adding && blocked(state), open_add).relative().child(probe("addWorkspace")))
                .when(active.kind != WorkspaceKind::Personal, |d| d.child(kit::danger_button("remove-workspace", "Remove", false, false, remove)))
                .child(div().id("workspace-line").flex_1().min_w_0().truncate().text_size(px(12.)).text_color(t::muted()).text_right().child(github::workspace_line(&active))),
        )
        .children(add_panel(view, state))
}

/// Organizations, owners that shared repositories, and the own account.
fn add_panel(view: &WorkspaceView, state: &AppState) -> Option<Div> {
    let w = &state.workbench;
    let panel = w.github.add.as_ref()?;
    let store = &view.store;
    let exists = |kind: WorkspaceKind, login: &str, account: &str| w.workspaces.iter().any(|x| x.kind == kind && x.account.as_deref() == Some(account) && x.login.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(login)));
    let row = |kind: WorkspaceKind, login: &str, note: String, account: &str| {
        let added = exists(kind, login, account);
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .bg(t::file_row())
            .border_1()
            .border_color(t::line())
            .rounded(px(10.))
            .px(px(15.))
            .py(px(10.))
            .mb(px(8.))
            .child(div().flex_1().min_w_0().child(div().text_size(px(12.)).font_weight(FontWeight(550.)).truncate().child(login.to_string())).child(div().mt(px(3.)).text_size(px(11.)).text_color(t::muted()).child(note)))
            .child(if added {
                tag("Added").into_any_element()
            } else {
                kit::secondary_button(SharedString::from(format!("add-ws-{login}")), "Add", None, blocked(state), act(store, WorkbenchAction::AddWorkspace { kind, account: account.to_string(), login: login.to_string() })).px(px(11.)).py(px(6.)).into_any_element()
            })
    };
    let heading = |text: &str| div().mt(px(14.)).mb(px(8.)).text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(t::label_small()).child(text.to_string());
    let body = div().when_some(panel.candidates.as_ref(), |d, found| {
        let account = found.account.clone();
        d.child(heading("Organizations"))
            .when(found.organizations.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(t::muted()).child("This account is in no organization.")))
            .children(found.organizations.iter().map(|o| row(WorkspaceKind::Organization, &o.login, format!("You are {} of this organization", if o.role.can_invite() { "an owner" } else { "a member" }), &account)))
            .child(heading("Owners that shared repositories with you"))
            .when(found.owners.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(t::muted()).child("No other owner shared a repository with this account.")))
            .children(found.owners.iter().map(|owner| row(WorkspaceKind::Owner, owner, "Repositories shared with you".into(), &account)))
            .child(heading("Your own account"))
            .child(row(WorkspaceKind::Owner, &account, "Your own repositories".into(), &account))
    });
    Some(
        kit::settings_card()
            .mt(px(18.))
            .mb(px(0.))
            .child(kit::settings_heading_tight("Add workspace", Some("Choose where projects and tickets live. Meeting Copilot reads your GitHub accounts from the GitHub CLI. Adding one never signs you in, switches accounts or changes anything on GitHub.")))
            .when(panel.accounts.len() > 1, |d| d.child(kit::field("GitHub account", fields::select_el(&view.github.add_account)).w(px(300.)).mb(px(8.))))
            .when(!panel.account.is_empty() && panel.accounts.len() == 1, |d| d.child(div().mb(px(4.)).text_size(px(12.)).text_color(t::secondary_text()).child(format!("Account: {}", panel.account))))
            .when(panel.loading, |d| d.child(div().text_size(px(12.)).text_color(t::muted()).child("Reading from GitHub…")))
            .children(inline_error(state, Spot::AddWorkspace))
            .child(body),
    )
}

// ---------- Settings: GitHub ----------

fn account_row(account: &AccountView) -> Div {
    let ok = matches!(account.ready, Some(Ok(())));
    div()
        .flex()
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
                .child(div().text_size(px(12.)).font_weight(FontWeight(550.)).truncate().child(account.login.clone()))
                .child(div().mt(px(3.)).text_size(px(11.)).line_height(relative(1.5)).text_color(if ok { t::muted() } else { t::danger_text() }).child(github::ready_text(&account.ready))),
        )
        .when(account.active, |d| d.child(tag("Active in gh")))
        .child(div().flex_none().w(px(70.)).flex().justify_end().child(tag(if ok { "✓ Ready" } else { "! Needs attention" })))
}

/// The "GitHub" section of the settings page.
pub fn settings_section(view: &WorkspaceView, state: &AppState) -> Div {
    let g = &state.workbench.github;
    let store = &view.store;
    let connecting = g.work == Some(github::Work::Connect);
    let label = if connecting { "Connecting…" } else if matches!(g.connection, Connection::Unchecked) { "Connect" } else { "Refresh" };
    let status = github::status_text(g);
    let not_signed_in = matches!(g.connection, Connection::Problem(copilot_platform::gh::GhError::NotSignedIn));
    kit::settings_card()
        .child(kit::settings_heading(
            "GitHub",
            Some("Meeting Copilot uses your gh login and stores no token. It reads when you ask, and changes something on GitHub only when you press a button that says so. The only thing kept is the login of each workspace you use."),
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .mb(px(14.))
                .child(kit::secondary_button("github-connect", label, None, blocked(state), act(store, WorkbenchAction::GhConnect)).relative().child(probe("ghConnect")))
                .when(not_signed_in, |d| d.child(kit::text_button("github-copy-login", "Copy command", None, false, Box::new({
                    let store = store.clone();
                    move |_, _, cx| Store::dispatch(&store, Action::CopyText("gh auth login".into()), cx)
                }))))
                .when(matches!(g.connection, Connection::Connected(_)), |d| d.child(kit::text_button("github-add-workspace", "Add workspace", None, blocked(state), act(store, WorkbenchAction::OpenAddWorkspace { account: None })))),
        )
        .children(status.map(|text| div().id("github-status").mb(px(10.)).text_size(px(12.)).line_height(relative(1.6)).text_color(t::secondary_text()).child(text)))
        .when_some(match &g.connection {
            Connection::Connected(accounts) => Some(accounts.clone()),
            _ => None,
        }, |d, accounts| d.child(div().children(accounts.iter().map(account_row))))
        .children(inline_error(state, Spot::Settings))
        .when(g.add.is_some() && state.page == crate::model::Page::Settings, |d| d.children(add_panel(view, state)))
}

// ---------- Projects: repositories from GitHub ----------

fn checked_at(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64).map(|d| d.with_timezone(&chrono::Local).format("%b %-d, %H:%M").to_string()).unwrap_or_default()
}

/// What is cached about the account's access to a repository, in words.
pub fn access_lines(repository: &Repository) -> Vec<String> {
    use copilot_core::workbench::RepositoryRole;
    let Some(access) = &repository.access else { return Vec::new() };
    let role = RepositoryRole::from_name(&access.role).unwrap_or(RepositoryRole::None);
    let mut lines = vec![format!("{} · {} · read from GitHub {}", github::role_text(role), github::visibility_text(access.public), checked_at(access.checked_at))];
    lines.extend(github::limit_text(role).map(str::to_string));
    if access.public == Some(true) {
        lines.push(github::PUBLIC_TEXT.to_string());
    }
    lines
}

/// "Add from GitHub", "Refresh access" and the list, for a project of a GitHub workspace.
pub fn repositories_card(view: &WorkspaceView, state: &AppState, project: &copilot_core::workbench::Project, entity: &Entity<WorkspaceView>, cx: &App) -> Option<Div> {
    let w = &state.workbench;
    if w.is_personal() {
        return None;
    }
    let g = &w.github;
    let store = &view.store;
    let open = g.list.as_ref().filter(|l| l.project == project.id);
    let reading = g.work == Some(github::Work::Refresh);
    let search = fields::input_value(&view.github.search, cx).trim().to_lowercase();
    let list = open.map(|panel| {
        let rows: Vec<&github::RepoRow> = panel.rows.iter().filter(|r| search.is_empty() || r.full_name.to_lowercase().contains(&search)).collect();
        let present = |full: &str| project.repositories.iter().any(|r| r.github.as_deref().is_some_and(|g| g.eq_ignore_ascii_case(full)));
        let items = rows.iter().map(|row| {
            let key = row.full_name.to_lowercase();
            let added = present(&row.full_name);
            let on = added || view.github.picked.contains(&key);
            let (e, k) = (entity.clone(), key.clone());
            div()
                .id(SharedString::from(format!("gh-repo-{}", row.full_name)))
                .flex()
                .flex_none()
                .items_start()
                .gap(px(10.))
                .py(px(8.))
                .when(added, |d| d.opacity(0.55))
                .when(!added, |d| {
                    d.cursor_pointer().on_click(move |_, _, cx| {
                        e.update(cx, |v, cx| {
                            if !v.github.picked.remove(&k) {
                                v.github.picked.insert(k.clone());
                            }
                            cx.notify();
                        })
                    })
                })
                .child(kit::checkbox_square(on, 13.).flex_none().mt(px(2.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(12.)).text_color(t::inline_check()).truncate().child(one_line(&row.full_name)))
                        .child(div().mt(px(2.)).text_size(px(11.)).text_color(t::muted()).child(format!("{} · {}", github::visibility_text(row.public), github::role_text(row.role))))
                        .children(github::limit_text(row.role).map(|text| div().mt(px(2.)).text_size(px(11.)).text_color(t::muted()).child(text)))
                        .when(row.public == Some(true), |d| d.child(div().mt(px(2.)).text_size(px(11.)).text_color(t::warning_text()).child(github::PUBLIC_TEXT))),
                )
                .when(added, |d| d.child(div().flex_none().text_size(px(10.)).text_color(t::muted()).child("In this project")))
        });
        let chosen: Vec<github::RepoRow> = panel.rows.iter().filter(|r| view.github.picked.contains(&r.full_name.to_lowercase())).cloned().collect();
        let label = if chosen.is_empty() { "Add selected".to_string() } else { format!("Add selected ({})", chosen.len()) };
        let found = w.found.as_ref().map(|f| f.to_vec()).unwrap_or_default();
        div()
            .mt(px(14.))
            .child(fields::input_el(&view.github.search))
            .when(panel.loading, |d| d.child(div().mt(px(10.)).text_size(px(12.)).text_color(t::muted()).child("Reading from GitHub…")))
            .when(!panel.loading && panel.rows.is_empty(), |d| d.child(div().mt(px(10.)).text_size(px(12.)).text_color(t::muted()).child("Your account can see no repositories of this workspace.")))
            .when(!panel.loading && !panel.rows.is_empty() && rows.is_empty(), |d| d.child(div().mt(px(10.)).text_size(px(12.)).text_color(t::muted()).child("No repository matches the search.")))
            .child(div().id("github-repositories").mt(px(6.)).flex().flex_col().max_h(px(280.)).overflow_y_scroll().track_scroll(&view.github.list_scroll).children(items))
            .when(panel.more, |d| d.child(div().mt(px(8.)).text_size(px(11.)).text_color(t::warning_text()).child(format!("More repositories exist than the {} read here. Search only covers what is listed.", panel.rows.len()))))
            .child(
                div()
                    .mt(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(kit::primary_button("add-github-repositories", label, None, chosen.is_empty(), act(store, WorkbenchAction::AddGithub { project: project.id.clone(), rows: chosen, found })))
                    .child(kit::text_button("close-github-repositories", "Close", None, false, act(store, WorkbenchAction::CloseRepositoryList))),
            )
    });
    Some(
        kit::settings_card()
            .mt(px(18.))
            .child(div().mb(px(9.)).text_size(px(12.)).font_weight(FontWeight::MEDIUM).child("From GitHub"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(kit::secondary_button("add-from-github", if g.work == Some(github::Work::Repositories) { "Reading…" } else { "Add from GitHub" }, None, blocked(state) || open.is_some(), act(store, WorkbenchAction::OpenRepositoryList { project: project.id.clone() })).relative().child(probe("addFromGithub")))
                    .child(kit::secondary_button("refresh-access", if reading { "Reading…" } else { "Refresh access" }, None, blocked(state), act(store, WorkbenchAction::RefreshAccess { project: project.id.clone() })).relative().child(probe("refreshAccess")))
                    .child(div().flex_1().min_w_0().text_size(px(11.)).text_color(t::muted()).child("Reads the repositories this account can reach. GitHub decides what it may do, and nothing is changed there.")),
            )
            .children(inline_error(state, Spot::Repositories))
            .children(inline_error(state, Spot::Refresh))
            .children(list),
    )
}
