//! Shared history selection for cards, keyboard navigation, open actions and Ask AI.
use super::groups::Section;
use crate::{
    controller::{Action, Store},
    model::MeetingItem,
    ui::{
        kit::{self, icons},
        workspace::WorkspaceView,
    },
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Filters {
    pub(super) project: String,
    pub(super) by_date: bool,
    pub(super) collapsed: std::collections::BTreeSet<Section>,
    days: String,
    pub open: bool,
}
impl Filters {
    pub fn active(&self) -> bool {
        self.open || !self.project.is_empty() || !self.days.is_empty()
    }
    pub fn visible<'a>(&'a self, s: &'a Store) -> impl Iterator<Item = &'a MeetingItem> {
        let w = &s.state.workbench;
        let since =
            self.days.parse::<u64>().ok().and_then(|n| {
                chrono::Local::now().date_naive().checked_sub_days(chrono::Days::new(n.saturating_sub(1)))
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
            if self.project.is_empty() {
                return true;
            }
            w.linked_meeting_project(&m.id, &self.project).is_some_and(|project| {
                s.meeting_projects.get(&m.id) == Some(&self.project)
                    || w.all_tickets.iter().any(|t| {
                        t.workspace == project.workspace
                            && t.meeting_id.as_ref() == Some(&m.id)
                            && t.project_id.as_ref() == Some(&self.project)
                    })
            })
        })
    }
}
fn apply(entity: &Entity<WorkspaceView>, cx: &mut App, change: impl FnOnce(&mut Filters)) {
    entity.update(cx, |v, cx| {
        change(&mut v.page_state.filters);
        v.page_state.filters.collapsed.clear();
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
        .unwrap_or_else(|| if value.is_empty() { label.to_string() } else { "Project unavailable".to_string() });
    let entity = cx.entity();
    let choices = std::iter::once((String::new(), label.to_string())).chain(options).collect::<Vec<_>>();
    kit::button(id, title.chars().take(26).collect::<String>())
        .quiet()
        .on(!value.is_empty())
        .tip(kit::Tip::new(title))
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
    let projects = w.all_projects.iter().map(|p| (p.id.clone(), w.project_label(p))).collect();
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
            let view = cx.entity();
            let by_date = f.by_date;
            bar.child(
                kit::button("archive-order", if by_date { "By date" } else { "By project" })
                    .quiet()
                    .icon(if by_date { icons::CLOCK } else { icons::PROJECTS })
                    .probe("archiveOrder")
                    .menu(move |_, _| {
                        [(false, "By project"), (true, "By date")]
                            .into_iter()
                            .map(|(date, label)| {
                                let view = view.clone();
                                kit::menu_row(label)
                                    .checked(date == by_date)
                                    .probe(if date { "archiveByDate" } else { "archiveByProject" })
                                    .on_pick(move |_, cx| {
                                        view.update(cx, |v, cx| {
                                            v.page_state.filters.by_date = date;
                                            v.main_scroll.set_offset(point(px(0.), px(0.)));
                                            cx.notify();
                                        })
                                    })
                                    .into()
                            })
                            .collect()
                    }),
            )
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
            d.child(kit::button("clear-filters", "Clear filters").quiet().probe("clearFilters").on_click(
                move |_, _, cx| {
                    apply(&clear, cx, |f| {
                        f.project.clear();
                        f.days.clear();
                        f.open = false;
                    })
                },
            ))
        })
}
pub(super) fn project(store: &Entity<Store>, meeting: &str, cx: &App) -> Option<kit::Button> {
    let s = store.read(cx);
    let w = &s.state.workbench;
    let selected = s.meeting_projects.get(meeting);
    if !can_link(s, meeting) && (selected.is_none() || s.state.focus_active()) {
        return None;
    }
    let label = match selected {
        Some(id) => w
            .linked_meeting_project(meeting, id)
            .map_or_else(|| "Review project link".to_owned(), |p| w.project_label(p)),
        None => "Link project".to_owned(),
    };
    let (store, id) = (store.clone(), meeting.to_string());
    Some(
        kit::button("link-project", label.chars().take(26).collect::<String>())
            .tip(kit::Tip::new(label))
            .quiet()
            .icon(icons::PROJECTS)
            .blocked(s.meeting_projects.problem())
            .probe("linkProject")
            .menu(move |_, cx| project_rows(&store, &id, cx)),
    )
}

pub(super) fn can_link(s: &Store, meeting: &str) -> bool {
    let w = &s.state.workbench;
    !s.state.focus_active()
        && !w.archive_links_unavailable
        && s.meeting_projects.problem().is_none()
        && (s.meeting_projects.get(meeting).is_some()
            || w.projects_in(&w.meeting_workspace(meeting))
                .iter()
                .any(|p| w.linked_meeting_project(meeting, &p.id).is_some()))
}

pub(super) fn project_rows(store: &Entity<Store>, meeting: &str, cx: &App) -> Vec<kit::MenuEntry> {
    let s = store.read(cx);
    if !can_link(s, meeting) {
        return vec![];
    }
    let w = &s.state.workbench;
    let selected = s.meeting_projects.get(meeting);
    let projects = w
        .projects_in(&w.meeting_workspace(meeting))
        .into_iter()
        .filter(|p| w.linked_meeting_project(meeting, &p.id).is_some());
    let mut rows = Vec::new();
    if super::groups::has_ticket_project(w, meeting) {
        rows.push(kit::MenuEntry::Heading("No project keeps links via tickets".into()));
    }
    for (i, (key, name)) in std::iter::once((None, "No project".to_string()))
        .chain(projects.map(|p| (Some(p.id.clone()), w.project_label(p))))
        .enumerate()
    {
        let (store, id) = (store.clone(), meeting.to_string());
        rows.push(
            kit::menu_row(name)
                .checked(key.as_ref() == selected)
                .probe(format!("linkProject{i}"))
                .on_pick(move |_, cx| {
                    if can_link(store.read(cx), &id) {
                        Store::dispatch(&store, Action::LinkProject(id.clone(), key.clone()), cx);
                    }
                })
                .into(),
        );
    }
    rows
}

pub(super) fn actions(
    m: &MeetingItem,
    i: usize,
    included: bool,
    label: Option<String>,
    store: &Entity<Store>,
    cx: &App,
) -> Stateful<Div> {
    let target = super::meeting_menu::Target::item(store, m, cx);
    let open = super::act(store, Action::OpenMeeting(m.id.clone()));
    let mut block = kit::card()
        .id(SharedString::from(format!("tasks-{}", m.id)))
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    kit::button(("tasks-open", i), format!("{}  ·  {}", m.name(), super::format_date(m.started_at)))
                        .quiet()
                        .icon(icons::FORWARD)
                        .probe(format!("openActions{i}"))
                        .on_click(open),
                )
                .child(div().flex_1())
                .child(target.more(i)),
        )
        .when_some(label, |d, text| d.child(kit::small(text)))
        .when(included, |d| d.child(kit::chip("Included in Ask AI")));
    for task in store.read(cx).outstanding.get(&m.id).into_iter().flatten() {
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
    target.context(block)
}
