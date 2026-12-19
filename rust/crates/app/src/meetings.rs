//! The end of a meeting, the same for every source: it is saved, gets its notes, and then the
//! draft tickets that were asked for.
use copilot_core::history::Meeting;
use gpui_kit::Context;

use crate::controller::Store;

impl Store {
    /// Saves what was said and starts what follows. Every source of a meeting ends here. The
    /// project for the tickets is the one that is chosen now, not when the notes are there.
    pub(crate) fn save_meeting(&mut self, started: i64, transcript: &str, cx: &mut Context<Self>) -> Result<Meeting, String> {
        let Some(s) = self.services.as_mut() else { return Err("Meetings cannot be saved in preview mode.".into()) };
        let meeting = s.history.add(started, transcript)?;
        self.history_changed(cx);
        let tickets = self.plan_auto_tickets(&meeting, cx);
        let Some(s) = self.services.as_mut() else { return Ok(meeting) };
        let Ok(provider) = s.provider() else {
            self.queue_auto_tickets(tickets, cx);
            return Ok(meeting);
        };
        let (language, of) = (s.output_language(), meeting.clone());
        let job = s.runtime.spawn(async move { copilot_ai::notes::meeting_notes(provider.as_ref(), &of.transcript, &language).await.map(|notes| (of, notes)) });
        cx.spawn(async move |this, cx| {
            let notes = job.await;
            let _ = this.update(cx, |store, cx| {
                if let Ok(Ok((meeting, notes))) = notes {
                    if let Some(s) = store.services.as_mut().filter(|_| !notes.is_empty()) {
                        let _ = s.history.edit(&meeting.id, &meeting.title, &notes);
                    }
                    store.history_changed(cx);
                }
                // With notes, without them, or after an error.
                store.queue_auto_tickets(tickets, cx);
            });
        })
        .detach();
        Ok(meeting)
    }
}
