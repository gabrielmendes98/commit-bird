//! The repositories of a project on GitHub: "Add from GitHub", "Refresh access" and what is
//! known about the access. Everything GitHub says is shown as plain text, and nothing here
//! writes to GitHub.
use std::collections::BTreeSet;

use copilot_core::workbench::Repository;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::github::{self, Spot};
use crate::model::AppState;
use crate::theme as t;
use crate::ui::fields;
use crate::ui::github::{act, blocked, inline_error};
use crate::ui::kit::{self, icons};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, WorkbenchState, one_line};

pub struct RepositoriesView {
    search: Entity<InputState>,
    /// Repositories of the list ticked to be added, by lower-case `owner/name`.
    picked: BTreeSet<String>,
    list_scroll: ScrollHandle,
}

impl RepositoriesView {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self { search: fields::new_input("", "Search these repositories", false, window, cx), picked: BTreeSet::new(), list_scroll: ScrollHandle::new() }
    }

    pub fn subscriptions(&self, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Vec<Subscription> {
        vec![cx.subscribe_in(&self.search, window, |_, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })]
    }

    /// What was ticked and is gone, or added, is no longer ticked.
    pub fn follow(&mut self, w: &WorkbenchState) {
        match &w.github.list {
            Some(list) => self.picked.retain(|name| list.rows.iter().any(|r| r.full_name.to_lowercase() == *name)),
            None => self.picked.clear(),
        }
    }
}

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
    let search = fields::input_value(&view.github.repositories.search, cx).trim().to_lowercase();
    let list = open.map(|panel| {
        let rows: Vec<&github::RepoRow> = panel.rows.iter().filter(|r| search.is_empty() || r.full_name.to_lowercase().contains(&search)).collect();
        let present = |full: &str| project.repositories.iter().any(|r| r.github.as_deref().is_some_and(|g| g.eq_ignore_ascii_case(full)));
        let items = rows.iter().map(|row| {
            let key = row.full_name.to_lowercase();
            let added = present(&row.full_name);
            let on = added || view.github.repositories.picked.contains(&key);
            let e = entity.clone();
            let mut about = format!("{}, {}", github::visibility_text(row.public), github::role_text(row.role));
            if let Some(limit) = github::limit_text(row.role) {
                about = format!("{about}. {limit}");
            }
            if added {
                about = format!("In this project. {about}");
            }
            div()
                .flex_none()
                .child(kit::checkbox(SharedString::from(format!("gh-repo-{}", row.full_name)), on, one_line(&row.full_name)).help(about).disabled(added).on_change(move |_, _, cx| {
                    e.update(cx, |v, cx| {
                        if !v.github.repositories.picked.remove(&key) {
                            v.github.repositories.picked.insert(key.clone());
                        }
                        cx.notify();
                    })
                }))
                .when(row.public == Some(true), |d| d.child(kit::help(github::PUBLIC_TEXT).pl(px(28.)).text_color(t::yellow())))
        });
        let chosen: Vec<github::RepoRow> = panel.rows.iter().filter(|r| view.github.repositories.picked.contains(&r.full_name.to_lowercase())).cloned().collect();
        let label = if chosen.is_empty() { "Add selected".to_string() } else { format!("Add selected ({})", chosen.len()) };
        let found = w.found.as_ref().map(|f| f.to_vec()).unwrap_or_default();
        let line = |text: String| kit::help(text).mt(px(12.));
        div()
            .mt(px(16.))
            .child(kit::search_field(&view.github.repositories.search))
            .when(panel.loading, |d| d.child(line("Reading from GitHub".into())))
            .when(!panel.loading && panel.rows.is_empty(), |d| d.child(line("Your account can see no repositories of this workspace.".into())))
            .when(!panel.loading && !panel.rows.is_empty() && rows.is_empty(), |d| d.child(line("No repository matches the search.".into())))
            .child(div().id("github-repositories").mt(px(12.)).flex().flex_col().gap(px(12.)).max_h(px(280.)).overflow_y_scroll().track_scroll(&view.github.repositories.list_scroll).children(items))
            .when(panel.more, |d| d.child(line(format!("More repositories exist than the {} read here. Search only covers what is listed.", panel.rows.len())).text_color(t::yellow())))
            .child(
                div()
                    .mt(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(kit::button("add-github-repositories", label).primary().disabled(chosen.is_empty()).on_click(act(store, WorkbenchAction::AddGithub { project: project.id.clone(), rows: chosen, found })))
                    .child(kit::button("close-github-repositories", "Close").link().on_click(act(store, WorkbenchAction::CloseRepositoryList))),
            )
    });
    let listing = g.work == Some(github::Work::Repositories);
    Some(
        kit::settings_card()
            .mt(px(16.))
            .child(kit::section_title("From GitHub"))
            .child(kit::help("Reads the repositories this account can reach. GitHub decides what it may do, and nothing is changed there.").mt(px(4.)).mb(px(12.)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(kit::button("add-from-github", "Add from GitHub").raised().icon(icons::GITHUB).working(listing).disabled(blocked(state) || open.is_some()).probe("addFromGithub").on_click(act(store, WorkbenchAction::OpenRepositoryList { project: project.id.clone() })))
                    .child(kit::button("refresh-access", "Refresh access").raised().icon(icons::REFRESH).working(reading).disabled(blocked(state)).probe("refreshAccess").on_click(act(store, WorkbenchAction::RefreshAccess { project: project.id.clone() }))),
            )
            .children(inline_error(state, Spot::Repositories))
            .children(inline_error(state, Spot::Refresh))
            .children(list),
    )
}
