//! Ticket-free project sessions share the registered folder or own a local Git worktree.
use super::{CodeState, Context, Page, ProjectFolder, Store, StoreEvent};

pub(super) fn main_name() -> String {
    "Main".to_owned()
}

#[derive(Clone, Debug)]
pub enum ProjectSession {
    Open(String),
    Create {
        from: String,
        name: String,
        auto_name: bool,
    },
    Isolate {
        from: String,
        name: String,
        auto_name: bool,
        parent: String,
        base: String,
    },
    Merge {
        id: String,
        review: commit_bird_platform::git::ParallelReview,
    },
    Rename {
        id: String,
        name: String,
    },
    /// The session and its terminals were explicitly confirmed in the UI.
    Close(String),
}

impl ProjectFolder {
    pub fn same_checkout(&self, other: &Self) -> bool {
        self.project == other.project && self.repository == other.repository && self.workspace == other.workspace
    }
}

impl CodeState {
    pub(crate) fn unnamed_cli_folder(&self, tab: &str) -> Option<&ProjectFolder> {
        let tab = self.tab(tab)?;
        if !matches!(tab.kind, super::TabKind::Cli(_)) || !tab.running || !tab.program || self.finished_clis.contains(&tab.id) {
            return None;
        }
        self.folder(&tab.session).filter(|f| f.auto_name)
    }

    pub(crate) fn preferred_folder(&self, workspace: &str, project: &str, repository: &str) -> Option<&ProjectFolder> {
        let matches = |f: &&ProjectFolder| f.workspace == workspace && f.project == project && f.repository == repository;
        self.folders
            .iter()
            .filter(matches)
            .find(|f| f.preferred)
            .or_else(|| self.folders.iter().find(matches))
    }

    pub(super) fn mark_current(&mut self, id: &str) {
        let Some(folder) = self.folder(id).cloned() else { return };
        for f in self.folders.iter_mut().filter(|f| f.same_checkout(&folder)) {
            f.preferred = f.id == id;
        }
        self.ticket = None;
        self.direct = Some(folder.id);
    }

    pub(super) fn activate_folder(&mut self, id: &str) {
        self.mark_current(id);
        self.show_session(id);
    }

    pub fn name_error(name: &str) -> Option<&'static str> {
        let name = name.trim();
        if name.is_empty() {
            return Some("Enter a session name.");
        }
        if name.chars().count() > 60 || name.chars().any(char::is_control) {
            return Some("Use up to 60 characters on one line.");
        }
        None
    }

    pub fn session_name_error(&self, folder: &ProjectFolder, name: &str, rename: bool) -> Option<&'static str> {
        if let Some(error) = Self::name_error(name) {
            return Some(error);
        }
        let key = name.trim().to_lowercase();
        self.folders
            .iter()
            .any(|f| f.same_checkout(folder) && (!rename || f.id != folder.id) && f.name.to_lowercase() == key)
            .then_some("Choose a different name for this session.")
    }

    pub fn next_session_name(&self, folder: &ProjectFolder) -> String {
        let mut n = 2;
        loop {
            let name = format!("Session {n}");
            if self.session_name_error(folder, &name, false).is_none() {
                return name;
            }
            n += 1;
        }
    }

    fn add_folder_session(&mut self, from: &ProjectFolder, name: &str, auto_name: bool) -> Result<(), String> {
        if let Some(error) = self.session_name_error(from, name, false) {
            return Err(error.into());
        }
        let id = commit_bird_core::workbench::new_id();
        self.folders.push(ProjectFolder {
            id: id.clone(),
            name: name.trim().to_string(),
            auto_name,
            preferred: false,
            isolated: None,
            ..from.clone()
        });
        self.activate_folder(&id);
        Ok(())
    }

    pub(super) fn remove_folder_session(&mut self, folder: &ProjectFolder) {
        self.folders.retain(|f| f.id != folder.id);
        self.last_tab.remove(&folder.id);
        if self.direct.as_deref() != Some(&folder.id) {
            return;
        }
        self.active = None;
        self.direct = None;
        if let Some(next) = self
            .preferred_folder(&folder.workspace, &folder.project, &folder.repository)
            .map(|f| f.id.clone())
        {
            self.activate_folder(&next);
        }
    }
}

