//! Stable local approvals. The draft stays private until the existing, separate
//! GitHub publication screen verifies the current account and issue body.
use super::{DraftTicket, MeetingRef, Message, Page, WorkbenchServices, WorkbenchState};
use crate::controller::Store;
use commit_bird_core::history::MeetingHistory;
use commit_bird_core::review::evidence::Destination;
use commit_bird_core::workbench::Ticket;

impl WorkbenchServices {
    pub(super) fn approve_actions(
        &mut self,
        state: &mut WorkbenchState,
        h: &MeetingHistory,
        m: &MeetingRef,
        project: Option<&str>,
        drafts: Vec<DraftTicket>,
    ) -> Message {
        let mut approve = || -> Result<usize, String> {
            let owner = self
                .workspaces
                .get(self.meeting_workspaces.workspace_of(&m.id))?;
            let project = project.map(|p| self.projects.get(p)).transpose()?;
            if project
                .as_ref()
                .is_some_and(|p| p.workspace != owner.id || !self.projects.matches_saved(p))
                || !self.meeting_owner_current(&m.id)
            {
                return Err(
                    "The destination changed. Review the original project and account.".into(),
                );
            }
            let destination = Destination::new(&owner, project.as_ref());
            let old = h.review(&m.id)?;
            let mut review = old.clone();
            let mut ids = vec![];
            for task in &drafts {
                let label = if task.description.is_empty() {
                    &task.title
                } else {
                    &task.description
                };
                ids.push(review.accept(label, &destination)?);
            }
            if review != old {
                review.generation += 1;
                h.commit_review(&old, &review)?;
            }
            let local = self.tickets.add_proposals(
                m,
                destination.project.as_deref(),
                &owner.id,
                &drafts,
                &ids,
            )?;
            Ok(local.len())
        };
        match approve() {
            Ok(n) => {
                self.publish(state);
                Message {
                    link: Some(Page::Board),
                    ..Message::info(format!(
                        "{n} reviewed {} on the local Board.",
                        if n == 1 { "draft" } else { "drafts" }
                    ))
                }
            }
            Err(e) => Message::error(e),
        }
    }
}
impl Store {
    pub(crate) fn review_destination(&self, t: &Ticket) -> Option<Destination> {
        let state = &self.state.workbench;
        let owner = state.project_owner(&t.workspace)?;
        let project = match t.project_id.as_deref() {
            Some(id) => Some(
                state
                    .all_projects
                    .iter()
                    .find(|p| p.workspace == owner.id && p.id == id)?,
            ),
            None => None,
        };
        Some(Destination::new(&owner, project))
    }
    pub(crate) fn publication_sources(&self, tickets: &[Ticket]) -> Result<Vec<String>, String> {
        let mut missing = Vec::new();
        for t in tickets {
            let Some(id) = t.meeting_id.as_ref() else {
                continue;
            };
            let Some(s) = &self.services else {
                return Err("Original profile unavailable.".into());
            };
            if self.state.workbench.archive_links_unavailable
                || self.state.workbench.meeting_workspace(id) != t.workspace
                || !s.history.contains_file(id)
            {
                missing.push(t.id.clone());
                continue;
            }
            let Ok(review) = s.history.review(id) else {
                missing.push(t.id.clone());
                continue;
            };
            if let Some(p) = review
                .proposals
                .iter()
                .find(|p| p.ticket.as_ref() == Some(&t.id))
            {
                if !p.current(&review)
                    || p.destination.is_none()
                    || p.destination != self.review_destination(t)
                {
                    return Err(format!(
                        "Review the changed sources or destination in ticket #{} before publishing.",
                        t.number
                    ));
                }
            }
        }
        Ok(missing)
    }
}
