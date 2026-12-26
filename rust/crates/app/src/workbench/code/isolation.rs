//! A project keeps its registered root. Only terminal launches and change views
//! use the linked worktree. No ticket, remote, or automatic staging is involved.
use super::{CodeState, Context, Message, Page, ProjectFolder, Store, TabKind, terminals};
use commit_bird_platform::git::{Cancel, ParallelReview, ParallelTree};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Isolation {
    pub path: PathBuf,
    pub parent: String,
    pub base: String,
}

impl ProjectFolder {
    pub fn path(&self) -> &Path {
        self.isolated.as_ref().map_or(&self.folder, |i| &i.path)
    }

    pub(crate) fn tree(&self, data: &Path) -> Result<ParallelTree, String> {
        let tree = ParallelTree::new(&self.folder, &data.join("parallel"), &self.id)?;
        if !self.isolated.as_ref().is_some_and(|i| i.path == tree.path()) {
            return Err("This workspace is outside the session directory.".into());
        }
        Ok(tree)
    }
}

impl CodeState {
    pub fn project_status(&self, id: &str) -> String {
        if let Some((_, action)) = self.project_job.as_ref().filter(|(key, _)| key == id) {
            return (*action).into();
        }
        let tabs = self.tabs_of(id);
        if tabs.iter().any(|t| t.bell) {
            return "Needs attention".into();
        }
        if tabs.iter().any(|t| t.starting) {
            return "Starting…".into();
        }
        let mut active = tabs.iter().filter(|t| t.running && t.program);
        if let Some(t) = active.next() {
            let n = active.count() + 1;
            if n > 1 {
                return format!("{n} running");
            }
            return match t.kind {
                TabKind::Cli(k) if !self.finished_clis.contains(&t.id) => format!("{} running", k.label()),
                _ => "Running".into(),
            };
        }
        if tabs.iter().any(|t| t.running && matches!(t.kind, TabKind::Cli(_))) {
            return "CLI exited".into();
        }
        if tabs.iter().any(|t| t.running) {
            return "Shell ready".into();
        }
        if tabs.is_empty() { "Ready".into() } else { "Stopped".into() }
    }

    pub(super) fn allow_launch(&self, id: &str) -> Result<(), String> {
        if let Some(f) = self.folder(id).filter(|f| f.isolated.is_some())
            && (!f.path().join(".git").is_file() || f.path().is_symlink())
        {
            return Err(format!(
                "The isolated worktree is missing at {}. Restore it before starting a terminal.",
                f.path().display()
            ));
        }
        if self.project_job.as_ref().is_some_and(|(key, _)| key == id) {
            return Err("Wait for this workspace operation to finish.".into());
        }
        Ok(())
    }
}

impl Store {
    pub(crate) fn project_tree(&self, folder: &ProjectFolder) -> Result<ParallelTree, String> {
        folder.tree(&self.services.as_ref().ok_or("Storage is unavailable.")?.data_dir)
    }

    fn project_done(&mut self, message: Message, cx: &mut Context<Self>) {
        self.state.workbench.code.project_job = None;
        self.save_sessions();
        self.code_changed(cx);
        self.workbench_message(message, cx);
    }

