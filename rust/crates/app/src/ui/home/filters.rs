//! Shared history selection for cards, keyboard navigation, open actions and Ask AI.
use crate::{
    controller::{Action, Store},
    model::MeetingItem,
    ui::{
        kit::{self, icons},
        shell::{places, rail},
        workspace::WorkspaceView,
    },
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
#[derive(Clone, Default)]
pub(crate) struct Filters {
    workspace: String,
    project: String,
    days: String,
    pub open: bool,
}
impl Filters {
    pub fn active(&self) -> bool {
        self.open || !self.workspace.is_empty() || !self.project.is_empty() || !self.days.is_empty()
    }
    pub fn visible<'a>(&'a self, s: &'a Store) -> impl Iterator<Item = &'a MeetingItem> {
        let w = &s.state.workbench;
        let since = self.days.parse::<u64>().ok().and_then(|n| {
            chrono::Local::now()
                .date_naive()
                .checked_sub_days(chrono::Days::new(n.saturating_sub(1)))
        });
        s.state.meetings.iter().filter(move |m| {
            if self.open && !s.outstanding.contains_key(&m.id) {
                return false;
            }
            if let Some(date) = since {
                if !chrono::DateTime::from_timestamp_millis(m.started_at)
                    .is_some_and(|d| d.with_timezone(&chrono::Local).date_naive() >= date)
                {
                    return false;
                }
            }
            if self.workspace.is_empty() && self.project.is_empty() {
                return true;
            }
            let space = w.meeting_workspace(&m.id);
            if !self.workspace.is_empty() && space != self.workspace {
                return false;
            }
            self.project.is_empty()
                || (w.all_projects.iter().any(|p| p.workspace == space && p.id == self.project)
                    && (s.meeting_projects.get(&m.id) == Some(&self.project)
                        || w.all_tickets
                            .iter()
                            .any(|t| t.meeting_id.as_ref() == Some(&m.id) && t.project_id.as_ref() == Some(&self.project))))
        })
    }
}
fn apply(entity: &Entity<WorkspaceView>, cx: &mut App, change: impl FnOnce(&mut Filters)) {
    entity.update(cx, |v, cx| {
        change(&mut v.page_state.filters);
        v.page_state.history_answer = None;
        v.page_state.history_asked = None;
        v.main_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    });
}
type Options = Vec<(String, String)>;
fn picker(
    id: &'static str,
    label: &str,
    options: Options,
    selected: &str,
    change: fn(&mut Filters, String),
    cx: &Context<WorkspaceView>,
) -> kit::Button {
    let value = selected.to_string();
    let title = options
        .iter()
        .find(|(k, _)| k == selected)
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| label.to_string());
    let entity = cx.entity();
    let choices = std::iter::once((String::new(), label.to_string()))
        .chain(options)
        .collect::<Vec<_>>();
    kit::button(id, title.chars().take(26).collect::<String>())
        .quiet()
        .on(!value.is_empty())
        .probe(id)
        .menu(move |_, _| {
            choices
                .iter()
                .enumerate()
                .map(|(i, (key, name))| {
                    let (v, k) = (entity.clone(), key.clone());
                    kit::menu_row(name.clone())
                        .checked(key == &value)
                        .probe(format!("{id}{i}"))
                        .on_pick(move |_, cx| apply(&v, cx, |f| change(f, k.clone())))
                        .into()
                })
                .collect()
        })
}
pub(super) fn bar(v: &WorkspaceView, cx: &Context<WorkspaceView>) -> Div {
    let w = &v.store.read(cx).state.workbench;
    let f = &v.page_state.filters;
    let spaces = places::workspaces(w)
        .into_iter()
        .map(|s| (s.id.clone(), rail::name_of(&s)))
        .collect();
    let projects = w
        .all_projects
        .iter()
        .filter(|p| f.workspace.is_empty() || p.workspace == f.workspace)
        .map(|p| {
            let mut name = p.name.clone();
            if f.workspace.is_empty() && w.workspaces.len() > 1 {
                if let Some(s) = w.workspaces.iter().find(|s| s.id == p.workspace) {
                    name = format!("{} / {name}", rail::name_of(s));
                }
            }
            (p.id.clone(), name)
        })
        .collect();
    let dates = [("1", "Today"), ("7", "Last 7 days"), ("30", "Last 30 days"), ("90", "Last 90 days")]
        .into_iter()
        .map(|(n, d)| (n.to_owned(), d.to_owned()))
        .collect();
    let (entity, clear) = (cx.entity(), cx.entity());
    div()
        .flex()
        .items_center()
        .flex_wrap()
        .mt(px(8.))
        .gap(px(4.))
        .when(!v.store.read(cx).state.focus_active(), |bar| {
            bar.child(picker(
                "historyWorkspace",
                "All workspaces",
                spaces,
                &f.workspace,
                |f, s| {
                    f.workspace = s;
                    f.project.clear();
                },
                cx,
            ))
            .child(picker(
                "historyProject",
                "All projects",
                projects,
                &f.project,
                |f, s| f.project = s,
                cx,
            ))
        })
        .child(picker("historyDate", "Any date", dates, &f.days, |f, s| f.days = s, cx))
        .child(
            kit::button("show-actions", "Open actions")
                .icon(icons::BOARD)
                .quiet()
                .on(f.open)
                .probe("openActions")
                .on_click(move |_, _, cx| apply(&entity, cx, |f| f.open = !f.open)),
        )
        .when(f.active(), |d| {
            d.child(
                kit::button("clear-filters", "Clear filters")
                    .quiet()
                    .probe("clearFilters")
                    .on_click(move |_, _, cx| apply(&clear, cx, |f| *f = Filters::default())),
            )
        })
}
pub(super) fn project(store: &Entity<Store>, meeting: &str, cx: &App) -> Option<kit::Button> {
    let s = store.read(cx);
    let w = &s.state.workbench;
    let projects = w.projects_in(&w.meeting_workspace(meeting));
    if projects.is_empty() || s.state.focus_active() {
        return None;
    }
    let selected = s.meeting_projects.get(meeting).cloned();
    let label = projects
        .iter()
        .find(|p| Some(&p.id) == selected.as_ref())
        .map_or("Link project", |p| &p.name)
        .to_owned();
    let entries = std::iter::once((None, "No project".to_string()))
        .chain(projects.into_iter().map(|p| (Some(p.id.clone()), p.name.clone())))
        .collect::<Vec<_>>();
    let (s, id) = (store.clone(), meeting.to_string());
    Some(
        kit::button("link-project", label)
            .quiet()
            .icon(icons::PROJECTS)
            .probe("linkProject")
            .menu(move |_, _| {
                entries
                    .iter()
                    .enumerate()
                    .map(|(i, (key, name))| {
                        let (store, id, project) = (s.clone(), id.clone(), key.clone());
                        kit::menu_row(name.clone())
                            .checked(key == &selected)
                            .probe(format!("linkProject{i}"))
                            .on_pick(move |_, cx| Store::dispatch(&store, Action::LinkProject(id.clone(), project.clone()), cx))
                            .into()
                    })
                    .collect()
            }),
    )
}
pub(super) fn actions(visible: &[&MeetingItem], store: &Entity<Store>, cx: &App) -> Div {
    let s = store.read(cx);
    let mut body = div().flex().flex_col().gap(px(10.));
    for (i, m) in visible.iter().enumerate() {
        let Some(items) = s.outstanding.get(&m.id) else { continue };
        let (store, id) = (store.clone(), m.id.clone());
        let mut block = kit::card().p(px(12.)).flex().flex_col().gap(px(4.)).child(
            kit::button(("tasks-open", i), format!("{}  ·  {}", m.name(), super::format_date(m.started_at)))
                .quiet()
                .icon(icons::FORWARD)
                .probe(format!("openActions{i}"))
                .on_click(move |_, _, cx| Store::dispatch(&store, Action::OpenMeeting(id.clone()), cx)),
        );
        for task in items {
            block = block.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .px(px(8.))
                    .child(kit::icon(icons::NOT_CHOSEN, 14.))
                    .child(task.clone()),
            );
        }
        body = body.child(block);
    }
    body
}
