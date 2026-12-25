//! Record committed views, never commands or credentials.
use crate::model::Page;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Visit {
    pub page: Page,
    pub meeting: Option<String>,
    pub answers: bool,
    pub section: Option<crate::ui::settings::Section>,
    pub ticket: Option<String>,
    pub project: Option<String>,
    pub pull: Option<(String, u64)>,
    pub code: Option<crate::workbench::code::CodeLocation>,
    pub owner: Option<String>,
}

impl Visit {
    /// Validate against today's records before switching scope. A tab by
    /// itself may briefly outlive its session when a shell closes.
    pub fn available(&self, w: &crate::workbench::WorkbenchState) -> bool {
        let Some(owner) = &self.owner else { return !self.page.is_work() };
        let local = owner == &w.active_workspace;
        if !local && !w.workspaces.iter().any(|o| &o.id == owner) { return false; }
        if let Some(id) = &self.project
            && !w.all_projects.iter().any(|p| &p.id == id && &p.workspace == owner) { return false; }
        if self.ticket.as_ref().is_some_and(|id| !w.visible_ticket(owner, id)) { return false; }
        if let Some((repository, number)) = &self.pull
            && (!local || w.pulls.row(repository, *number).is_none()) { return false; }
        self.code.as_ref().is_none_or(|location| location.available(w, owner))
    }
}

/// Position belongs to the visit, not its identity. Typing, changing a
/// filter and scrolling update the current entry without creating new stops.
/// Never persist search text or copy meeting contents into navigation history.
#[derive(Clone, Default)]
pub(crate) enum List {
    #[default]
    None,
    Archive { query: String, filters: crate::ui::home::Filters },
    Board(crate::workbench::Filter, crate::ui::board::BoardPosition),
    Pulls(crate::workbench::pulls::PullFilter),
    Code { tab: Option<String> },
}

#[derive(Clone, Default)]
pub(crate) struct Position {
    pub offset: gpui_kit::Point<gpui_kit::Pixels>,
    pub list: List,
}

struct Entry {
    visit: Visit,
    position: Position,
}

#[derive(Default)]
pub(crate) struct History {
    entries: Vec<Entry>,
    index: usize,
}

impl History {
    pub fn record(&mut self, visit: Visit, position: Position) {
        if let Some(entry) = self.entries.get_mut(self.index).filter(|e| e.visit == visit) {
            entry.position = position;
            return;
        }
        self.entries.truncate(self.index + 1);
        self.entries.push(Entry { visit, position });
        if self.entries.len() > 128 { self.entries.remove(0); }
        self.index = self.entries.len() - 1;
    }

    /// The debounced search can finish and open a result between two frames.
    /// Keep the committed query on the list before a detail replaces it.
    pub fn remember_search(&mut self, query: &str) {
        if let Some(entry) = self.entries.get_mut(self.index)
            && let List::Archive { query: saved, .. } = &mut entry.position.list
            && saved != query {
            query.clone_into(saved);
        }
    }

    pub fn target(&self, forward: bool) -> Option<&Visit> {
        self.candidate(forward, 0)
    }

    /// Look past missing records without changing the stack until navigation
    /// is allowed. A blocked or cancelled transition must keep both arrows.
    pub fn candidate(&self, forward: bool, skipped: usize) -> Option<&Visit> {
        let distance = skipped.checked_add(1)?;
        let at = if forward { self.index.checked_add(distance)? } else { self.index.checked_sub(distance)? };
        self.entries.get(at).map(|entry| &entry.visit)
    }

    /// Remove only the confirmed unavailable entries on the requested side.
    pub fn discard(&mut self, forward: bool, count: usize) {
        if count == 0 || self.entries.is_empty() { return; }
        if forward {
            let start = self.index + 1;
            self.entries.drain(start..start.saturating_add(count).min(self.entries.len()));
        } else {
            let start = self.index.saturating_sub(count);
            self.entries.drain(start..self.index);
            self.index = start;
        }
    }

