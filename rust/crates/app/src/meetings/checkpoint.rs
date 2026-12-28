//! Keep completed words locally even if the process exits before End.
use crate::controller::Store;
use commit_bird_ai::live::LiveSession;
use commit_bird_core::history::{MeetingHistory, now_ms, write_private_json};
use commit_bird_core::review::Review;
use commit_bird_core::workbench::{is_id, new_id};
use gpui_kit::Context;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::{fs, io::ErrorKind};

const DIR: &str = "interrupted-captures";

#[derive(Serialize, Deserialize)]
struct Snapshot {
    started: i64,
    updated: i64,
    transcript: String,
    marks: Vec<(usize, i64)>,
    #[serde(default)]
    review: Option<Review>,
    owner: String,
    project: Option<String>,
}

#[derive(Default)]
struct Queue {
    pending: Option<Snapshot>,
    writing: bool,
    closed: bool,
    failed: bool,
}

pub(crate) struct Checkpoint {
    pub id: String,
    pub review: Review,
    pub offset: u64,
    pub seen: usize,
    // A synchronous acknowledgement of a reviewer edit must finish after
    // any older background write. Audio capture continues on its own thread.
    gate: Arc<Mutex<()>>,
    queue: Arc<Mutex<Queue>>,
}

impl Default for Checkpoint {
    fn default() -> Self {
        let id = new_id();
        Self {
            review: Review::empty(&id),
            offset: 0,
            seen: 0,
            gate: Default::default(),
            id,
            queue: Default::default(),
        }
    }
}

fn drain(queue: &Mutex<Queue>, gate: &Mutex<()>, file: &Path) {
    loop {
        let _write = gate.lock().unwrap();
        let snapshot = {
            let mut q = queue.lock().unwrap();
            let Some(snapshot) = q.pending.take() else {
                q.writing = false;
                return;
            };
            snapshot
        };
        let failed = write_private_json(file, &snapshot).is_err();
        let mut q = queue.lock().unwrap();
        q.failed = failed;
        if q.closed {
            let _ = fs::remove_file(file);
            return;
        }
    }
}

fn restore(
    history: &MeetingHistory,
    id: &str,
    snapshot: &Snapshot,
    prepare: impl FnOnce() -> Result<(), String>,
) -> Result<bool, String> {
    if !is_id(id)
        || (snapshot.transcript.trim().is_empty() && snapshot.review.is_none())
        || snapshot.updated < snapshot.started
    {
        return Err("Invalid recording checkpoint.".into());
    }
    if history
        .dir()
        .join(format!("{id}.json"))
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        // The process may have exited after saving the final transcript.
        let existing = history.get(id)?;
        if existing.id != id || existing.started_at != snapshot.started {
            return Err("The recording conflicts with a saved meeting.".into());
        }
        return Ok(false);
    }
    // Establish the original scope and retry policy before the meeting becomes
    // visible in search. A failed link must never expose it in Personal.
    prepare()?;
    if !snapshot.marks.is_empty() {
        write_private_json(
            &history.time_file(id)?,
            &(snapshot.started, &snapshot.marks),
        )?;
    }
    history.save_reviewed(
        id,
        None,
        snapshot.started,
        snapshot.updated,
        &snapshot.transcript,
        snapshot.review.as_ref(),
        |_| Ok(()),
    )?;
    Ok(true)
}

impl Store {
    /// History treats a missing owner as Personal. Persist the owner before
    /// making a team recording visible, even on the last synchronous quit.
    pub(crate) fn link_capture_owner(&mut self) -> Result<(), String> {
        let Some(c) = &self.checkpoint else {
            return Ok(());
        };
        let w = &mut self.state.workbench;
        let Some(owner) = w.listening_workspace.clone() else {
            return Ok(());
        };
        if owner == commit_bird_core::workbench::PERSONAL_WORKSPACE {
            return Ok(());
        }
        self.workbench
            .as_mut()
            .ok_or("The meeting account is unavailable.")?
            .belongs_to(w, &c.id, Some(&owner))
    }

    pub(crate) fn capture_review(&mut self) -> Option<Review> {
        let c = self.checkpoint.as_mut()?;
        let plain = self.state.transcript.trim();
        if c.review.turns.is_empty() && !plain.is_empty() {
            c.review.append_plain(plain);
        }
        c.review.events = self
            .state
            .listening_status
            .events
            .iter()
            .map(|m| m.record())
            .collect();
        Some(c.review.clone())
    }

