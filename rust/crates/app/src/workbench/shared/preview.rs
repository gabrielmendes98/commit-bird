//! Bind a publication to the account, destination and issue text under review.
use std::collections::BTreeSet;
use std::sync::Arc;

use commit_bird_core::workbench::sharing::{IssueContent, IssueOptions, to_issue};
use commit_bird_core::workbench::{Project, Ticket, TicketStatus, Workspace, WorkspaceKind};

use super::{PublishItem, check_of};
use crate::github::{BoardCheck, RepoRow};
use crate::workbench::one_line;

pub(super) fn issue_content(ticket: &Ticket, project: Option<&Project>, excerpt: bool) -> Result<IssueContent, String> {
    let repositories = ticket
        .repositories
        .iter()
        .filter_map(|r| {
            let repo = project?.repositories.iter().find(|p| p.id == r.repository_id)?;
            Some((repo.github.clone()?, r.purpose))
        })
        .collect();
    to_issue(
        ticket,
        &IssueOptions {
            repositories,
            project: project.map(|p| p.name.clone()).unwrap_or_default(),
            include_excerpt: excerpt,
        },
    )
}

#[derive(Clone, Debug)]
pub struct Draft {
    pub id: String,
    pub number: u64,
    plain: IssueContent,
    pub with_excerpt: Option<IssueContent>,
}

impl Draft {
    pub fn content(&self, include: bool) -> &IssueContent {
        if include && let Some(content) = &self.with_excerpt {
            return content;
        }
        &self.plain
    }
}

#[derive(Clone, Debug)]
pub struct PublishDialog {
    pub drafts: Arc<[Draft]>,
    pub workspace: Workspace,
    pub project_id: String,
    pub repo: String,
    pub account: String,
    pub project: String,
    pub check: Option<BoardCheck>,
    pub excerpt: BTreeSet<String>,
    pub understood: bool,
    pub unavailable:Vec<String>,
}

fn eligible(ticket: &Ticket, project: &Project) -> bool {
    ticket.workspace == project.workspace
        && ticket.project_id.as_ref() == Some(&project.id)
        && !ticket.is_shared()
        && ticket.status != TicketStatus::Done
}

impl PublishDialog {
    pub fn new(workspace: Workspace, project: &Project, tickets: &[Ticket]) -> Result<Self, String> {
        if workspace.kind == WorkspaceKind::Personal || project.workspace != workspace.id || tickets.is_empty() {
            return Err("Choose draft tickets from one connected project.".into());
        }
        let account = workspace.account.clone().ok_or("Choose a GitHub account first.")?;
        let repo = project
            .board_repository
            .clone()
            .ok_or("Choose a board repository first.")?;
        let mut seen = BTreeSet::new();
        let mut drafts = Vec::with_capacity(tickets.len());
        for ticket in tickets {
            if !eligible(ticket, project) || !seen.insert(&ticket.id) {
                return Err("The selected drafts changed. Review the tickets again.".into());
            }
            let render = |excerpt| {
                issue_content(ticket, Some(project), excerpt)
                    .map_err(|error| format!("Ticket #{} could not be prepared. {error}", ticket.number))
            };
            drafts.push(Draft {
                id: ticket.id.clone(),
                number: ticket.number,
                plain: render(false)?,
                with_excerpt: (!ticket.excerpt.trim().is_empty()).then(|| render(true)).transpose()?,
            });
        }
        Ok(Self {
            drafts: drafts.into(),
            workspace,
            project_id: project.id.clone(),
            repo,
            account,
            project: one_line(&project.name),
            check: None,
            excerpt: BTreeSet::new(),
            understood: false,
            unavailable:vec![],
        })
    }

    pub(super) fn toggle(&mut self, id: String) {
        if self.unavailable.contains(&id) {return}
        if self
            .drafts
            .iter()
            .any(|draft| draft.id == id && draft.with_excerpt.is_some())
        {
            if !self.excerpt.remove(&id) {
                self.excerpt.insert(id);
            }
            // Adding or removing quoted speech changes the public payload.
            self.understood = false;
        }
    }

    pub(super) fn target(&self, row: &RepoRow) -> BoardCheck {
        if self.repo.eq_ignore_ascii_case(&row.full_name) {
            check_of(row)
        } else {
            BoardCheck::NoAccess
        }
    }

    pub(super) fn permits(&self, row: &RepoRow) -> bool {
        let current = self.target(row);
        self.check.as_ref() == Some(&current)
            && (current == BoardCheck::Private || current == BoardCheck::Public && self.understood)
    }

