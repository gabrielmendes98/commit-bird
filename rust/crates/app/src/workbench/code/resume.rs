//! A session snapshot is layout metadata only. Never serialize terminal contents,
//! command lines, generated titles or credentials. Restarting a process is explicit.
use super::{CodeState, ProjectFolder, Store, Tab, TabKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Serialize, Deserialize)]
struct Saved {
    folders: Vec<ProjectFolder>,
    tabs: Vec<(String, String, TabKind)>,
    last: BTreeMap<String, String>,
    active: Option<String>,
    #[serde(default)]
    direct: Option<String>,
    #[serde(default)]
    open: bool,
}
impl Saved {
    fn from_code(c: &CodeState) -> Self {
        Self {
            open: false,
            folders: c.folders.clone(),
            tabs: c.tabs.iter().map(|t| (t.id.clone(), t.session.clone(), t.kind)).collect(),
            last: c.last_tab.clone(),
            active: c.active.clone(),
            direct: c.direct.clone(),
        }
    }
    fn restore(self, w: &mut crate::workbench::WorkbenchState) {
        let c = &mut w.code;
        for folder in self.folders {
            if c.session(&folder.id).is_some() || c.folder(&folder.id).is_some() {
                continue;
            }
            if folder.linked_project(&w.all_projects).is_some() {
                c.folders.push(folder);
            }
        }
        for (id, session, kind) in self.tabs {
            if c.tab(&id).is_some() || (c.folder(&session).is_none() && c.session(&session).is_none()) {
                continue;
            }
            let name = match kind {
                TabKind::Cli(k) => k.label(),
                TabKind::Shell => "Terminal",
            }
            .to_string();
            c.tabs.push(Tab {
                id,
                session,
                kind,
                title: name.clone(),
                name,
                starting: false,
                running: false,
                program: false,
                exit: None,
                started_at: 0,
                bell: false,
            });
        }
        for (session, tab) in self.last {
            if c.tab(&tab).is_some_and(|t| t.session == session) {
                c.last_tab.insert(session, tab);
            }
        }
        if let Some(id) = self
            .direct
            .filter(|id| c.folder(id).is_some_and(|f| f.workspace == w.active_workspace))
        {
            c.activate_folder(&id);
            if let Some(active) = self.active.filter(|tab| c.tab(tab).is_some_and(|t| t.session == id)) {
                c.select(&active);
            }
        } else if let Some(id) = self.active
            && w.code.tab(&id).is_some_and(|tab| w.tab_available(tab)) {
            w.code.select(&id);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::WorkbenchState;

    #[test]
    fn old_folder_layout_opens_as_main_and_moved_checkouts_are_ignored() {
        let old = serde_json::json!({
            "folders": [{"id":"session-a","workspace":"personal","project":"project","repository":"repo","folder":"source","shell":null}],
            "tabs":[["shell","session-a","Shell"]], "last":{"session-a":"shell"},"active":"shell","open":true
        });
        let restore = |folder: &str| {
            let mut w = WorkbenchState::default();
            w.active_workspace = "personal".into();
            w.all_projects = std::sync::Arc::new(
                serde_json::from_value(serde_json::json!([{
                    "id":"project","name":"Project","workspace":"personal",
                    "repositories":[{"id":"repo","name":"Repo","path":folder}]
                }]))
                .unwrap(),
            );
            serde_json::from_value::<Saved>(old.clone()).unwrap().restore(&mut w);
            w.code
        };
        let mut current = restore("source");
        assert_eq!(current.current_folder().unwrap().name, "Main");
        assert_eq!(current.active.as_deref(), Some("shell"));
        assert!(!current.tabs[0].running);
        // Closing the restored tab removes it from every index, including
        // the persisted snapshot. Its project remains available to reopen.
        current.remove_tab("shell").unwrap();
        let saved = serde_json::to_value(Saved::from_code(&current)).unwrap();
        assert_eq!(saved["tabs"], serde_json::json!([]));
        assert_eq!(saved["last"], serde_json::json!({}));
        assert!(saved["active"].is_null());
        assert_eq!(saved["folders"][0]["id"], "session-a");
        let mut current = restore("source");
        let mut shell = current.tabs[0].clone();
        shell.id = "second".into();
        shell.title = "private terminal output".into();
        shell.running = true;
        shell.kind = TabKind::Cli(super::super::CliKind::Claude);
        current.tabs.push(shell);
        current.select("second");
        let json = serde_json::to_string(&Saved::from_code(&current)).unwrap();
        assert!(!json.contains("private terminal output"));
        let mut w = WorkbenchState::default();
        w.active_workspace = "personal".into();
        w.code.folders = current.folders;
        serde_json::from_str::<Saved>(&json).unwrap().restore(&mut w);
        assert_eq!(w.code.tabs.len(), 2);
        assert_eq!(w.code.active.as_deref(), Some("second"));
        assert!(w.code.tabs.iter().all(|t| !t.running && !t.starting));

        let moved = restore("new-path");
        assert!(moved.tabs.is_empty() && moved.folders.is_empty() && moved.active.is_none());
    }
}

impl Store {
    pub(crate) fn save_sessions(&self) -> bool {
        if self.layout_save_blocked || !self.started { return false; }
        let Some(s) = &self.services else { return false };
        let file = s.data_dir.join("terminal-layout.json");
        let mut snapshot = Saved::from_code(&self.state.workbench.code);
        snapshot.open = self.state.page == crate::model::Page::Code;
        if let Err(e) = commit_bird_core::history::write_private_json(&file, &snapshot) {
            eprintln!("Unable to save terminal layout: {e}");
            return false;
        }
        true
    }
    pub(crate) fn restore_sessions(&mut self) {
        let Some(s) = &self.services else { return };
        let file = s.data_dir.join("terminal-layout.json");
        let bytes = match std::fs::read(&file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => {
                self.layout_save_blocked = true;
                if let Some(w) = &mut self.workbench {
                    w.problems.push("Could not read the saved terminal layout. The file was left untouched.".into());
                }
                return;
            }
        };
        let mut unresolved = true;
        if let Ok(mut snapshot) = serde_json::from_slice::<Saved>(&bytes) {
            let open = snapshot.open;
            let expected = (snapshot.folders.len(), snapshot.tabs.len());
            snapshot.folders.retain(|f| f.isolated.is_none() || f.tree(&s.data_dir).is_ok());
            snapshot.restore(&mut self.state.workbench);
            let code = &self.state.workbench.code;
            unresolved = expected != (code.folders.len(), code.tabs.len());
            if open && (code.active.is_some() || code.current_folder().is_some()) && !self.state.focus_active() && !self.state.stealth {
                self.state.page = crate::model::Page::Code;
            }
        }
        if unresolved {
            // Do not replace an older recovery copy with data from another startup.
            let backup = s.data_dir.join("terminal-layout.unresolved");
            let kept = match std::fs::read(&backup) {
                Ok(previous) => previous == bytes,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound =>
                    commit_bird_core::paths::write_file_atomic(&backup, &bytes).is_ok(),
                Err(_) => false,
            };
            self.layout_save_blocked = !kept;
            if let Some(w) = &mut self.workbench {
                w.problems.push(if kept {
                    "Some saved terminals could not be restored. The original layout is in terminal-layout.unresolved."
                } else {
                    "The previous layout needs attention. Saving terminal layouts is paused to preserve the original."
                }.into());
            }
        }
    }
}