impl Store {
    /// Recheck the originating tab, even if the active session changed during the submit.
    pub(crate) fn name_project_session(&mut self, tab: &str, title: &str, cx: &mut Context<Self>) {
        let code = &mut self.state.workbench.code;
        let Some(folder) = code.unnamed_cli_folder(tab) else { return };
        let id = folder.id.clone();
        let Some(name) = (1..=code.folders.len() + 1)
            .map(|n| if n == 1 { title.to_owned() } else { format!("{title} {n}") })
            .find(|name| code.session_name_error(folder, name, true).is_none()) else { return };
        if let Some(folder) = code.folders.iter_mut().find(|f| f.id == id) {
            folder.name = name;
            folder.auto_name = false;
        }
        self.save_sessions();
        cx.notify();
    }

    pub(super) fn project_session(&mut self, action: ProjectSession, cx: &mut Context<Self>) -> Result<(), String> {
        if self.state.stealth || self.state.focus_active() {
            return Ok(());
        }
        let id = match &action {
            ProjectSession::Open(id) | ProjectSession::Close(id) | ProjectSession::Rename { id, .. } => id,
            ProjectSession::Create { from, .. } | ProjectSession::Isolate { from, .. } => from,
            ProjectSession::Merge { id, .. } => id,
        };
        let state = &mut self.state.workbench;
        let Some(w) = self.workbench.as_mut() else { return Ok(()) };
        let folder = state
            .code
            .folder(id)
            .filter(|f| f.workspace == state.active_workspace)
            .cloned()
            .ok_or("This session changed. Reopen it from Projects.")?;
        if !matches!(action, ProjectSession::Open(_)) && state.code.project_job.is_some() {
            return Err("Wait for the current session operation to finish.".into());
        }
        // Confirm the repository is still associated with this path before every launch.
        w.terminal_folder(&state.code, id)?;
        let open = matches!(action, ProjectSession::Create { .. } | ProjectSession::Open(_));
        if (open || matches!(action, ProjectSession::Isolate { .. }))
            && !state.code.setup.as_ref().is_some_and(|s| s.phase == super::Phase::Creating)
        {
            w.drop_check(state);
        }
        match action {
            ProjectSession::Isolate { name, auto_name, parent, base, .. } => return self.create_isolated(folder, name, auto_name, parent, base, cx),
            ProjectSession::Merge { review, .. } => return self.finish_isolated(folder, Some(review), cx),
            // A worktree already removed outside the app can be forgotten. Its Git
            // references stay intact. Never interpret an access error as absence.
            ProjectSession::Close(_) if folder.isolated.is_some() && folder.path().try_exists().unwrap_or(true) => {
                return self.finish_isolated(folder, None, cx);
            }
            ProjectSession::Open(id) => state.code.activate_folder(&id),
            ProjectSession::Create { name, auto_name, .. } => state.code.add_folder_session(&folder, &name, auto_name)?,
            ProjectSession::Rename { id, name } => {
                if let Some(error) = state.code.session_name_error(&folder, &name, true) {
                    return Err(error.into());
                }
                if let Some(f) = state.code.folders.iter_mut().find(|f| f.id == id) {
                    f.name = name.trim().to_string();
                    f.auto_name = false;
                }
            }
            ProjectSession::Close(id) => {
                let tabs = state.code.tabs_of(&id).iter().map(|t| t.id.clone()).collect::<Vec<_>>();
                for tab in tabs {
                    self.tab_closed(&tab, cx);
                }
                self.state.workbench.code.remove_folder_session(&folder);
            }
        }
        if open {
            self.state.page = Page::Code;
            cx.emit(StoreEvent::OpenPage(Page::Code));
            if self.state.workbench.code.shells.is_empty() {
                self.find_programs(cx);
            }
        }
        self.save_sessions();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> ProjectFolder {
        ProjectFolder {
            id: "first".into(),
            workspace: "personal".into(),
            project: "one".into(),
            repository: "repo".into(),
            name: main_name(),
            auto_name: false,
            folder: "checkout".into(),
            shell: None,
            preferred: true,
            isolated: None,
        }
    }

    #[test]
    fn same_named_projects_reopen_only_the_registered_checkout() {
        use super::super::CodeLocation;
        use crate::workbench::WorkbenchState;
        use std::sync::Arc;
        let mut w = WorkbenchState::default();
        w.active_workspace = "personal".into();
        w.all_projects = Arc::new(serde_json::from_value(serde_json::json!([
            {"id":"one","workspace":"personal","name":"Shop",
             "repositories":[{"id":"repo","name":"api","path":"checkout"}]},
            {"id":"two","workspace":"org","name":"Shop",
             "repositories":[{"id":"other","name":"api","path":"second"}]}
        ])).unwrap());
        let remote = ProjectFolder {
            id: "remote".into(), workspace: "org".into(), project: "two".into(),
            repository: "other".into(), folder: "second".into(), ..base()
        };
        w.code.folders = vec![base(), remote];
        let target = CodeLocation::Folder("remote".into());
        assert!(target.available(&w, "org"));
        assert!(!target.available(&w, "personal"));
        for (project, repository, folder) in [
            ("one", "repo", "checkout"), ("two", "repo", "second"), ("two", "other", "moved")
        ] {
            let f = &mut w.code.folders[1];
            f.project = project.into();
            f.repository = repository.into();
            f.folder = folder.into();
            assert!(!target.available(&w, "org"));
        }
        assert!(w.code.tabs.is_empty() && w.code.direct.is_none());
    }

    #[test]
    fn empty_folder_sessions_are_distinct_history_destinations() {
        use super::super::CodeLocation;
        let second = ProjectFolder { id: "second".into(), preferred: false, ..base() };
        let mut code = CodeState { folders: vec![base(), second], ..Default::default() };
        code.activate_folder("first");
        let previous = code.location();
        code.activate_folder("second");
        let next = code.location();
        assert_ne!(previous, next);
        code.restore_location(&previous, None);
        assert_eq!(code.location(), CodeLocation::Folder("first".into()));
        code.restore_location(&next, None);
        assert_eq!(code.location(), CodeLocation::Folder("second".into()));
        assert!(code.tabs.is_empty() && code.active.is_none());
        assert_eq!(code.folders.len(), 2);
    }

    #[test]
    fn restored_paths_are_bound_to_the_session_and_shared_uses_the_project_root() {
        let data = std::env::temp_dir().join(commit_bird_core::workbench::new_id());
        let mut f = base();
        f.folder = data.join("project");
        f.id = commit_bird_core::workbench::new_id();
        f.isolated = Some(super::super::Isolation {
            path: data.join("parallel").join(&f.id),
            parent: "main".into(),
            base: "a".repeat(40),
        });
        let restored: ProjectFolder = serde_json::from_value(serde_json::to_value(&f).unwrap()).unwrap();
        assert_eq!(restored.tree(&data).unwrap().path(), f.path());
        assert!(restored.tree(&data.join("moved")).is_err());
        let mut code = CodeState::default();
        code.folders.push(restored);
        assert!(code.allow_launch(&f.id).is_err(), "Never silently fall back to the parent");
        code.add_folder_session(&f, "Shared work", false).unwrap();
        let shared = code.current_folder().unwrap();
        assert!(shared.isolated.is_none());
        assert_eq!(shared.path(), f.folder);
        f.id = commit_bird_core::workbench::new_id();
        assert!(f.tree(&data).is_err());
    }

    #[test]
    fn session_names_and_selection_are_scoped_to_the_checkout() {
        let f = base();
        let other = ProjectFolder {
            id: "second".into(),
            workspace: "team".into(),
            ..f.clone()
        };
        let mut code = CodeState::default();
        code.folders = vec![f.clone(), other.clone()];
        assert!(code.add_folder_session(&f, "  MAIN ", false).is_err());
        assert!(code.add_folder_session(&f, " ", false).is_err());
        assert!(code.add_folder_session(&f, &"a".repeat(61), false).is_err());
        assert!(code.session_name_error(&f, "main", true).is_none());
        code.add_folder_session(&f, "  Release ", false).unwrap();
        let new = code.current_folder().unwrap().clone();
        assert_eq!(new.name, "Release");
        assert_eq!(new.folder, f.folder);
        assert_ne!(new.id, f.id);
        assert_eq!(code.preferred_folder("personal", "one", "repo").unwrap().id, new.id);
        assert_eq!(code.preferred_folder("team", "one", "repo").unwrap().id, other.id);
        assert!(code.session_name_error(&other, "release", false).is_none());
        code.remove_folder_session(&new);
        assert_eq!(code.current_folder().unwrap().id, f.id);
        code.remove_folder_session(&f);
        assert!(code.current_folder().is_none() && code.active.is_none());
        assert_eq!(code.folders[0].id, other.id);
    }
}
