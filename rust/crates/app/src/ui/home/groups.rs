//! Present the filtered archive without reordering the input to Ask AI.
//! Direct links are authoritative. Ticket associations never change those links.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::{BTreeMap, BTreeSet};

use super::{act, card, filters, meeting_menu::Target, meetings};
use crate::{
    controller::Action,
    model::MeetingItem,
    ui::{
        kit::{self, icons},
        workspace::WorkspaceView,
    },
    workbench::WorkbenchState,
};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Section {
    Project(String),
    Multiple,
    Unassigned,
    Review,
}

impl Section {
    fn title(&self, w: &WorkbenchState) -> String {
        match self {
            Self::Project(id) => w
                .all_projects
                .iter()
                .find(|p| p.id == *id)
                .map(|p| w.project_label(p))
                .unwrap_or_else(|| "Review project link".into()),
            Self::Multiple => "Multiple projects".into(),
            Self::Unassigned => "No project".into(),
            Self::Review => "Review project link".into(),
        }
    }
}

fn resolve(direct: Option<&String>, problem: bool, tickets: &BTreeSet<String>) -> Section {
    if problem {
        return Section::Review;
    }
    if let Some(id) = direct {
        return Section::Project(id.clone());
    }
    match tickets.len() {
        0 => Section::Unassigned,
        1 => Section::Project(tickets.first().unwrap().clone()),
        _ => Section::Multiple,
    }
}

fn links(w: &WorkbenchState) -> BTreeMap<String, BTreeSet<String>> {
    let mut index = BTreeMap::<String, BTreeSet<String>>::new();
    for ticket in w.all_tickets.iter() {
        if let (Some(meeting), Some(id)) = (&ticket.meeting_id, &ticket.project_id)
            && w.linked_meeting_project(meeting, id).is_some_and(|p| p.workspace == ticket.workspace)
        {
            index.entry(meeting.clone()).or_default().insert(id.clone());
        }
    }
    index
}

pub(super) fn has_ticket_project(w: &WorkbenchState, meeting: &str) -> bool {
    w.all_tickets.iter().any(|t| {
        t.meeting_id.as_deref() == Some(meeting)
            && t.project_id
                .as_ref()
                .and_then(|id| w.linked_meeting_project(meeting, id))
                .is_some_and(|p| p.workspace == t.workspace)
    })
}

// list_with supplies newest first, so the first occurrence of a project fixes
// its section order. Keep the original indices for keyboard and UI automation.
type Rows = Vec<(usize, Option<String>)>;

fn sections(rows: Vec<(Section, Option<String>)>, flat: bool) -> Vec<(Section, Rows)> {
    let mut positions = BTreeMap::new();
    let mut groups: Vec<(_, Vec<_>)> = Vec::new();
    for (index, (section, label)) in rows.into_iter().enumerate() {
        let key = if flat { Section::Unassigned } else { section };
        let slot = positions.entry(key.clone()).or_insert_with(|| {
            groups.push((key, Vec::new()));
            groups.len() - 1
        });
        groups[*slot].1.push((index, label));
    }
    groups
}

