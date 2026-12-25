//! Resolve existing sessions across a local profile. Display labels and the
//! currently selected board never determine which checkout or ticket opens.
use super::{CodeSession, Project, ProjectFolder, Tab, Ticket, WorkbenchState};

impl ProjectFolder {
    pub(crate) fn linked_project<'a>(&self, projects: &'a [Project]) -> Option<&'a Project> {
        let project = projects.iter().find(|p| p.id == self.project && p.workspace == self.workspace)?;
        let repo = project.repositories.iter().find(|r| r.id == self.repository)?;
        // An isolated session has its own worktree. Compare the registered
        // checkout here, leaving the separate worktree checks in place.
        (repo.path.as_ref() == Some(&self.folder)).then_some(project)
    }
}

impl WorkbenchState {
    pub(crate) fn session_ticket(&self, session: &CodeSession) -> Option<&Ticket> {
        // Choosing a ticket opens its latest live session. A stale row or
        // history entry must never silently open a replacement session.
        if session.closed || self.code.session_of(&session.ticket_id)?.id != session.id {
            return None;
        }
        self.all_tickets.iter().find(|t| {
            t.id == session.ticket_id
                && t.workspace == session.workspace
                && t.number == session.ticket_number
                && !t.remote.as_ref().is_some_and(|remote| remote.hidden)
        })
    }

    /// A saved or delayed tab event cannot move the user to another owner.
    pub(crate) fn tab_available(&self, tab: &Tab) -> bool {
        if let Some(folder) = self.code.folder(&tab.session) {
            return folder.workspace == self.active_workspace
                && folder.linked_project(&self.all_projects).is_some();
        }
        self.code.session(&tab.session).is_some_and(|s| {
            s.workspace == self.active_workspace && self.session_ticket(s).is_some()
        })
    }

    pub(crate) fn known_owner(&self, owner: &str) -> bool {
        owner == self.active_workspace || self.workspaces.iter().any(|w| w.id == owner)
    }
}