    pub(crate) fn receive_passages(&mut self, live: &LiveSession) {
        let Some(c) = self.checkpoint.as_mut() else {
            return;
        };
        let turns = live.passages(c.seen);
        if turns.is_empty() {
            return;
        }
        for mut t in turns {
            t.time = t.time.map(|(a, b)| (a + c.offset, b + c.offset));
            let paragraph = c.seen == 0;
            c.seen += 1;
            if let Err(e) = c.review.confirm(t, paragraph) {
                self.state.listen_problem = e;
                return;
            }
        }
        let plain = c.review.plain();
        self.set_confirmed_text(plain);
        self.checkpoint_transcript();
        self.sync_account();
    }

    pub(crate) fn set_confirmed_text(&mut self, text: String) {
        let before = std::mem::replace(&mut self.state.transcript, text.into());
        if let Some(c) = &self.checkpoint
            && let Some(start) = self.services.as_ref().and_then(|s| s.session_started_ms)
        {
            self.state.heard_at = c.review.marks(start).into();
        }
        if let Some(s) = self.services.as_mut()
            && !self.state.transcript.starts_with(before.as_ref())
        {
            // Preserve the context boundary after a correction to earlier text.
            if s.context_starts_at > 0 {
                s.context_starts_at = self.state.transcript.len();
            }
            if self.answered_through > 0 {
                self.answered_through = self.state.transcript.len();
            }
        }
        if !self.state.listening
            && let Some(s) = self.services.as_mut()
        {
            s.paused_transcript = self.state.transcript.to_string()
        }
    }

    pub(crate) fn review_record(&self, id: &str) -> Result<Review, String> {
        if self.state.access.locked() {
            return Err("Unlock this profile first.".into());
        }
        if let Some(c) = self.checkpoint.as_ref().filter(|c| c.id == id) {
            return Ok(c.review.clone());
        }
        self.services
            .as_ref()
            .ok_or("Profile unavailable.")?
            .history
            .review(id)
    }

    pub(crate) fn change_review(
        &mut self,
        id: &str,
        prior: &Review,
        edit: impl FnOnce(&mut Review) -> Result<(), String>,
        cx: &mut Context<Self>,
    ) -> Result<Review, String> {
        if prior.meeting != id || self.state.access.locked() {
            return Err("Reopen the meeting in its original profile.".into());
        }
        let live = self.checkpoint.as_ref().filter(|c| c.id == id);
        let current = live.map_or(prior, |c| &c.review);
        if current.generation != prior.generation {
            return Err("The meeting changed. Review the latest version.".into());
        }
        let mut next = current.clone();
        edit(&mut next)?;
        next.generation += 1;
        let s = self.services.as_ref().ok_or("Profile unavailable.")?;
        if let Some(c) = live {
            next.events = self
                .state
                .listening_status
                .events
                .iter()
                .map(|m| m.record())
                .collect();
            let text = next.plain();
            if !next.valid(id, &text) {
                return Err("Review data is invalid.".into());
            }
            let started = s.session_started_ms.ok_or("Recording ended.")?;
            let file = s.data_dir.join(DIR).join(format!("{id}.json"));
            let _write = c.gate.lock().unwrap();
            let mut q = c.queue.lock().unwrap();
            let w = &self.state.workbench;
            let owner = w.listening_destination().id;
            let snapshot = Snapshot {
                started,
                updated: now_ms().max(started),
                transcript: text.clone(),
                review: Some(next.clone()),
                marks: next.marks(started),
                project: w
                    .meeting_project()
                    .filter(|p| p.workspace == owner)
                    .map(|p| p.id.clone()),
                owner,
            };
            write_private_json(&file, &snapshot)
                .map_err(|_| "Could not save locally. Keep this editor open and retry.")?;
            q.pending = None;
            q.failed = false;
            drop(q);
            drop(_write);
            self.checkpoint.as_mut().unwrap().review = next.clone();
            if self.state.transcript.as_ref() != text {
                self.set_confirmed_text(text)
            }
        } else {
            if prior.turns != next.turns {
                next.recap_needs_review = true;
            }
            let m = s.history.commit_review(prior, &next)?;
            if matches!(&self.state.listening_status.save,crate::listening::Save::Saved(last) if last==id)
            {
                self.state.transcript = m.transcript.into();
                self.state.heard_at = next.marks(m.started_at).into();
            }
            self.history_changed(cx);
        }
        cx.notify();
        Ok(next)
    }