pub(super) fn render(
    view: &WorkspaceView,
    visible: &[&MeetingItem],
    marked: &[String],
    width: Pixels,
    columns: u16,
    cx: &Context<WorkspaceView>,
) -> Div {
    let store = &view.store;
    let s = store.read(cx);
    let w = &s.state.workbench;
    let f = &view.page_state.filters;
    let private = s.state.focus_active();
    let flat = f.by_date || private;
    let mut via = if private { BTreeMap::new() } else { links(w) };
    let placements = visible
        .iter()
        .map(|m| {
            if private {
                return (Section::Unassigned, None);
            }
            let direct = s.meeting_projects.get(&m.id);
            let tickets = via.remove(&m.id).unwrap_or_default();
            let problem = w.archive_links_unavailable
                || s.meeting_projects.problem().is_some()
                || direct.is_some_and(|id| w.linked_meeting_project(&m.id, id).is_none());
            let key = resolve(direct, problem, &tickets);
            let mut text = key.title(w);
            if key == Section::Multiple {
                text = tickets.iter().map(|id| Section::Project(id.clone()).title(w)).collect::<Vec<_>>().join(", ");
                text.push_str(" · Via tickets");
            } else if key != Section::Review && direct.is_none() && !tickets.is_empty() {
                text.push_str(" · Via ticket");
            } else if !f.project.is_empty() && direct != Some(&f.project) && tickets.contains(&f.project) {
                text.push_str(&format!(" · Via ticket in {}", Section::Project(f.project.clone()).title(w)));
            }
            (key, Some(text))
        })
        .collect();
    let mut body = div().flex().flex_col().gap(px(22.));
    for (i, (section, rows)) in sections(placements, flat).into_iter().enumerate() {
        let mut block = div().flex().flex_col().gap(px(10.));
        if !flat {
            let collapsed = f.collapsed.contains(&section);
            let count = match &*view.page_state.history_preview.borrow() {
                Some(crate::workbench::ArchiveSource::Group { ids, .. }) => {
                    rows.iter().filter(|(n, _)| ids.contains(&visible[*n].id)).count()
                }
                _ => 0,
            };
            let entity = cx.entity();
            let title = section.title(w);
            let toggle = kit::button(("archive-section", i), title.chars().take(52).collect::<String>())
                .tip(kit::Tip::new(title))
                .icon(if collapsed { icons::FORWARD } else { icons::DOWN })
                .quiet()
                .probe(format!("archiveGroup{i}"))
                .on_click(move |_, window, cx| {
                    entity.update(cx, |v, cx| {
                        let closed = &mut v.page_state.filters.collapsed;
                        if !closed.remove(&section) {
                            closed.insert(section.clone());
                        }
                        cx.notify();
                    });
                    // Collapsing a group changes only view state and emits no archive event.
                    window.refresh();
                    #[cfg(target_os = "macos")]
                    crate::win::request_display(window);
                });
            block = block.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(toggle)
                    .child(kit::count(rows.len()))
                    .when(collapsed && count > 0, |d| d.child(kit::small(format!("{count} included in Ask AI")))),
            );
            if collapsed {
                body = body.child(block);
                continue;
            }
        }
        let mut cards =
            if f.open { div().flex().flex_col().gap(px(10.)) } else { div().grid().grid_cols(columns).gap(px(12.)) };
        for (n, label) in rows {
            let m = visible[n];
            let included = marked.contains(&m.id);
            if f.open {
                cards = cards.child(filters::actions(m, n, included, label, store, cx));
            } else {
                let mut tags = meetings::chips(s, m);
                if included {
                    tags.push(kit::chip("Included in Ask AI"));
                }
                cards = cards.child(
                    card::card(SharedString::from(format!("meeting-{}", m.id)), width, m.name())
                        .about(m.line.clone())
                        .date(super::format_date(m.started_at))
                        .beside(columns > 1)
                        .actions(Target::item(store, m, cx), n)
                        .project(label)
                        .chips(tags)
                        .probe(format!("meeting{n}"))
                        .on_click(act(store, Action::OpenMeeting(m.id.clone()))),
                );
            }
        }
        body = body.child(block.child(cards));
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn explicit_assignment_wins_over_tickets_and_missing_links_are_never_guessed() {
        let a = String::from("alpha");
        let b = String::from("beta");
        let mut links = BTreeSet::new();
        assert_eq!(resolve(None, false, &links), Section::Unassigned);
        links.insert(b.clone());
        links.insert(b.clone());
        assert_eq!(resolve(None, false, &links), Section::Project(b.clone()));
        links.insert(a.clone());
        assert_eq!(resolve(None, false, &links), Section::Multiple);
        assert_eq!(resolve(Some(&a), false, &links), Section::Project(a.clone()));
        assert_eq!(resolve(Some(&a), true, &links), Section::Review);
        assert_eq!(resolve(None, true, &links), Section::Review);
    }

    #[test]
    fn grouping_is_stable_even_for_duplicate_names_and_switching_back_to_date() {
        let a = Section::Project("b".into());
        let b = Section::Project("a".into());
        let rows = [a.clone(), b.clone(), a.clone(), Section::Unassigned, b.clone()]
            .into_iter()
            .map(|k| (k, Some("Same name".to_string())))
            .collect::<Vec<_>>();
        let grouped = sections(rows.clone(), false);
        assert_eq!(grouped.iter().map(|(key, _)| key).collect::<Vec<_>>(), [&a, &b, &Section::Unassigned]);
        let order = |g: Vec<(Section, Rows)>| {
            g.into_iter().flat_map(|(_, rows)| rows.into_iter().map(|r| r.0)).collect::<Vec<_>>()
        };
        assert_eq!(order(grouped), [0, 2, 1, 4, 3]);
        assert_eq!(order(sections(rows, true)), [0, 1, 2, 3, 4]);
        assert!(sections(vec![], false).is_empty());
    }
}
