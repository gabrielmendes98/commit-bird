//! Local links only. The containing review is scoped to one meeting in one
//! profile. These records are never part of a provider prompt or GitHub body.
use super::Review;
use crate::workbench::{Project, Workspace, is_id, new_id};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Action,
    Decision,
    Draft,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    pub turn: String,
    pub revision: u64,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Destination {
    pub owner: String,
    pub account: Option<String>,
    pub project: Option<String>,
    pub board: Option<String>,
    pub repositories: Vec<(String, Option<String>)>,
}
impl Destination {
    pub fn new(owner: &Workspace, project: Option<&Project>) -> Self {
        Self {
            owner: owner.id.clone(),
            account: owner.account.clone(),
            project: project.map(|p| p.id.clone()),
            board: project.and_then(|p| p.board_repository.clone()),
            repositories: project
                .into_iter()
                .flat_map(|p| {
                    p.repositories
                        .iter()
                        .map(|repo| (repo.id.clone(), repo.github.clone()))
                })
                .collect(),
        }
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub id: String,
    pub kind: Kind,
    pub label: String,
    pub references: Vec<Reference>,
    pub ticket: Option<String>,
    pub destination: Option<Destination>,
}
impl Proposal {
    pub fn current(&self, r: &Review) -> bool {
        self.references.iter().all(|reference| {
            r.turns
                .iter()
                .any(|t| t.id == reference.turn && t.revision == reference.revision)
        })
    }
}
impl Review {
    pub(super) fn sources_valid(&self) -> bool {
        let mut ids = HashSet::new();
        let mut tickets = HashSet::new();
        self.proposals.iter().all(|p| {
            is_id(&p.id)
                && ids.insert(&p.id)
                && !p.label.trim().is_empty()
                && p.ticket
                    .as_ref()
                    .is_none_or(|t| is_id(t) && tickets.insert(t))
                && p.references
                    .iter()
                    .all(|r| is_id(&r.turn) && r.revision > 0)
        })
    }
    pub fn proposal(&self, kind: Kind, label: &str, ticket: Option<&str>) -> Option<&Proposal> {
        self.proposals.iter().find(|p| {
            if let Some(id) = ticket {
                p.ticket.as_deref() == Some(id)
            } else {
                p.kind == kind && p.label == label
            }
        })
    }
    fn ensure(&mut self, kind: Kind, label: &str, ticket: Option<&str>) -> &mut Proposal {
        let index = self.proposals.iter().position(|p| {
            if let Some(id) = ticket {
                p.ticket.as_deref() == Some(id)
            } else {
                p.kind == kind && p.label == label
            }
        });
        if let Some(i) = index {
            return &mut self.proposals[i];
        }
        self.proposals.push(Proposal {
            id: new_id(),
            kind,
            label: label.into(),
            references: vec![],
            ticket: ticket.map(str::to_string),
            destination: None,
        });
        self.proposals.last_mut().unwrap()
    }
    /// A human explicitly checks the exact passage revisions in the editor.
    pub fn link(
        &mut self,
        kind: Kind,
        label: &str,
        ticket: Option<&str>,
        refs: &[Reference],
        destination: Option<Destination>,
    ) -> Result<(), String> {
        if refs.iter().any(|reference| {
            !self
                .turns
                .iter()
                .any(|t| t.id == reference.turn && t.revision == reference.revision)
        }) {
            return Err("A selected passage changed. Reopen the source review.".into());
        }
        let p = self.ensure(kind, label, ticket);
        p.references = refs.to_vec();
        if ticket.is_some() {
            p.destination = destination;
        }
        Ok(())
    }
    /// Commit the intent in history *before* writing tickets. On restart the
    /// identical retry reconciles by ID, even after a partial batch write.
    pub fn accept(&mut self, label: &str, destination: &Destination) -> Result<String, String> {
        if self
            .proposal(Kind::Action, label, None)
            .is_some_and(|p| !p.current(self))
        {
            return Err("A source passage changed. Review its wording and speaker before adding this ticket.".into());
        }
        let p = self.ensure(Kind::Action, label, None);
        if p.destination.as_ref().is_some_and(|old| old != destination) {
            return Err(
                "This proposal belongs to another destination. Review the original ticket.".into(),
            );
        }
        p.destination = Some(destination.clone());
        Ok(p.ticket.get_or_insert_with(new_id).clone())
    }
}
