//! The repositories of a project on GitHub: the dialog "Add from GitHub", "Refresh access" and
//! what is known about the access. Everything GitHub says is shown as plain text, and nothing
//! here writes to GitHub.
use std::collections::BTreeSet;

use commit_bird_core::workbench::{Project, Repository, RepositoryRole};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::Store;
use crate::github::{self, Spot};
use crate::model::AppState;
use crate::ui::fields;
use crate::ui::github::{act, blocked, inline_error};
use crate::ui::kit::{self, icons};
use crate::ui::projects::{add_label, to_address};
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

/// "Write" and "Private": what the account may do there, and who can see it. A public repository says
/// in the tooltip what that means for the work.
pub fn access_tags(repository: &Repository) -> Vec<AnyElement> {
    let (Some(access), Some(role)) = (repository.access.as_ref(), role_of(repository)) else { return vec![] };
    tags_of(role, access.public, &repository.id)
}

fn tags_of(role: RepositoryRole, public: Option<bool>, key: &str) -> Vec<AnyElement> {
    let seen = kit::quiet_tag(github::visibility_text(public));
    let seen = if public == Some(true) { public_tip(seen, key) } else { seen.into_any_element() };
    vec![kit::quiet_tag(github::role_text(role)).into_any_element(), seen]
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

/// A row is as high as its words: one line, or one with a note below it.
const TICK_ROW: Pixels = px(32.);
const TICK_NOTE: Pixels = px(18.);
/// A longer list scrolls.
const LIST_MAX: Pixels = px(300.);

pub struct TickRow {
    el: Div,
    height: Pixels,
}

/// One row: the tick with its words, a grey note below them, and grey tags at the right. Long words
/// end in dots.
pub fn tick_row(tick: kit::Checkbox, note: Option<String>, tags: Vec<AnyElement>) -> TickRow {
    row(tick.into_any_element(), note, tags)
}

/// A repository that the project has already: ticked, and nothing to change. `key`: its own in the list.
pub fn added_row(key: &str, name: String, note: Option<String>, mut tags: Vec<AnyElement>) -> TickRow {
    tags.insert(0, kit::quiet_tag("In this project").into_any_element());
    row(kit::checkbox(SharedString::from(format!("added-{key}")), true, name).disabled(true).into_any_element(), note, tags)
}

fn row(words: AnyElement, note: Option<String>, tags: Vec<AnyElement>) -> TickRow {
    let height = if note.is_some() { TICK_ROW + TICK_NOTE } else { TICK_ROW };
    let words = div().flex_1().min_w_0().whitespace_nowrap().text_ellipsis().child(words).children(note.map(|text| kit::small(text).pl(px(28.))));
    TickRow { el: div().flex_none().h(height).py(px(6.)).flex().items_start().gap(px(12.)).child(words).child(div().flex_none().flex().gap(px(4.)).children(tags)), height }
}

/// Rows with a tick, which scroll when there are many.
pub fn tick_list(id: &'static str, handle: &ScrollHandle, rows: Vec<TickRow>) -> Div {
    let long = rows.iter().fold(px(0.), |sum, row| sum + row.height) > LIST_MAX;
    let bar = if long { px(16.) } else { px(0.) };
    let rows = rows.into_iter().map(|row| row.el);
    // The ring of the keyboard is wider than a tick.
    div().relative().child(div().id(id).max_h(LIST_MAX).overflow_y_scroll().track_scroll(handle).flex().flex_col().pl(px(4.)).ml(px(-4.)).pr(bar).children(rows)).child(kit::scrollbar(id.into(), handle))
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
            .sentence(format!("Repositories {} can reach, for {}.", w.active().account.unwrap_or_else(|| "your account".into()), one_line(&project.name)))
            .body(list_body(view, state, panel, project, &entity, cx))
            .room(LIST_MAX + px(100.))
            .on_close(move |window, cx| close(&ClickEvent::default(), window, cx))
            .action(kit::button("add-github-repositories", add_label(chosen.len())).primary().disabled(chosen.is_empty()).probe("addGithubRepositories").on_click(add))
    });
}

fn list_body(view: &WorkspaceView, state: &AppState, panel: &github::RepoPanel, project: &Project, entity: &Entity<WorkspaceView>, cx: &App) -> Div {
    let this = &view.github.repositories;
    let search = fields::input_value(&this.search, cx).trim().to_lowercase();
    let rows: Vec<TickRow> = panel
        .rows
        .iter()
        .filter(|r| search.is_empty() || r.full_name.to_lowercase().contains(&search))
        .map(|row| {
            let key = row.full_name.to_lowercase();
            let tags = tags_of(row.role, row.public, &row.full_name);
            let note = github::limit_text(row.role).map(str::to_string);
            if project.repositories.iter().any(|r| r.github.as_deref().is_some_and(|g| g.eq_ignore_ascii_case(&row.full_name))) {
                return added_row(&key, one_line(&row.full_name), note, tags);
            }
            let e = entity.clone();
            let tick = kit::checkbox(SharedString::from(format!("gh-repo-{}", row.full_name)), this.picked.contains(&key), one_line(&row.full_name)).probe(format!("tick{}", row.full_name)).on_change(move |_, _, cx| {
                e.update(cx, |v, cx| {
                    if !v.github.repositories.picked.remove(&key) {
                        v.github.repositories.picked.insert(key.clone());
                    }
                    cx.notify();
                })
            });
            tick_row(tick, note, tags)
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
        .h_full()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(kit::search_field(&this.search))
        .children(inline_error(state, Spot::Repositories))
        .children(nothing.map(kit::help))
        .when(!rows.is_empty(), |d| d.child(tick_list("github-repositories", &this.list_scroll, rows)))
        .when(panel.more, |d| {
            let (store, entity) = (view.store.clone(), entity.clone());
            let by_address = kit::button("add-by-address", "Add by address").link().probe("addByAddress").on_click(move |event, window, cx| {
                act(&store, WorkbenchAction::CloseRepositoryList)(event, window, cx);
                to_address(&entity, window)
            });
            // At the foot of the room that the list has.
            d.child(div().mt_auto().flex().items_center().justify_between().gap(px(8.)).child(kit::help("Some repositories may be missing from this list.")).child(by_address))
        })
}
