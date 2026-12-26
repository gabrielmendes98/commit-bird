//! A proposed destination is a snapshot of what the user reviewed.
//! Keep the checkout distinct from the worktree of an isolated session.
use std::{path::PathBuf, sync::Arc};

use commit_bird_core::workbench::{Project, Workspace};

use crate::workbench::WorkbenchState;

#[derive(Clone)]
pub(super) struct Destination {
    pub owner: Workspace,
    pub project: Arc<Project>,
    pub repository: String,
    pub path: PathBuf,
    pub session: Option<String>,
    pub name: String,
}

pub(super) fn destinations(w: &WorkbenchState) -> Vec<Destination> {
    let mut folders = Vec::new();
    for project in w.all_projects.iter() {
        let Some(owner) = w.project_owner(&project.workspace) else { continue };
        if !w.can_reopen_project(&project.id, &owner) { continue; }
        let label = w.project_card_label(project);
        let project = Arc::new(project.clone());
        for repo in &project.repositories {
            let Some(path) = &repo.path else { continue };
            let mut targets: Vec<_> = w.code.folders.iter()
                .filter(|f| f.workspace == project.workspace && f.project == project.id && f.repository == repo.id && &f.folder == path)
                .collect();
            targets.sort_by_key(|f| !f.preferred);
            let target = Destination {
                owner: owner.clone(),
                project: project.clone(),
                repository: repo.id.clone(),
                path: path.clone(),
                session: None,
                name: format!("{label} · {} · {}", repo.name, path.display()),
            };
            if targets.is_empty() {
                folders.push(target);
            } else {
                for f in targets {
                    let mode = if f.isolated.is_some() { "Isolated" } else { "Shared" };
                    folders.push(Destination {
                        path: f.path().to_owned(),
                        session: Some(f.id.clone()),
                        name: format!("{label} · {} · {} · {mode} · {}", repo.name, f.name, f.path().display()),
                        ..target.clone()
                    });
                }
            }
        }
    }
    folders
}

/// A missing or ambiguous link never falls back to the first folder in the list.
pub(super) fn suggested(w: &WorkbenchState, meeting: &str, linked: Option<&str>, folders: &[Destination]) -> Option<usize> {
    if w.archive_links_unavailable { return None; }
    let owner = w.project_owner(&w.meeting_workspace(meeting))?;
    if let Some(id) = linked { w.linked_meeting_project(meeting, id)?; }
    let mut choices = folders.iter().enumerate()
        .filter(|(_, f)| f.owner == owner && linked.is_none_or(|id| f.project.id == id));
    let (index, _) = choices.next()?;
    choices.next().is_none().then_some(index)
}

impl Destination {
    pub(super) fn current(&self, w: &WorkbenchState) -> bool {
        if !w.can_reopen_project(&self.project.id, &self.owner)
            || !w.all_projects.contains(&self.project)
        {
            return false;
        }
        let matches = |f: &crate::workbench::code::ProjectFolder| {
            f.project == self.project.id && f.repository == self.repository && f.workspace == self.owner.id
                && f.linked_project(&w.all_projects).is_some()
        };
        match &self.session {
            Some(id) => w.code.folder(id).is_some_and(|f| matches(f) && f.path() == self.path),
            None => !w.code.folders.iter().any(matches),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use commit_bird_core::workbench::{Repository, WorkspaceKind};
    use crate::workbench::code::ProjectFolder;

    fn project(owner: &Workspace) -> Project {
        let mut project = Project::new("Checkout");
        project.workspace = owner.id.clone();
        let mut repo = Repository::new("web");
        repo.path = Some(PathBuf::from("web"));
        project.repositories.push(repo);
        project
    }

    #[test]
    fn suggest_only_a_unique_destination_from_the_meeting_account() {
        let team = Workspace::new(WorkspaceKind::Organization, "Team", "alice", "acme");
        let a = project(&team);
        let b = project(&Workspace::personal());
        let mut w = WorkbenchState {
            workspaces: vec![Workspace::personal(), team.clone()].into(),
            all_projects: vec![a.clone(), b.clone()].into(),
            ..Default::default()
        };
        let folders = destinations(&w);
        assert!(folders[0].name.contains("acme as @alice"));
        assert_eq!(suggested(&w, "local", None, &folders), Some(1));
        assert_eq!(suggested(&w, "local", Some(&b.id), &folders), Some(1));
        assert_eq!(suggested(&w, "local", Some(&a.id), &folders), None);
        assert_eq!(suggested(&w, "local", Some("removed"), &folders), None);
        let mut second = Repository::new("api");
        second.path = Some("api".into());
        Arc::make_mut(&mut w.all_projects)[1].repositories.push(second);
        let multiple = destinations(&w);
        assert_eq!(suggested(&w, "local", None, &multiple), None);
        assert_eq!(suggested(&w, "local", Some(&b.id), &multiple), None);
        w.archive_links_unavailable = true;
        assert_eq!(suggested(&w, "local", None, &folders), None);
        w.workspaces = vec![Workspace::personal()].into();
        assert!(destinations(&w).iter().all(|f| f.project.id == b.id));
        assert!(!folders[0].current(&w));
    }

    #[test]
    fn changed_checkout_or_session_requires_another_review() {
        let p = project(&Workspace::personal());
        let mut w = WorkbenchState { all_projects: vec![p.clone()].into(), ..Default::default() };
        let folder = destinations(&w).remove(0);
        assert!(folder.current(&w));
        let session = ProjectFolder {
            id: "first".into(), name: "Main".into(), auto_name: false, preferred: true, isolated: None,
            workspace: p.workspace.clone(), project: p.id.clone(), repository: p.repositories[0].id.clone(),
            folder: folder.path.clone(), shell: None,
        };
        w.code.folders = vec![session.clone()];
        assert!(!folder.current(&w));
        let reviewed = destinations(&w).remove(0);
        assert!(reviewed.current(&w));
        w.code.folders.push(ProjectFolder { id: "second".into(), ..session });
        assert_eq!(suggested(&w, "local", Some(&p.id), &destinations(&w)), None);
        w.code.folders.remove(0);
        assert!(!reviewed.current(&w));
        w.code.folders.clear();
        Arc::make_mut(&mut w.all_projects)[0].repositories[0].path = Some("replacement".into());
        assert!(!folder.current(&w));
    }
}