    pub(crate) fn checkpoint_transcript(&mut self) {
        let review = self.capture_review();
        let (Some(c), Some(s)) = (&self.checkpoint, &self.services) else {
            return;
        };
        let Some(started) = s.session_started_ms else {
            return;
        };
        if self.state.transcript.trim().is_empty()
            && review.as_ref().is_none_or(|r| r.generation == 0)
        {
            return;
        }
        let w = &self.state.workbench;
        let owner = w.listening_destination().id;
        let mut q = c.queue.lock().unwrap();
        if q.failed {
            self.state.listen_problem =
                "Could not back up this recording. Check free space before quitting.".into();
        }
        q.pending = Some(Snapshot {
            review,
            started,
            updated: now_ms().max(started),
            transcript: self.state.transcript.to_string(),
            marks: self.state.heard_at.as_ref().clone(),
            project: w
                .meeting_project()
                .filter(|p| p.workspace == owner)
                .map(|p| p.id.clone()),
            owner,
        });
        if !q.writing {
            q.writing = true;
            let queue = c.queue.clone();
            let gate = c.gate.clone();
            let file = s.data_dir.join(DIR).join(format!("{}.json", c.id));
            s.runtime
                .spawn_blocking(move || drain(&queue, &gate, &file));
        }
    }

    pub(crate) fn close_checkpoint(&mut self) {
        let (Some(c), Some(s)) = (self.checkpoint.take(), &self.services) else {
            return;
        };
        let mut q = c.queue.lock().unwrap();
        q.closed = true;
        q.pending = None;
        let _ = fs::remove_file(s.data_dir.join(DIR).join(format!("{}.json", c.id)));
    }

    pub(super) fn restore_captures(&mut self, cx: &mut Context<Self>) {
        let Some(s) = &self.services else { return };
        let entries = match fs::read_dir(s.data_dir.join(DIR)) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return,
            Err(_) => {
                return self.notify_user("Could not check for interrupted recordings.", true, cx);
            }
        };
        let mut recovered = false;
        let mut failed = false;
        for entry in entries {
            let result = (|| -> Result<(), String> {
                let entry = entry.map_err(|e| e.to_string())?;
                let file = entry.path();
                if file.extension().is_none_or(|x| x != "json") {
                    return Ok(());
                }
                if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
                    return Err("Unexpected recording entry.".into());
                }
                let id = file
                    .file_stem()
                    .and_then(|x| x.to_str())
                    .filter(|x| is_id(x))
                    .ok_or("Invalid recording name.")?;
                let snapshot: Snapshot =
                    serde_json::from_slice(&fs::read(&file).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let history = MeetingHistory::new(self.services.as_ref().unwrap().history.dir());
                recovered |= restore(&history, id, &snapshot, || {
                    let w = &mut self.state.workbench;
                    if !w.workspaces.iter().any(|owner| owner.id == snapshot.owner) {
                        return Err("The original meeting account is unavailable.".into());
                    }
                    let project = snapshot.project.clone().filter(|id| {
                        w.all_projects
                            .iter()
                            .any(|p| p.id == *id && p.workspace == snapshot.owner)
                            && snapshot.transcript.chars().count()
                                >= crate::workbench::auto::TRANSCRIPT_MIN
                    });
                    let service = self
                        .workbench
                        .as_mut()
                        .ok_or("The profile is unavailable.")?;
                    service.belongs_to(w, id, Some(&snapshot.owner))?;
                    self.remember_interrupted(id, project)
                })?;
                fs::remove_file(file).map_err(|e| e.to_string())
            })();
            failed |= result.is_err();
        }
        if recovered {
            self.history_changed(cx);
            self.notify_user(
                "Interrupted meeting recovered in Saved meetings. Review the transcript before retrying notes or drafts.",
                false,
                cx,
            );
        }
        if failed {
            self.notify_user(
                "Some interrupted recordings need attention. Check the local profile.",
                true,
                cx,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_capture_is_restored_once_without_overwriting_edits() {
        let root = std::env::temp_dir().join(new_id());
        let history = MeetingHistory::new(root.join("meetings"));
        let id = new_id();
        let snap = Snapshot {
            review: None,
            started: 1,
            updated: 2,
            transcript: "First words".into(),
            marks: vec![(0, 1)],
            owner: "personal".into(),
            project: None,
        };
        assert!(restore(&history, "../escape", &snap, || Ok(())).is_err());
        assert!(restore(&history, &id, &snap, || Err("Missing account".into())).is_err());
        assert!(history.get(&id).is_err());
        assert!(restore(&history, &id, &snap, || Ok(())).unwrap());
        let edited = history.edit(&id, "Edited", "Keep these notes").unwrap();
        assert!(
            !restore(&history, &id, &snap, || panic!(
                "must preserve existing scope"
            ))
            .unwrap()
        );
        assert_eq!(history.get(&id).unwrap(), edited);
        assert!(history.time_file(&id).unwrap().is_file());
        fs::remove_dir_all(root).unwrap();
    }
}
