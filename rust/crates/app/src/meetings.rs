//! The end of a meeting, the same for every source: it is saved, gets its notes, and then the
//! draft tickets that were asked for. A transcript from a file is one of the sources.
mod recovery;
mod checkpoint;
pub(crate) use checkpoint::Checkpoint;
pub(crate) use recovery::{Phase, Work};

use std::path::PathBuf;

use commit_bird_core::history::{Meeting, now_ms};
use commit_bird_core::workbench::meetings::{MeetingExtras, Source};
use commit_bird_core::workbench::transcript_file::{ImportedTranscript, read_transcript};
use gpui_kit::{Context, PathPromptOptions};

use crate::controller::{Store, StoreEvent};
use crate::workbench::{Message, quoted};

/// What a source delivers when its meeting is over.
#[derive(Default)]
pub(crate) struct Ended {
    /// With an end of its own it was not heard just now.
    pub past: Option<(String, i64)>,
    pub started: i64,
    pub transcript: String,
    pub extras: MeetingExtras,
    /// Captured at the start of listening, import, room or agent dispatch.
    pub workspace: Option<String>,
}

impl Store {
    /// Saves what was said and starts what follows. Every source of a meeting ends here. The
    /// project for the tickets is the one that is chosen now, not when the notes are there.
    pub(crate) fn save_meeting(&mut self, ended: Ended, cx: &mut Context<Self>) -> Result<Meeting, String> {
        self.archive_meeting(ended, false, None, cx)
    }

    pub(crate) fn archive_meeting(&mut self, ended: Ended, defer: bool, capture_id: Option<String>, cx: &mut Context<Self>) -> Result<Meeting, String> {
        let review=if capture_id.is_some(){self.capture_review()}else{None};
        let Some(s) = self.services.as_ref() else { return Err("Meetings cannot be saved in preview mode.".into()) };
        let id = capture_id.unwrap_or_else(commit_bird_core::workbench::new_id);
        let (title, end) = ended.past.as_ref().map_or_else(
            || (None, now_ms()), |(title, end)| (Some(title.as_str()), *end),
        );
        let owner = ended.workspace.unwrap_or_else(|| self.state.workbench.active().id);
        let mut review=review.unwrap_or_else(||commit_bird_core::review::Review::legacy(&id,ended.transcript.trim()));
        // Only an explicit speaker supplied by the source qualifies as a voice group.
        if !ended.extras.speakers.is_empty(){
            for t in &mut review.turns {
                if let Some((name,_))=commit_bird_core::workbench::meetings::speaker_of(&t.text,&ended.extras.speakers){
                    t.voice=ended.extras.speakers.iter().position(|p|p.name==name).map(|i|i as u32+1);
                }
            }
        }
        let meeting = s.history.save_reviewed(&id, title, ended.started, end, &ended.transcript,Some(&review), |id| {
            if owner != commit_bird_core::workbench::PERSONAL_WORKSPACE {
                self.workbench.as_mut().ok_or("The original meeting account is unavailable.")?
                    .belongs_to(&mut self.state.workbench, id, Some(&owner))?;
            }
            Ok(())
        })?;
        let direct = matches!(ended.extras.source, Source::Listen | Source::Import);
        if let Some(Err(e)) = self.workbench.as_mut().map(|w| w.keep_extras(&mut self.state.workbench, &meeting.id, Some(ended.extras))) {
            self.workbench_message(Message::error(format!("The names in {} could not be saved. {e}", quoted(&meeting.title))), cx);
        }
        let project = self.plan_auto_tickets(&meeting, Some(&owner), cx).map(|p| p.project)
            .filter(|id| !direct || self.state.workbench.meeting_project().is_some_and(|p| p.id == *id));
        let saved = self.remember_work(&meeting.id, project);
        self.history_changed(cx);
        if let Err(e) = &saved {
            self.workbench_message(Message::error(format!("Transcript saved. Keep the app open until processing finishes. {e}")), cx);
        }
        if !meeting.transcript.is_empty() && (!defer || saved.is_err()) {
            self.write_recap(meeting.clone(), cx);
        }
        Ok(meeting)
    }

