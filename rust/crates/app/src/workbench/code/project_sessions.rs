//! Each project session is a group of terminal tabs pointing at one existing checkout.
//! A new session has its own id. It never creates or removes a directory or worktree.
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
    pub(super) fn preferred_folder(&self, workspace: &str, project: &str, repository: &str) -> Option<&ProjectFolder> {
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

    pub fn session_name_error(&self, folder: &ProjectFolder, name: &str, rename: bool) -> Option<&'static str> {
        let name = name.trim();
        if name.is_empty() {
            return Some("Enter a session name.");
        }
        if name.chars().count() > 60 || name.chars().any(char::is_control) {
            return Some("Use up to 60 characters on one line.");
        }
        let key = name.to_lowercase();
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

    fn add_folder_session(&mut self, from: &ProjectFolder, name: &str) -> Result<(), String> {
        if let Some(error) = self.session_name_error(from, name, false) {
            return Err(error.into());
        }
        let id = copilot_core::workbench::new_id();
        self.folders.push(ProjectFolder {
            id: id.clone(),
            name: name.trim().to_string(),
            preferred: false,
            ..from.clone()
        });
        self.activate_folder(&id);
        Ok(())
    }

    fn remove_folder_session(&mut self, folder: &ProjectFolder) {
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
    pub(super) fn project_session(&mut self, action: ProjectSession, cx: &mut Context<Self>) -> Result<(), String> {
        if self.state.stealth || self.state.focus_active() {
            return Ok(());
        }
        let id = match &action {
            ProjectSession::Open(id) | ProjectSession::Close(id) | ProjectSession::Rename { id, .. } => id,
            ProjectSession::Create { from, .. } => from,
        };
        let state = &mut self.state.workbench;
        let Some(w) = self.workbench.as_mut() else { return Ok(()) };
        let folder = state
            .code
            .folder(id)
            .filter(|f| f.workspace == state.active_workspace)
            .cloned()
            .ok_or("This session is no longer in the current workspace.")?;
        // Confirm the repository is still associated with this path before every launch.
        w.terminal_folder(&state.code, id)?;
        let open = matches!(action, ProjectSession::Create { .. } | ProjectSession::Open(_));
        if open && !state.code.setup.as_ref().is_some_and(|s| s.phase == super::Phase::Creating) {
            w.drop_check(state);
        }
        match action {
            ProjectSession::Open(id) => state.code.activate_folder(&id),
            ProjectSession::Create { name, .. } => state.code.add_folder_session(&folder, &name)?,
            ProjectSession::Rename { id, name } => {
                if let Some(error) = state.code.session_name_error(&folder, &name, true) {
                    return Err(error.into());
                }
                if let Some(f) = state.code.folders.iter_mut().find(|f| f.id == id) {
                    f.name = name.trim().to_string();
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
            folder: "checkout".into(),
            shell: None,
            preferred: true,
        }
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
        assert!(code.add_folder_session(&f, "  MAIN ").is_err());
        assert!(code.add_folder_session(&f, " ").is_err());
        assert!(code.add_folder_session(&f, &"a".repeat(61)).is_err());
        assert!(code.session_name_error(&f, "main", true).is_none());
        code.add_folder_session(&f, "  Release ").unwrap();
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
