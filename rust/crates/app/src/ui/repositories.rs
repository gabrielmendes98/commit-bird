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
use crate::ui::shared::ago;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, WorkbenchState, now_ms, one_line};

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

/// The same as a tag. A public repository says in the tooltip what that means for the work.
pub fn access_tag(repository: &Repository) -> Option<AnyElement> {
    let tag = kit::tag(access_text(repository)?, Tone::Plain);
    let public = repository.access.as_ref().is_some_and(|access| access.public == Some(true));
    Some(if public { public_tip(tag, &repository.id) } else { tag.into_any_element() })
}

fn public_tip(tag: Div, key: &str) -> AnyElement {
    let id = ElementId::from(SharedString::from(format!("public-{key}")));
    kit::with_tip(tag.id(id.clone()), id, github::PUBLIC_TEXT).into_any_element()
}

/// What the account may not do there, when work is planned: a fork is needed, or no access.
pub fn access_limit(repository: &Repository) -> Option<&'static str> {
    role_of(repository).and_then(github::limit_text)
}

/// "Read 2 min ago": when the access was read from GitHub, the oldest of the repositories.
pub fn read_line(project: &Project) -> Option<String> {
    let oldest = project.repositories.iter().filter_map(|r| r.access.as_ref()).map(|access| access.checked_at).min()?;
    Some(format!("Read {}", ago(now_ms(), oldest)))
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

/// Every row of a list to tick is as high as the others, with one line or two, so that the names
/// stand in even steps.
const TICK_ROW: Pixels = px(44.);

/// One row: the tick with its words, a line of warning below them, and grey tags at the right.
/// Long words end in dots.
pub fn tick_row(tick: kit::Checkbox, warning: Option<&'static str>, tags: Vec<AnyElement>) -> Div {
    div()
        .flex_none()
        .h(TICK_ROW)
        .pt(px(3.))
        .flex()
        .items_start()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(tick)
                // In line with the words.
                .children(warning.map(|text| kit::small(text).pl(px(28.)).text_color(t::yellow()))),
        )
        .child(div().flex_none().flex().gap(px(4.)).children(tags))
}

/// Rows with a tick, which scroll when there are more than seven.
pub fn tick_list(id: &'static str, handle: &ScrollHandle, rows: Vec<Div>) -> Div {
    let bar = if rows.len() > 7 { px(16.) } else { px(0.) };
    // The ring of the keyboard is wider than a tick.
    div().relative().child(div().id(id).max_h(TICK_ROW * 7.).overflow_y_scroll().track_scroll(handle).flex().flex_col().pl(px(4.)).ml(px(-4.)).pr(bar).children(rows)).child(kit::scrollbar(id.into(), handle))
}

/// For a repository that the project has already.
pub fn added_tag(added: bool) -> Option<AnyElement> {
    added.then(|| kit::tag("In this project", Tone::Plain).into_any_element())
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
            let seen = kit::tag(github::visibility_text(row.public), Tone::Plain);
            let seen = if row.public == Some(true) { public_tip(seen, &row.full_name) } else { seen.into_any_element() };
            let tags = added_tag(added).into_iter().chain([kit::tag(github::role_text(row.role), Tone::Plain).into_any_element(), seen]).collect();
            let e = entity.clone();
            let tick = kit::checkbox(SharedString::from(format!("gh-repo-{}", row.full_name)), on, one_line(&row.full_name)).disabled(added).on_change(move |_, _, cx| {
                e.update(cx, |v, cx| {
                    if !v.github.repositories.picked.remove(&key) {
                        v.github.repositories.picked.insert(key.clone());
                    }
                    cx.notify();
                })
            });
            tick_row(tick, github::limit_text(row.role), tags)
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