    /// Validate the whole batch before returning any items. A disappearing or
    /// edited draft must never turn the confirmed batch into a different one.
    pub(super) fn items(
        &self,
        workspace: &Workspace,
        project: &Project,
        tickets: &[Ticket],
    ) -> Result<Vec<PublishItem>, String> {
        if workspace != &self.workspace
            || workspace.account.as_ref() != Some(&self.account)
            || project.id != self.project_id
            || project.workspace != workspace.id
            || project.board_repository.as_ref() != Some(&self.repo)
        {
            return Err("The GitHub account or board changed. Review the destination again.".into());
        }
        self.drafts
            .iter()
            .map(|draft| {
                let changed = "The selected drafts changed. Review the tickets again.";
                let ticket = tickets
                    .iter()
                    .find(|t| t.id == draft.id && t.number == draft.number)
                    .filter(|t| eligible(t, project))
                    .ok_or(changed)?;
                let include = self.excerpt.contains(&draft.id);
                let content = issue_content(ticket, Some(project), include)?;
                if content != *draft.content(include) {
                    return Err(changed.into());
                }
                Ok(PublishItem {
                    ticket: draft.id.clone(),
                    content,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use commit_bird_core::workbench::{RepositoryRole, new_id};

    fn board() -> (Workspace, Project, Ticket) {
        let workspace = Workspace::new(WorkspaceKind::Organization, "acme", "alice", "acme");
        let mut project = Project::new("Checkout");
        project.workspace = workspace.id.clone();
        project.board_repository = Some("acme/board".into());
        let ticket = Ticket {
            id: new_id(),
            number: 1,
            title: "Triage @someone".into(),
            description: "Check the login page".into(),
            acceptance: vec!["Working login".into()],
            questions: vec![],
            excerpt: "Optional quote".into(),
            suggested_owner: None,
            status: TicketStatus::Todo,
            workspace: workspace.id.clone(),
            project_id: Some(project.id.clone()),
            repositories: vec![],
            meeting_id: Some(new_id()),
            meeting_title: "Private meeting".into(),
            created_at: 1,
            updated_at: 1,
            revision: 1,
            approval: None,
            remote: None,
        };
        (workspace, project, ticket)
    }

    #[test]
    fn publication_is_bound_to_the_whole_reviewed_batch() {
        let (workspace, project, ticket) = board();
        let other = Ticket {
            id: new_id(),
            number: 2,
            ..ticket.clone()
        };
        let mut tickets = vec![ticket.clone(), other];
        let dialog = PublishDialog::new(workspace.clone(), &project, &tickets).unwrap();
        let items = dialog.items(&workspace, &project, &tickets).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].content, *dialog.drafts[0].content(false));
        assert!(!items[0].content.body.contains("Optional quote"));
        assert!(!items[0].content.body.contains("Private meeting"));
        assert!(dialog.items(&workspace, &project, &tickets[..1]).is_err());
        let renamed = Project {
            board_repository: Some("acme/new-board".into()),
            ..project.clone()
        };
        assert!(dialog.items(&workspace, &renamed, &tickets).is_err());
        let other_account = Workspace {
            account: Some("bob".into()),
            ..workspace.clone()
        };
        assert!(dialog.items(&other_account, &project, &tickets).is_err());
        tickets[1].status = TicketStatus::Done;
        assert!(dialog.items(&workspace, &project, &tickets).is_err());
        tickets[1].status = TicketStatus::Todo;
        tickets[1].description.push_str(" changed");
        assert!(dialog.items(&workspace, &project, &tickets).is_err());
        assert!(PublishDialog::new(workspace, &project, &[ticket.clone(), ticket]).is_err());
    }

    #[test]
    fn changing_the_excerpt_requires_new_public_consent_and_changed_visibility_stops_dispatch() {
        let (workspace, project, mut ticket) = board();
        let mut dialog = PublishDialog::new(workspace.clone(), &project, std::slice::from_ref(&ticket)).unwrap();
        let mut row = RepoRow {
            full_name: "Acme/Board".into(),
            public: Some(false),
            role: RepositoryRole::Write,
        };
        dialog.check = Some(dialog.target(&row));
        assert!(dialog.permits(&row));
        row.public = Some(true);
        assert!(!dialog.permits(&row));
        dialog.check = Some(dialog.target(&row));
        assert!(!dialog.permits(&row));
        dialog.understood = true;
        assert!(dialog.permits(&row));
        dialog.toggle(ticket.id.clone());
        assert!(!dialog.permits(&row));
        dialog.understood = true;
        let items = dialog
            .items(&workspace, &project, std::slice::from_ref(&ticket))
            .unwrap();
        assert!(items[0].content.body.contains("Optional quote"));
        assert_eq!(items[0].content, *dialog.drafts[0].content(true));
        ticket.excerpt = "New content".into();
        assert!(dialog.items(&workspace, &project, &[ticket]).is_err());
        row.role = RepositoryRole::None;
        assert!(!dialog.permits(&row));
        row.role = RepositoryRole::Admin;
        row.full_name = "other/board".into();
        assert!(!dialog.permits(&row));
    }
}
