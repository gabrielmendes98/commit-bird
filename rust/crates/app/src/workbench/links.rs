//! Project-first view of format 1. The owner fields remain authorization
//! boundaries. Never rewrite a meeting, ticket, checkout or credential to
//! implement navigation. Rebuild links from their canonical IDs on each open.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn labels(w: &WorkbenchState) -> BTreeMap<String, String> {
    let mut counts = BTreeMap::new();
    for project in w.all_projects.iter() {
        *counts.entry(project.name.to_lowercase()).or_insert(0usize) += 1;
    }
    let mut labels = BTreeMap::new();
    let mut occurrences = BTreeMap::new();
    for p in w.all_projects.iter().filter(|p| counts[&p.name.to_lowercase()] > 1) {
        let owner = w.project_owner_label(&p.workspace);
        let location = p.repositories.iter().find_map(|r| {
            r.github.clone().or_else(|| r.path.as_ref()?.file_name().map(|s| s.to_string_lossy().into_owned()))
        });
        let mut title = format!("{} · {owner}", p.name);
        if let Some(location) = location { title.push_str(&format!(" · {location}")); }
        let title = one_line(&title);
        *occurrences.entry(title.to_lowercase()).or_insert(0usize) += 1;
        labels.insert(p.id.clone(), title);
    }
    // Two checkouts can have both the same project name and the same folder
    // name. Distinguish these without putting a full local path in a menu.
    let mut prefixes = BTreeMap::new();
    for id in labels.keys() {
        *prefixes.entry(id.chars().take(8).collect::<String>()).or_insert(0usize) += 1;
    }
    for (id, title) in &mut labels {
        if occurrences[&title.to_lowercase()] > 1 {
            let short = id.chars().take(8).collect::<String>();
            title.push_str(" · ");
            title.push_str(if prefixes[&short] == 1 { &short } else { id });
        }
    }
    labels
}

impl WorkbenchState {
    pub fn project_label(&self, p: &Project) -> String {
        self.project_names
            .get(&p.id)
            .cloned()
            .unwrap_or_else(|| one_line(&p.name))
    }

    /// Never turn a missing GitHub connection into the local destination.
    pub fn project_owner(&self, owner: &str) -> Option<Workspace> {
        if owner == PERSONAL_WORKSPACE { return Some(Workspace::personal()); }
        let mut matches = self.workspaces.iter().filter(|w| w.id == owner);
        let found = matches.next()?;
        if matches.next().is_some() || found.account.as_deref()?.trim().is_empty() || found.login.as_deref()?.trim().is_empty() {
            return None;
        }
        Some(found.clone())
    }

    pub(crate) fn project_owner_label(&self, owner: &str) -> String {
        match self.project_owner(owner) {
            Some(Workspace { account: Some(account), login: Some(login), .. }) => format!("{login} as @{account}"),
            Some(_) => "Personal".into(),
            None => "Account unavailable".into(),
        }
    }

    pub fn project_card_label(&self, project: &Project) -> String {
        self.project_names.get(&project.id).cloned().unwrap_or_else(|| {
            one_line(&format!("{} · {}", project.name, self.project_owner_label(&project.workspace)))
        })
    }

    /// Recheck a card that was rendered before an account or project refresh.
    pub fn can_reopen_project(&self, id: &str, expected: &Workspace) -> bool {
        let mut rows = self.all_projects.iter().filter(|p| p.id == id);
        rows.next().is_some_and(|p| p.workspace == expected.id)
            && rows.next().is_none()
            && self.project_owner(&expected.id).as_ref() == Some(expected)
    }

    /// Only a unique project in the meeting's original account can be its saved default.
    pub fn linked_meeting_project(&self, meeting: &str, project: &str) -> Option<&Project> {
        if self.archive_links_unavailable { return None; }
        let owner = self.project_owner(&self.meeting_workspace(meeting))?;
        if !self.can_reopen_project(project, &owner) { return None; }
        self.all_projects.iter().find(|p| p.id == project)
    }

    /// History can point across project owners. Hidden shared tickets remain
    /// in the local store for synchronization but are no longer destinations.
    pub fn visible_ticket(&self, owner: &str, id: &str) -> bool {
        self.all_tickets.iter().any(|t| t.id == id && t.workspace == owner && !t.remote.as_ref().is_some_and(|r| r.hidden))
    }

    pub fn meeting_project(&self) -> Option<&Project> {
        let (owner, id) = match self.settings.meeting_project.as_deref() {
            Some("none") => return None,
            Some(id) => (None, id),
            None if self.settings.auto_tickets.len() == 1 => {
                let (owner, id) = self.settings.auto_tickets.first_key_value()?;
                // A saved preference in a different account was never consent
                // to draft all future meetings there. Require a direct choice.
                if owner != &self.active_workspace {
                    return None;
                }
                (Some(owner), id.as_str())
            }
            None => return None,
        };
        self.all_projects.iter().find(|p| {
            p.id == id
                && owner.is_none_or(|o| &p.workspace == o)
                && self.workspaces.iter().any(|w| w.id == p.workspace)
        })
    }

