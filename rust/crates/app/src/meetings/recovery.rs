//! Durable continuation of automatic meeting work. Never infer jobs from
//! blank notes: they may have been intentionally cleared or never requested.
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use commit_bird_core::history::{Meeting, write_private_json};
use commit_bird_core::workbench::is_id;
use gpui_kit::Context;
use serde::{Deserialize, Serialize};

use crate::controller::Store;
use crate::workbench::Message;

const DIRECTORY: &str = "meeting-recovery";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Phase {
    Pending,
    Failed,
    Done,
}

use Phase::*;

/// One small record per unfinished meeting. The transcript and notes stay in
/// history. Only the original project can receive these drafts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Work {
    pub notes: Phase,
    pub tickets: Phase,
    pub project: Option<String>,
    provider: String,
}

impl Work {
    fn new(project: Option<String>, provider: String) -> Self {
        Self {
            notes: Pending,
            tickets: if project.is_some() { Pending } else { Done },
            project,
            provider,
        }
    }

    fn complete(&self) -> bool {
        self.notes == Done && self.tickets == Done
    }

    /// A process can end between writing the result and deleting the record.
    fn reconcile(&mut self, has_notes: bool, has_tickets: bool, provider: &str) {
        if has_notes {
            self.notes = Done;
        }
        if has_tickets || self.project.is_none() {
            self.tickets = Done;
        }
        if self.provider != provider {
            // A new provider should never receive an old meeting on launch.
            self.require_retry();
        }
    }

    /// Keep completed steps and the original destination. A restored grant
    /// alone must never restart the interrupted provider requests.
    fn require_retry(&mut self) {
        if self.notes == Pending {
            self.notes = Failed;
        }
        if self.tickets == Pending {
            self.tickets = Failed;
        }
    }

    fn load(root: &Path) -> Result<BTreeMap<String, Self>, String> {
        let mut jobs = BTreeMap::new();
        let entries = match fs::read_dir(root.join(DIRECTORY)) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(jobs),
            Err(e) => return Err(e.to_string()),
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(id) = path
                .file_name()
                .and_then(|x| x.to_str())
                .and_then(|x| x.strip_suffix(".json"))
                .filter(|s| is_id(s))
            else {
                continue;
            };
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else { continue };
            let Ok(work) = serde_json::from_slice::<Self>(&bytes) else {
                continue;
            };
            if work.project.as_deref().is_none_or(is_id) {
                jobs.insert(id.to_owned(), work);
            }
        }
        Ok(jobs)
    }

    fn save(&self, root: &Path, id: &str) -> Result<(), String> {
        if !is_id(id) {
            return Err("Invalid meeting identifier.".into());
        }
        let path = root.join(DIRECTORY).join(format!("{id}.json"));
        if self.complete() {
            match fs::remove_file(path) {
                Err(e) if e.kind() != ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            }
        } else {
            write_private_json(&path, self)
        }
    }
}

impl Store {
    pub(crate) fn remember_work(
        &mut self,
        id: &str,
        project: Option<String>,
    ) -> Result<(), String> {
        if self.state.access.locked() {
            return self.remember_interrupted(id, project);
        }
        let work = Work::new(project, self.state.setting("AGENT_PROVIDER"));
        self.recovery.insert(id.to_owned(), work);
        self.persist_work(id)
    }

    pub(super) fn remember_interrupted(&mut self, id: &str, project: Option<String>) -> Result<(), String> {
        let mut work = Work::new(project, self.state.setting("AGENT_PROVIDER"));
        work.require_retry();
        self.recovery.insert(id.to_owned(), work);
        self.persist_work(id)
    }