    pub(super) fn write_recap(&mut self, meeting: Meeting, cx: &mut Context<Self>) {
        let Some(access) = self.device_action() else { return };
        let Some(s) = self.services.as_mut() else { return };
        let Ok(provider) = s.provider() else {
            self.failed_notes.insert(meeting.id.clone());
            self.update_work(&meeting.id, |w| w.notes = Phase::Failed, cx);
            return self.resume_drafts(&meeting.id, cx);
        };
        let language = s.output_language();
        let id = meeting.id.clone();
        self.pending_auto_notes.insert(id.clone());
        let cancel = access.child_token();
        let job = s.runtime.spawn(async move {
            commit_bird_ai::notes::meeting_recap_with_cancel(provider.as_ref(), &meeting, &language, cancel)
                .await.map(|recap| (meeting, recap))
        });
        cx.spawn(async move |this, cx| {
            let notes = job.await;
            let _ = this.update(cx, |store, cx| {
                if access.is_cancelled() { return; }
                if store.pending_auto_notes.remove(&id) {
                    match notes {
                        Ok(Ok((meeting, recap))) if !recap.notes.trim().is_empty() => store.apply_recap(&meeting, &recap, cx),
                        _ => { store.failed_notes.insert(id.clone()); }
                    }
                    let failed = store.failed_notes.contains(&id);
                    store.update_work(&id, |w| w.notes = if failed { Phase::Failed } else { Phase::Done }, cx);
                }
                store.resume_drafts(&id, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Both automatic notes and explicit rewrites finish here. The store
    /// serializes this read and write with Save and Delete, without an await.
    pub(crate) fn apply_recap(&mut self, requested: &Meeting, recap: &commit_bird_ai::notes::Recap, cx: &mut Context<Self>) {
        let Some(s) = &self.services else { return };
        match s.history.apply_generated_recap(requested, &recap.notes, recap.title.as_deref()) {
            Ok(Some(m)) => {
                cx.emit(StoreEvent::RecapGenerated { id: m.id, title: m.title, notes: m.notes });
                self.history_changed(cx);
            }
            Ok(None) => self.notify_user("The meeting changed while notes were generated. Your edits were kept.", false, cx),
            Err(e) => {
                self.failed_notes.insert(requested.id.clone());
                self.notify_user(e, true, cx);
            }
        }
    }

    /// The names go with the meeting that was deleted.
    pub(crate) fn forget_speakers(&mut self, meeting: &str) {
        if let Some(w) = self.workbench.as_mut() {
            let _ = w.keep_extras(&mut self.state.workbench, meeting, None);
        }
    }

    pub(crate) fn choose_transcript(&mut self, cx: &mut Context<Self>) {
        if self.state.stealth {
            return self.notify_user("Turn off stealth mode before importing a transcript.", true, cx);
        }
        let Some(access) = self.device_action() else { return };
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Import a transcript".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await.map(|chosen| chosen.map(|paths| paths.and_then(|p| p.into_iter().next()))) {
                let _ = this.update(cx, |store, cx| {
                    if !access.is_cancelled() { store.import_transcript(path, cx); }
                });
            }
        })
        .detach();
    }

    /// Reads the file in the background, saves it as a meeting and shows it.
    pub(crate) fn import_transcript(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(access) = self.device_action() else { return };
        if self.state.stealth { return; }
        let Some(s) = self.services.as_ref() else { return self.notify_user("This action is not available in preview mode.", true, cx) };
        let workspace = self.state.workbench.listening_destination().id;
        let reading = s.runtime.spawn_blocking(move || read_transcript(&path, now_ms()));
        cx.spawn(async move |this, cx| {
            let read = reading.await.unwrap_or_else(|_| Err("The file could not be read.".into()));
            let _ = this.update(cx, |store, cx| {
                if access.is_cancelled() || store.state.stealth { return; }
                match read.and_then(|file| store.save_import(file, workspace, cx)) {
                    Ok(m) => {
                        store.workbench_message(Message::info(format!("{} was imported.", quoted(&m.title))), cx);
                        if store.state.page == crate::model::Page::History {
                            cx.emit(StoreEvent::MeetingOpened { times: Some((m.started_at, m.ended_at)), id: m.id, title: m.title, notes: m.notes, transcript: m.transcript });
                        }
                    }
                    Err(e) => store.workbench_message(Message::error(format!("The transcript could not be imported. {e}")), cx),
                }
            });
        })
        .detach();
    }

    fn save_import(&mut self, file: ImportedTranscript, workspace: String, cx: &mut Context<Self>) -> Result<Meeting, String> {
        let extras = MeetingExtras { source: Source::Import, speakers: file.speakers };
        self.save_meeting(Ended { past: Some((file.title, file.ended_at)), started: file.started_at, transcript: file.transcript, extras, workspace: Some(workspace) }, cx)
    }
}