    pub(super) fn create_isolated(
        &mut self,
        source: ProjectFolder,
        name: String,
        auto_name: bool,
        parent: String,
        base: String,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let place = self.workbench.as_ref().ok_or("Workbench unavailable.")?.place();
        let code = &mut self.state.workbench.code;
        if let Some(error) = code.session_name_error(&source, &name, false) {
            return Err(error.into());
        }
        let id = commit_bird_core::workbench::new_id();
        let root = self.services.as_ref().ok_or("Storage is unavailable.")?.data_dir.join("parallel");
        let tree = ParallelTree::new(&source.folder, &root, &id)?;
        let from = source.id.clone();
        let session = ProjectFolder {
            id: id.clone(),
            name: name.trim().to_owned(),
            auto_name,
            preferred: false,
            isolated: Some(Isolation {
                path: tree.path().to_owned(),
                parent: parent.clone(),
                base: base.clone(),
            }),
            ..source
        };
        code.project_job = Some((from.clone(), "Creating workspace…"));
        code.activate_folder(&from);
        self.state.page = Page::Code;
        cx.emit(super::StoreEvent::OpenPage(Page::Code));
        if code.shells.is_empty() {
            self.find_programs(cx);
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let git = place.git().ok_or("Install Git or choose Shared.")?;
                    tree.create(&git, &parent, &base, &Cancel::new())
                })
                .await;
            let _ = this.update(cx, |store, cx| {
                let msg = match result {
                    Ok(()) => {
                        let name = session.name.clone();
                        let code = &mut store.state.workbench.code;
                        code.folders.push(session);
                        if store.state.page == Page::Code && code.direct.as_ref() == Some(&from) {
                            code.activate_folder(&id);
                        }
                        Message::info(format!("Created isolated workspace for {name}."))
                    }
                    Err(e) => Message::error(e),
                };
                store.project_done(msg, cx);
            });
        })
        .detach();
        Ok(())
    }

    pub(super) fn finish_isolated(
        &mut self,
        folder: ProjectFolder,
        review: Option<ParallelReview>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let tree = self.project_tree(&folder)?;
        let parent = folder.isolated.as_ref().ok_or("Choose an isolated session.")?.parent.clone();
        let place = self.workbench.as_ref().ok_or("Workbench unavailable.")?.place();
        let merge = review.is_some();
        let code = &mut self.state.workbench.code;
        if code.tabs_of(&folder.id).iter().any(|t| t.starting) {
            return Err("A terminal is starting. Try again once it opens.".into());
        }
        code.project_job = Some((folder.id.clone(), if merge { "Merging…" } else { "Closing…" }));
        cx.spawn(async move |this, cx| {
            let (target, branch) = (tree.clone(), parent.clone());
            // Check before stopping any processes. A refused close leaves tabs alive.
            let checked = cx
                .background_executor()
                .spawn(async move {
                    let git = place.git().ok_or("Git is unavailable.".to_string())?;
                    let c = Cancel::new();
                    if let Some(seen) = review {
                        target.merge(&git, &branch, &seen, &c)?;
                    }
                    target
                        .removable(&git, &branch, &c)
                        .map_err(|e| if merge { format!("Merged into {branch}. {e}") } else { e })?;
                    Ok::<_, String>(git)
                })
                .await;
            let git = match checked {
                Err(e) => {
                    let _ = this.update(cx, |store, cx| store.project_done(Message::error(e), cx));
                    return;
                }
                Ok(git) => git,
            };
            let Ok(ending) = this.update(cx, |store, cx| {
                let code = &mut store.state.workbench.code;
                let ids: Vec<_> = code.tabs_of(&folder.id).iter().map(|t| t.id.clone()).collect();
                let mut ending = Vec::new();
                for id in ids {
                    if let Some(live) = store.terminals.remove(&id) {
                        ending.push(live)
                    }
                    code.remove_tab(&id);
                }
                store.code_changed(cx);
                ending
            }) else {
                return;
            };
            let branch = parent.clone();
            let cleanup = cx
                .background_executor()
                .spawn(async move {
                    terminals::wait_until_gone(&ending);
                    if ending.iter().any(|t| t.is_running() || !t.processes().is_empty()) {
                        return Err("A terminal is still stopping. Close the session again when it has stopped.".into());
                    }
                    drop(ending);
                    // A final status and ancestry check catches edits made during shutdown.
                    tree.cleanup(&git, &branch, &Cancel::new())
                })
                .await;
            let _ = this.update(cx, |store, cx| {
                let msg = match cleanup {
                    Ok(warning) => {
                        store.state.workbench.code.remove_folder_session(&folder);
                        Message::info(warning.unwrap_or_else(|| {
                            if merge {
                                format!("Merged {} into {parent} and removed its workspace.", folder.name)
                            } else {
                                format!("Closed {} and removed its workspace.", folder.name)
                            }
                        }))
                    }
                    Err(e) => Message::error(if merge {
                        format!("Merged into {parent}. Workspace kept. {e}")
                    } else {
                        e
                    }),
                };
                store.project_done(msg, cx);
            });
        })
        .detach();
        Ok(())
    }
}
