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
        }
    }
    fn restore(self, w: &mut crate::workbench::WorkbenchState) {
        let c = &mut w.code;
        for folder in self.folders {
            if c.session(&folder.id).is_some() || c.folder(&folder.id).is_some() {
                continue;
            }
            if w.all_projects.iter().any(|p| {
                p.workspace == folder.workspace
                    && p.id == folder.project
                    && p.repositories
                        .iter()
                        .any(|r| r.id == folder.repository && r.path.as_ref() == Some(&folder.folder))
            }) {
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
        if let Some(id) = self.active {
            let here = c.tab(&id).is_some_and(|tab| {
                c.folder(&tab.session).is_some_and(|f| f.workspace == w.active_workspace)
                    || c.session(&tab.session).is_some_and(|s| s.workspace == w.active_workspace)
            });
            if here {
                c.select(&id);
            }
        }
    }
}
impl Store {
    pub(crate) fn save_sessions(&self) {
        let Some(s) = &self.services else { return };
        let file = s.data_dir.join("terminal-layout.json");
        let mut snapshot = Saved::from_code(&self.state.workbench.code);
        snapshot.open = self.state.page == crate::model::Page::Code;
        if let Err(e) = copilot_core::history::write_private_json(&file, &snapshot) {
            eprintln!("Unable to save terminal layout: {e}");
        }
    }
    pub(crate) fn restore_sessions(&mut self) {
        let Some(s) = &self.services else { return };
        if let Some(snapshot) = std::fs::read(s.data_dir.join("terminal-layout.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
        {
            let open = snapshot.open;
            snapshot.restore(&mut self.state.workbench);
            if open && self.state.workbench.code.active.is_some() && !self.state.focus_active() && !self.state.stealth {
                self.state.page = crate::model::Page::Code;
            }
        }
    }
}
