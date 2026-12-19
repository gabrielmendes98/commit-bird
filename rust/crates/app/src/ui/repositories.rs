//! The repositories of a project on GitHub: the dialog "Add from GitHub", "Refresh access" and
//! what is known about the access. Everything GitHub says is shown as plain text, and nothing
//! here writes to GitHub.
use std::collections::BTreeSet;

use copilot_core::workbench::{Project, Repository, RepositoryRole};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::Store;
use crate::github::{self, Spot};
use crate::model::AppState;
use crate::theme as t;
use crate::ui::fields;
use crate::ui::github::{act, blocked, inline_error};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::projects::add_label;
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

// ---------- what is known about the access ----------

fn role_of(repository: &Repository) -> Option<RepositoryRole> {
    repository.access.as_ref().map(|access| RepositoryRole::from_name(&access.role).unwrap_or(RepositoryRole::None))
}

/// "Write, Private": what the account may do there, and who can see it.
pub fn access_text(repository: &Repository) -> Option<String> {
    let access = repository.access.as_ref()?;
    Some(format!("{}, {}", github::role_text(role_of(repository)?), github::visibility_text(access.public)))
}

/// What to know before work is planned there: a fork is needed, or everyone can see it.
pub fn access_limits(repository: &Repository) -> Vec<&'static str> {
    let public = repository.access.as_ref().is_some_and(|access| access.public == Some(true));
    role_of(repository).and_then(github::limit_text).into_iter().chain(public.then_some(github::PUBLIC_TEXT)).collect()
}

/// When the access was read from GitHub: the oldest of the repositories.
pub fn read_at(project: &Project) -> Option<String> {
    let oldest = project.repositories.iter().filter_map(|r| r.access.as_ref()).map(|access| access.checked_at).min()?;
    chrono::DateTime::from_timestamp_millis(oldest as i64).map(|d| d.with_timezone(&chrono::Local).format("%b %-d, %H:%M").to_string())
}

// ---------- in the card of a project ----------

/// "Refresh access", for a project of a GitHub workspace.
pub fn refresh_button(state: &AppState, project: &Project, store: &Entity<Store>) -> Option<kit::IconButton> {
    let w = &state.workbench;
    (!w.is_personal()).then(|| {
        kit::icon_button("refresh-access", icons::REFRESH, "Refresh access")
            .line("Reads from GitHub what your account may do.")
            .working(w.github.work == Some(github::Work::Refresh))
            .disabled(blocked(state))
            .probe("refreshAccess")
            .on_click(act(store, WorkbenchAction::RefreshAccess { project: project.id.clone() }))
    })
}

/// "Add from GitHub", for a project of a GitHub workspace.
pub fn list_button(state: &AppState, project: &Project, store: &Entity<Store>) -> Option<kit::Button> {
    let w = &state.workbench;
    (!w.is_personal()).then(|| {
        kit::button("add-from-github", "Add from GitHub")
            .raised()
            .icon(icons::GITHUB)
            .working(w.github.work == Some(github::Work::Repositories))
            .disabled(blocked(state) || w.github.list.is_some())
            .probe("addFromGithub")
            .on_click(act(store, WorkbenchAction::OpenRepositoryList { project: project.id.clone() }))
    })
}

/// Why the last read failed.
pub fn errors(state: &AppState) -> Vec<Div> {
    let spots = if state.workbench.is_personal() { vec![] } else { vec![Spot::Repositories, Spot::Refresh] };
    spots.into_iter().filter_map(|spot| inline_error(state, spot)).collect()
}

// ---------- "Add from GitHub" ----------

/// Rows with a tick, which scroll when there are many.
pub fn tick_list(id: &'static str, handle: &ScrollHandle, rows: Vec<Div>) -> Div {
    div().relative().child(div().id(id).max_h(px(320.)).overflow_y_scroll().track_scroll(handle).flex().flex_col().gap(px(16.)).pr(px(16.)).children(rows)).child(kit::scrollbar(id.into(), handle))
}

/// The dialog stands for the list that was read.
pub fn list_dialog(state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let open = state.workbench.github.list.is_some() && !state.focus_active();
    let entity = cx.entity();
    kit::dialog_when(open, "github-repositories", window, cx, move |_, cx| {
        let view = entity.read(cx);
        let state = &view.store.read(cx).state;
        let w = &state.workbench;
        let dialog = kit::dialog("Add from GitHub");
        let Some((panel, project)) = w.github.list.as_ref().and_then(|panel| Some((panel, w.project(&panel.project)?))) else { return dialog };
        let picked = &view.github.repositories.picked;
        let chosen: Vec<github::RepoRow> = panel.rows.iter().filter(|r| picked.contains(&r.full_name.to_lowercase())).cloned().collect();
        let add = {
            let (store, project, rows) = (view.store.clone(), project.id.clone(), chosen.clone());
            let found = w.found.as_ref().map(|f| f.to_vec()).unwrap_or_default();
            move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                act(&store, WorkbenchAction::AddGithub { project: project.clone(), rows: rows.clone(), found: found.clone() })(event, window, cx);
                act(&store, WorkbenchAction::CloseRepositoryList)(event, window, cx)
            }
        };
        let close = act(&view.store, WorkbenchAction::CloseRepositoryList);
        dialog
            .sentence(format!("The repositories {} can reach, for {}. Nothing is changed on GitHub.", w.active().account.unwrap_or_else(|| "your account".into()), one_line(&project.name)))
            .body(list_body(view, state, panel, project, &entity, cx))
            .on_close(move |window, cx| close(&ClickEvent::default(), window, cx))
            .action(kit::button("add-github-repositories", add_label(chosen.len())).primary().disabled(chosen.is_empty()).probe("addGithubRepositories").on_click(add))
    });
}

fn list_body(view: &WorkspaceView, state: &AppState, panel: &github::RepoPanel, project: &Project, entity: &Entity<WorkspaceView>, cx: &App) -> Div {
    let this = &view.github.repositories;
    let search = fields::input_value(&this.search, cx).trim().to_lowercase();
    let rows: Vec<Div> = panel
        .rows
        .iter()
        .filter(|r| search.is_empty() || r.full_name.to_lowercase().contains(&search))
        .map(|row| {
            let key = row.full_name.to_lowercase();
            let added = project.repositories.iter().any(|r| r.github.as_deref().is_some_and(|g| g.eq_ignore_ascii_case(&row.full_name)));
            let on = added || this.picked.contains(&key);
            let mut about = format!("{}, {}", github::role_text(row.role), github::visibility_text(row.public));
            if let Some(limit) = github::limit_text(row.role) {
                about = format!("{about}. {limit}");
            }
            if added {
                about = format!("In this project. {about}");
            }
            let e = entity.clone();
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
                .when(row.public == Some(true), |d| d.child(kit::small(github::PUBLIC_TEXT).pl(px(28.)).text_color(t::yellow())))
        })
        .collect();
    let nothing = if panel.loading {
        Some("Reading from GitHub.")
    } else if panel.rows.is_empty() {
        Some("Your account can see no repositories of this workspace.")
    } else if rows.is_empty() {
        Some("No repository matches the search.")
    } else {
        None
    };
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(kit::search_field(&this.search))
        .children(inline_error(state, Spot::Repositories))
        .children(nothing.map(kit::help))
        .when(!rows.is_empty(), |d| d.child(tick_list("github-repositories", &this.list_scroll, rows)))
        .when(panel.more, |d| d.child(kit::banner(Tone::Warn, format!("Your account can reach more than the {} repositories read here. Search only covers these. Add others by their address.", panel.rows.len()))))
}