    /// A direct selection never switches the visible board. Only the owner
    /// already recorded for a live or paused meeting may receive its drafts.
    pub(super) fn destination_owner(&self, project: Option<&str>) -> Option<String> {
        let Some(id) = project else { return Some(self.listening_destination().id) };
        let target = self.all_projects.iter().find(|p| p.id == id)?;
        (self.known_owner(&target.workspace)
            && self.listening_workspace.as_ref().is_none_or(|owner| *owner == target.workspace))
            .then(|| target.workspace.clone())
    }

    pub fn needs_destination(&self) -> bool {
        match self.settings.meeting_project.as_deref() {
            Some("none") => false,
            None if self.settings.auto_tickets.is_empty() => false,
            _ => self.meeting_project().is_none(),
        }
    }
}

impl WorkbenchServices {
    pub(super) fn choose_destination(
        &mut self,
        w: &mut WorkbenchState,
        env: &Env,
        owner: &str,
        project: Option<&str>,
    ) -> Result<(), String> {
        if !self.workspaces.exists(owner)
            || project.is_some_and(|id| {
                !w.all_projects
                    .iter()
                    .any(|p| p.id == id && p.workspace == owner)
            })
        {
            return Err("The selected project changed. Choose a destination again.".into());
        }
        // One atomic settings update keeps older readers on the same target.
        self.save_workbench_settings(env, |s| {
            s.meeting_project = Some(project.unwrap_or("none").to_owned());
            if let Some(id) = project {
                s.auto_tickets.insert(owner.to_owned(), id.to_owned());
            } else {
                s.auto_tickets.remove(owner);
            }
        })?;
        self.publish(w);
        Ok(())
    }
}

/// Check relationships between individually valid format 1 records. Count each
/// affected record once. Keep historical sessions even after a ticket is removed.
fn unresolved_links(w: &WorkbenchState) -> usize {
    let owners: BTreeSet<_> = w.workspaces.iter().map(|o| &o.id).collect();
    let projects: BTreeMap<_, _> = w.all_projects.iter().map(|p| (&p.id, p)).collect();
    let tickets: BTreeMap<_, _> = w.all_tickets.iter().map(|t| (&t.id, t)).collect();
    let has_repo = |ticket: &Ticket, repo: &str| {
        ticket.project_id.as_ref().and_then(|id| projects.get(id)).is_some_and(|p| {
            p.workspace == ticket.workspace && p.repositories.iter().any(|r| r.id == repo)
        })
    };
    let missing_projects = projects.values().filter(|p| !owners.contains(&p.workspace)).count();
    let missing_meetings = w.meeting_workspaces.values().filter(|o| !owners.contains(*o)).count();
    let missing_tickets = w.all_tickets.iter().filter(|t| {
        !owners.contains(&t.workspace)
            || t.project_id.as_ref().is_some_and(|id| projects.get(id).is_none_or(|p| p.workspace != t.workspace))
            || t.repositories.iter().any(|r| !has_repo(t, &r.repository_id))
    }).count();
    let missing_sessions = w.code.sessions.iter().filter(|s| {
        !s.closed && tickets.get(&s.ticket_id).is_none_or(|t| {
            t.workspace != s.workspace || t.number != s.ticket_number
                || s.worktrees.iter().any(|tree| !has_repo(t, &tree.repository_id))
        })
    }).count();
    missing_projects + missing_meetings + missing_tickets + missing_sessions
}

pub(super) fn migrate(service: &mut WorkbenchServices, w: &mut WorkbenchState) {
    let missing = unresolved_links(w);
    if missing > 0 {
        let affected = if missing == 1 { "One saved record has".to_owned() } else { format!("{missing} saved records have") };
        service.problems.push(format!("{affected} unresolved account, project, repository or ticket links. Originals were kept. Check Projects and Code before resuming work."));
    }
    if w.needs_destination() {
        service.problems.push("Choose a project or No tickets on Meeting. Automatic drafts are paused until you choose.".into());
    } else if w.settings.meeting_project.is_none()
        && let Some(target) = w.meeting_project()
    {
        // Promote the unambiguous ID in memory first. Normal settings saves
        // persist it. Merely opening an older profile leaves its files intact.
        let id = target.id.clone();
        service.settings.meeting_project = Some(id.clone());
        w.settings.meeting_project = Some(id);
    }
}