    pub fn step(&mut self, forward: bool) -> Option<Position> {
        self.target(forward)?;
        self.index = if forward { self.index + 1 } else { self.index - 1 };
        Some(self.entries[self.index].position.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page(page: Page) -> Visit {
        Visit { page, meeting: None, answers: false, section: None, ticket: None,
            project: None, pull: None, code: None, owner: None }
    }

    fn archive(query: &str) -> Position {
        Position { list: List::Archive { query: query.into(), filters: Default::default() }, ..Default::default() }
    }

    #[test]
    fn a_search_can_finish_and_open_a_detail_before_the_list_repaints() {
        let mut history = History::default();
        history.record(page(Page::History), archive(""));
        history.remember_search("oldest");
        let detail = Visit { meeting: Some("old".into()), ..page(Page::History) };
        history.record(detail.clone(), archive("oldest"));
        history.record(page(Page::History), archive("oldest"));
        history.remember_search("newest");
        let List::Archive { query, .. } = history.step(false).unwrap().list else { panic!() };
        assert_eq!(query, "oldest");
        let List::Archive { query, .. } = history.step(false).unwrap().list else { panic!() };
        assert_eq!(query, "oldest");
        assert_eq!(history.target(true), Some(&detail));
        history.step(true);
        let List::Archive { query, .. } = history.step(true).unwrap().list else { panic!() };
        assert_eq!(query, "newest");
    }

    #[test]
    fn navigation_has_a_memory_bound_and_keeps_offsets_aligned() {
        let mut history = History::default();
        for n in 0..160 {
            history.record(Visit { meeting: Some(n.to_string()), ..page(Page::History) }, Position {
                offset: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(n as f32)), ..Default::default()
            });
        }
        assert_eq!(history.entries.len(), 128);
        history.discard(false, 1);
        assert_eq!(history.target(false).unwrap().meeting.as_deref(), Some("157"));
        assert_eq!(history.step(false).unwrap().offset.y, gpui_kit::px(157.));
        history.discard(true, 1);
        assert!(history.target(true).is_none());
        while history.step(false).is_some() {}
        assert_eq!(history.entries[0].position.offset.y, gpui_kit::px(32.));
        assert_eq!(history.entries[0].visit.meeting.as_deref(), Some("32"));
    }

    #[test]
    fn filters_are_local_to_each_visit_and_looking_past_a_missing_record_is_reversible() {
        let mut h = History::default();
        h.record(page(Page::History), archive("first"));
        h.record(page(Page::History), archive("revised"));
        h.record(Visit { meeting: Some("gone".into()), ..page(Page::History) }, archive("revised"));
        h.record(page(Page::History), archive("second"));
        h.record(page(Page::Transcript), Position::default());
        h.step(false);
        assert_eq!(h.candidate(false, 1), Some(&page(Page::History)));
        assert_eq!(h.target(false).unwrap().meeting.as_deref(), Some("gone"));
        assert_eq!(h.target(true), Some(&page(Page::Transcript)));
        h.discard(false, 1);
        let List::Archive { query, .. } = h.step(false).unwrap().list else { panic!() };
        assert_eq!(query, "revised");
        assert!(h.target(false).is_none());
        let List::Archive { query, .. } = h.step(true).unwrap().list else { panic!() };
        assert_eq!(query, "second");
        assert_eq!(h.target(true), Some(&page(Page::Transcript)));
    }

    #[test]
    fn destinations_require_current_records_in_the_original_scope() {
        use crate::workbench::WorkbenchState;
        use commit_bird_core::workbench::Project;
        let mut project = Project::new("Checkout");
        let scope = project.workspace.clone();
        let projects = Visit { project: Some(project.id.clone()), owner: Some(scope.clone()), ..page(Page::Projects) };
        let mut w = WorkbenchState { active_workspace: scope.clone(), ..Default::default() };
        assert!(page(Page::Transcript).available(&w));
        assert!(!projects.available(&w));
        w.all_projects = vec![project.clone()].into();
        assert!(projects.available(&w));
        project.workspace = "someone-else".into();
        w.all_projects = vec![project].into();
        assert!(!projects.available(&w));
        for visit in [
            Visit { owner: Some("gone".into()), ..page(Page::Board) },
            Visit { ticket: Some("removed".into()), owner: Some(scope.clone()), ..page(Page::Board) },
            Visit { code: Some(crate::workbench::code::CodeLocation::Session("closed".into())), owner: Some(scope.clone()), ..page(Page::Code) },
            Visit { pull: Some(("example/deleted".into(), 9)), owner: Some(scope), ..page(Page::Pulls) },
        ] {
            assert!(!visit.available(&w));
        }
    }

    #[test]
    fn skipping_several_inaccessible_visits_keeps_the_other_direction() {
        let mut h = History::default();
        for p in [Page::Meeting, Page::Transcript, Page::Board, Page::Pulls, Page::Settings] {
            h.record(page(p), Position::default());
        }
        for _ in 0..3 { h.step(false); }
        assert_eq!(h.candidate(true, 2), Some(&page(Page::Settings)));
        assert_eq!(h.target(true), Some(&page(Page::Board)));
        h.discard(true, 2);
        assert_eq!(h.target(true), Some(&page(Page::Settings)));
        assert_eq!(h.target(false), Some(&page(Page::Meeting)));
        h.step(true);
        assert_eq!(h.target(false), Some(&page(Page::Transcript)));
        h.discard(false, 2);
        assert!(h.target(false).is_none() && h.target(true).is_none());
    }

    #[test]
    fn only_new_destinations_replace_forward_history() {
        let mut h = History::default();
        h.record(page(Page::Meeting), Position::default());
        h.record(page(Page::Meeting), Position::default());
        assert!(h.step(false).is_none());
        h.record(page(Page::History), Position::default());
        let detail = Visit {
            meeting: Some("stable".into()),
            ..page(Page::History)
        };
        h.record(detail.clone(), Position::default());
        assert_eq!(h.target(false), Some(&page(Page::History)));
        h.step(false);
        h.record(page(Page::History), Position::default());
        assert_eq!(h.target(true), Some(&detail));
        h.step(true);
        h.step(false);
        h.record(page(Page::Settings), Position::default());
        assert!(h.step(true).is_none());
    }
}
