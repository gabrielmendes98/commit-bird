//! The end of a meeting, the same for every source: it is saved, gets its notes, and then the
//! draft tickets that were asked for. A transcript from a file is one of the sources.
use std::path::PathBuf;

use copilot_core::history::{Meeting, now_ms};
use copilot_core::workbench::meetings::{MeetingExtras, Source};
use copilot_core::workbench::transcript_file::{ImportedTranscript, read_transcript};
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
    /// The workspace it was held in, when that is known: the one of a room.
    pub workspace: Option<String>,
}

impl Store {
    /// Saves what was said and starts what follows. Every source of a meeting ends here. The
    /// project for the tickets is the one that is chosen now, not when the notes are there.
    pub(crate) fn save_meeting(&mut self, ended: Ended, cx: &mut Context<Self>) -> Result<Meeting, String> {
        let Some(s) = self.services.as_mut() else { return Err("Meetings cannot be saved in preview mode.".into()) };
        let meeting = match &ended.past {
            Some((title, end)) => s.history.add_past(title, ended.started, *end, &ended.transcript)?,
            None => s.history.add(ended.started, &ended.transcript)?,
        };
        if let Some(Err(e)) = self.workbench.as_mut().map(|w| w.keep_extras(&mut self.state.workbench, &meeting.id, Some(ended.extras))) {
            self.workbench_message(Message::error(format!("The names in {} could not be saved. {e}", quoted(&meeting.title))), cx);
        }
        if let Some(Err(e)) = self.workbench.as_mut().map(|w| w.belongs_to(&mut self.state.workbench, &meeting.id, ended.workspace.as_deref())) {
            self.workbench_message(Message::error(format!("{} stayed in the Personal workspace. {e}", quoted(&meeting.title))), cx);
        }
        self.history_changed(cx);
        let tickets = self.plan_auto_tickets(&meeting, ended.workspace.as_deref(), cx);
        let Some(s) = self.services.as_mut() else { return Ok(meeting) };
        let Ok(provider) = s.provider() else {
            self.queue_auto_tickets(tickets, cx);
            return Ok(meeting);
        };
        let (language, of) = (s.output_language(), meeting.clone());
        let id = meeting.id.clone();
        self.pending_auto_notes.insert(id.clone());
        let job = s.runtime.spawn(async move { copilot_ai::notes::meeting_notes(provider.as_ref(), &of.transcript, &language).await.map(|notes| (of, notes)) });
        cx.spawn(async move |this, cx| {
            let notes = job.await;
            let _ = this.update(cx, |store, cx| {
                let current = store.pending_auto_notes.remove(&id);
                if current {
                    match notes {
                        Ok(Ok((meeting, notes))) if !notes.trim().is_empty() => store.apply_notes(&meeting, &notes, cx),
                        _ => { store.failed_notes.insert(id); }
                    }
                    cx.notify();
                }
                // With notes, without them, or after an error.
                store.queue_auto_tickets(tickets, cx);
            });
        })
        .detach();
        Ok(meeting)
    }

    /// Both automatic notes and explicit rewrites finish here. The store
    /// serializes this read and write with Save and Delete, without an await.
    pub(crate) fn apply_notes(&mut self, requested: &Meeting, notes: &str, cx: &mut Context<Self>) {
        let Some(s) = &self.services else { return };
        match s.history.apply_generated_notes(requested, notes) {
            Ok(Some(m)) => {
                cx.emit(StoreEvent::NotesGenerated { id: m.id, notes: m.notes });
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
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Import a transcript".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await.map(|chosen| chosen.map(|paths| paths.and_then(|p| p.into_iter().next()))) {
                let _ = this.update(cx, |store, cx| store.import_transcript(path, cx));
            }
        })
        .detach();
    }

    /// Reads the file in the background, saves it as a meeting and shows it.
    pub(crate) fn import_transcript(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(s) = self.services.as_ref() else { return self.notify_user("This action is not available in preview mode.", true, cx) };
        let reading = s.runtime.spawn_blocking(move || read_transcript(&path, now_ms()));
        cx.spawn(async move |this, cx| {
            let read = reading.await.unwrap_or_else(|_| Err("The file could not be read.".into()));
            let _ = this.update(cx, |store, cx| match read.and_then(|file| store.save_import(file, cx)) {
                Ok(m) => {
                    store.workbench_message(Message::info(format!("{} was imported.", quoted(&m.title))), cx);
                    if store.state.page == crate::model::Page::History {
                        cx.emit(StoreEvent::MeetingOpened { id: m.id, title: m.title, notes: m.notes, transcript: m.transcript });
                    }
                }
                Err(e) => store.workbench_message(Message::error(format!("The transcript could not be imported. {e}")), cx),
            });
        })
        .detach();
    }

    fn save_import(&mut self, file: ImportedTranscript, cx: &mut Context<Self>) -> Result<Meeting, String> {
        let extras = MeetingExtras { source: Source::Import, speakers: file.speakers };
        self.save_meeting(Ended { past: Some((file.title, file.ended_at)), started: file.started_at, transcript: file.transcript, extras, workspace: None }, cx)
    }
}