    pub(crate) fn interrupt_meeting_work(&mut self, cx: &mut Context<Self>) {
        self.stop_ticket_requests();
        self.failed_notes.extend(self.pending_auto_notes.drain());
        if let Some(id) = self.rewriting_notes.take() {
            self.failed_notes.insert(id);
            self.state.busy = false;
        }
        let pending: Vec<_> = self.recovery.iter()
            .filter(|(_, work)| work.notes == Pending || work.tickets == Pending)
            .map(|(id, _)| id.clone())
            .collect();
        for id in pending {
            self.update_work(&id, Work::require_retry, cx);
        }
    }

    fn persist_work(&mut self, id: &str) -> Result<(), String> {
        let (Some(s), Some(work)) = (&self.services, self.recovery.get(id)) else {
            return Ok(());
        };
        let result = work.save(&s.data_dir, id);
        if work.complete() {
            self.recovery.remove(id);
        }
        result
    }

    pub(crate) fn update_work(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Work),
        cx: &mut Context<Self>,
    ) {
        let Some(work) = self.recovery.get_mut(id) else {
            return;
        };
        let before = work.clone();
        change(work);
        if *work == before && !work.complete() {
            return;
        }
        if let Err(e) = self.persist_work(id) {
            self.workbench_message(
                Message::error(format!("Could not save meeting progress. {e}")),
                cx,
            );
        }
        cx.notify();
    }

    pub(crate) fn recover_meetings(&mut self, cx: &mut Context<Self>) {
        let Some(s) = &self.services else { return };
        self.recovery = match Work::load(&s.data_dir) {
            Ok(jobs) => jobs,
            Err(e) => {
                return self.workbench_message(
                    Message::error(format!("Could not check unfinished meetings. {e}")),
                    cx,
                );
            }
        };
        self.restore_captures(cx);
        let provider = self.state.setting("AGENT_PROVIDER");
        for id in self.recovery.keys().cloned().collect::<Vec<_>>() {
            let s = self.services.as_ref().unwrap();
            let meeting = match s.history.get(&id) {
                Ok(m) if m.id == id => m,
                _ => {
                    // Never recreate a missing meeting. Leave unreadable files alone.
                    if !s
                        .history
                        .dir()
                        .join(format!("{id}.json"))
                        .try_exists()
                        .unwrap_or(true)
                    {
                        self.drop_work(&id, cx);
                    }
                    continue;
                }
            };
            let has_tickets = self.state.workbench.meeting_count(&id) > 0;
            self.update_work(
                &id,
                |work| work.reconcile(!meeting.notes.is_empty(), has_tickets, &provider),
                cx,
            );
            let Some(work) = self.recovery.get(&id) else {
                continue;
            };
            match work.notes {
                Pending => self.write_recap(meeting, cx),
                Failed => {
                    self.failed_notes.insert(id.clone());
                    self.resume_drafts(&id, cx);
                }
                Done => self.resume_drafts(&id, cx),
            }
        }
    }

    pub(crate) fn drop_work(&mut self, id: &str, cx: &mut Context<Self>) {
        self.remove_queued_drafts(id);
        self.update_work(
            id,
            |work| {
                work.notes = Done;
                work.tickets = Done;
            },
            cx,
        );
    }

    pub(crate) fn drafts_finished(&mut self, id: &str, failed: bool, cx: &mut Context<Self>) {
        self.remove_queued_drafts(id);
        let made = self.state.workbench.meeting_count(id) > 0;
        self.update_work(
            id,
            |work| work.tickets = if failed && !made { Failed } else { Done },
            cx,
        );
    }

    pub(crate) fn retry_recap(&mut self, id: &str, cx: &mut Context<Self>) {
        self.restore_captures(cx);
        let provider = self.state.setting("AGENT_PROVIDER");
        self.update_work(
            id,
            |work| {
                work.notes = Pending;
                work.provider = provider;
            },
            cx,
        );
    }

    pub(crate) fn retry_drafts(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.recovery.get(id).is_some_and(|w| w.tickets == Failed) {
            return;
        }
        self.restore_captures(cx);
        let provider = self.state.setting("AGENT_PROVIDER");
        self.update_work(
            id,
            |w| {
                w.tickets = Pending;
                w.provider = provider;
            },
            cx,
        );
        self.resume_drafts(id, cx);
    }

    /// On system shutdown there may be no GPUI event loop left to run jobs.
    pub(crate) fn defer_work(&mut self, meeting: &Meeting, workspace: Option<&str>) {
        let Some(w) = self.workbench.as_mut() else {
            return;
        };
        let project = w
            .plan_auto(&mut self.state.workbench, meeting, workspace)
            .ok()
            .flatten()
            .map(|p| p.project)
            .filter(|id| self.state.workbench.meeting_project().is_some_and(|p| p.id == *id));
        let _ = self.remember_work(&meeting.id, project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use commit_bird_core::workbench::new_id;

    #[test]
    fn pending_work_survives_restart_and_finishing_removes_only_its_record() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let id = new_id();
        let mut work = Work::new(Some(new_id()), "openai".into());
        assert!(Work::load(root).unwrap().is_empty());
        work.save(root, &id).unwrap();
        let other = new_id();
        let mut failed = Work::new(None, "openai".into());
        failed.notes = Failed;
        failed.save(root, &other).unwrap();
        let jobs = Work::load(root).unwrap();
        assert_eq!(jobs[&id], work);
        assert_eq!(jobs[&other], failed);
        work.reconcile(true, false, "openai");
        assert_eq!((work.notes, work.tickets), (Done, Pending));
        work.reconcile(true, true, "openai");
        work.save(root, &id).unwrap();
        work.save(root, &id).unwrap();
        assert_eq!(Work::load(root).unwrap(), BTreeMap::from([(other, failed)]));
    }

    #[test]
    fn a_corrupt_record_cannot_hide_another_meeting_or_supply_a_path() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let id = new_id();
        let work = Work::new(None, "openai".into());
        assert!(work.save(root, "../other").is_err());
        work.save(root, &id).unwrap();
        fs::write(root.join(DIRECTORY).join(format!("{}.json", new_id())), "{").unwrap();
        write_private_json(&root.join(DIRECTORY).join("bad-id.json"), &work).unwrap();
        Work::new(Some("../other".into()), "openai".into())
            .save(root, &new_id())
            .unwrap();
        assert_eq!(Work::load(root).unwrap(), BTreeMap::from([(id, work)]));
    }

    #[test]
    fn restoring_access_or_restarting_does_not_send_interrupted_steps() {
        let temp = tempfile::tempdir().unwrap();
        let project = new_id();
        for (notes, tickets, expected) in [
            (Pending, Pending, (Failed, Failed)),
            (Done, Pending, (Done, Failed)),
            (Pending, Done, (Failed, Done)),
            (Failed, Pending, (Failed, Failed)),
        ] {
            let id = new_id();
            let mut work = Work::new(Some(project.clone()), "openai".into());
            (work.notes, work.tickets) = (notes, tickets);
            work.require_retry();
            work.save(temp.path(), &id).unwrap();
            let mut saved = Work::load(temp.path()).unwrap().remove(&id).unwrap();
            saved.reconcile(notes == Done, tickets == Done, "openai");
            saved.require_retry();
            assert_eq!((saved.notes, saved.tickets), expected);
            assert_eq!(saved.project.as_ref(), Some(&project));
        }
    }

    #[test]
    fn changed_provider_requires_retry_and_existing_notes_are_kept() {
        let mut work = Work::new(Some(new_id()), "openai".into());
        work.reconcile(false, false, "codex");
        assert_eq!((work.notes, work.tickets), (Failed, Failed));
        work.reconcile(false, false, "openai");
        assert_eq!((work.notes, work.tickets), (Failed, Failed));
        work.reconcile(true, false, "codex");
        assert_eq!((work.notes, work.tickets), (Done, Failed));
        let mut recap_only = Work::new(None, "openai".into());
        recap_only.reconcile(true, false, "openai");
        assert!(recap_only.complete());
    }
}