#[core::prelude::v1::test]
fn project_cards_distinguish_accounts_and_refuse_stale_or_missing_owners() {
    let alice = Workspace::new(WorkspaceKind::Organization, "Team", "alice", "acme");
    let bob = Workspace::new(WorkspaceKind::Organization, "Team", "bob", "acme");
    let mut a = Project::new("Checkout");
    let mut b = Project::new("Checkout");
    a.workspace = alice.id.clone();
    b.workspace = bob.id.clone();
    let local = Project::new("Docs");
    let mut state = WorkbenchState {
        workspaces: vec![Workspace::personal(), alice.clone(), bob.clone()].into(),
        all_projects: vec![a.clone(), b.clone(), local.clone()].into(),
        ..Default::default()
    };
    state.project_names = labels(&state).into();
    assert_eq!(state.project_card_label(&a), "Checkout · acme as @alice");
    assert_eq!(state.project_card_label(&b), "Checkout · acme as @bob");
    assert_eq!(state.project_card_label(&local), "Docs · Personal");
    state.meeting_workspaces = Arc::new(BTreeMap::from([("planning".into(), alice.id.clone())]));
    assert_eq!(state.linked_meeting_project("planning", &a.id), Some(&a));
    assert!(state.linked_meeting_project("planning", &b.id).is_none());
    assert!(state.linked_meeting_project("planning", &local.id).is_none());
    assert_eq!(state.linked_meeting_project("local", &local.id), Some(&local));
    state.archive_links_unavailable = true;
    assert!(state.linked_meeting_project("local", &local.id).is_none());
    state.archive_links_unavailable = false;
    assert!(state.can_reopen_project(&a.id, &alice));
    assert!(state.can_reopen_project(&local.id, &Workspace::personal()));
    assert!(!state.can_reopen_project(&a.id, &bob));
    assert!(!state.can_reopen_project("gone", &alice));

    // Reusing an owner ID for a new account cannot redirect a click.
    let mut other = bob.clone();
    other.id = alice.id.clone();
    state.workspaces = vec![other, bob.clone()].into();
    assert!(!state.can_reopen_project(&a.id, &alice));
    state.workspaces = vec![bob.clone()].into();
    state.project_names = labels(&state).into();
    assert!(state.project_card_label(&a).contains("Account unavailable"));
    assert!(state.project_owner(&a.workspace).is_none());
    assert!(!state.can_reopen_project(&a.id, &alice));
    state.all_projects = vec![b.clone(), b.clone()].into();
    assert!(!state.can_reopen_project(&b.id, &bob));
}

#[core::prelude::v1::test]
fn migration_detects_moved_repositories_and_reused_ticket_numbers_without_reassigning_them() {
    use commit_bird_core::workbench::{new_id, sessions::{CodeSession, SessionTree}};
    let dir = tempfile::tempdir().unwrap();
    let mut project = Project::new("Checkout");
    let mut other = Project::new("Checkout");
    let repo = Repository::new("api");
    project.repositories.push(repo.clone());
    other.repositories.push(Repository::new("api"));
    let mut tickets = TicketStore::new(dir.path());
    tickets.load().unwrap();
    let ticket = tickets.add_manual(PERSONAL_WORKSPACE, &project.id, "Fix checkout", "", Some(&repo.id)).unwrap();
    let tree = SessionTree {
        repository_id: repo.id.clone(), name: repo.name.clone(), github: None,
        original: dir.path().join("api"), path: dir.path().join("session/api"), branch: "ticket-1-fix".into(),
        base_branch: "main".into(), base_commit: "a".repeat(40), no_change: false, pull: None,
    };
    let session = CodeSession {
        id: new_id(), ticket_id: ticket.id.clone(), ticket_number: ticket.number,
        workspace: ticket.workspace.clone(), folder: dir.path().join("session"),
        created_at: 1, updated_at: 2, worktrees: vec![tree], display_name: None, author_cli: None, shell: None, closed: false,
        ticket_file_hash: None, pair_sent: vec![], findings_hash: None,
    };
    let mut w = WorkbenchState {
        workspaces: Arc::new(vec![Workspace::personal()]),
        all_projects: Arc::new(vec![project.clone(), other.clone()]),
        all_tickets: Arc::new(vec![ticket.clone()]),
        ..Default::default()
    };
    w.code.sessions = Arc::new(vec![session.clone()]);
    assert_eq!(unresolved_links(&w), 0);
    Arc::make_mut(&mut w.code.sessions)[0].ticket_number += 1;
    assert_eq!(unresolved_links(&w), 1);
    Arc::make_mut(&mut w.code.sessions)[0] = session.clone();

    // Matching display names and even the correct repository ID in another
    // project cannot repair links on this ticket or its saved worktree.
    project.repositories.clear();
    other.repositories.push(repo);
    w.all_projects = Arc::new(vec![project, other]);
    for _ in 0..2 {
        assert_eq!(unresolved_links(&w), 2);
        assert_eq!(w.all_tickets[0], ticket);
        assert_eq!(w.code.sessions[0], session);
    }
    Arc::make_mut(&mut w.code.sessions)[0].closed = true;
    assert_eq!(unresolved_links(&w), 1);
    w.all_tickets = Arc::new(vec![]);
    assert_eq!(unresolved_links(&w), 0);
}
