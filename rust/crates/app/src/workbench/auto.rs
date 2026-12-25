//! Draft tickets by themselves when a meeting ends, for the project that was chosen on the Meeting
//! page. They are drafts on this PC: publishing, approving and starting the work stay presses of a
//! person. Resume only recorded pending requests, never all past meetings.
use super::*;

/// What is shorter holds no work that is worth a request.
pub(crate) const TRANSCRIPT_MIN: usize = 400;

/// A saved meeting that waits for its tickets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoTickets {
    pub(super) meeting: String,
    pub(crate) project: String,
}

impl WorkbenchState {
    /// The names that may stand before the words of this meeting.
    pub fn speakers(&self, meeting: &str) -> &[Speaker] {
        self.meeting_extras.get(meeting).map_or(&[], |extras| extras.speakers.as_slice())
    }

    pub fn listening_destination(&self) -> Workspace {
        self.listening_workspace.as_deref().or_else(|| self.meeting_project().map(|p| p.workspace.as_str()))
            .map_or_else(|| self.active(), |id| self.workspace(id))
    }

    /// The project of the active workspace that gets the tickets of the next meetings.
    pub fn auto_project(&self) -> Option<&Project> {
        self.auto_project_in(&self.active().id)
    }

    /// The same of any workspace: a room stays in its own while another one is shown.
    pub fn auto_project_in(&self, workspace: &str) -> Option<&Project> {
        let id = self.settings.auto_tickets.get(workspace)?;
        self.all_projects.iter().find(|p| p.workspace == workspace && p.id == *id)
    }
}

impl WorkbenchServices {
    /// Keeps the names of a meeting, or forgets them with it (`None`).
    pub(crate) fn keep_extras(&mut self, state: &mut WorkbenchState, meeting: &str, extras: Option<MeetingExtras>) -> Result<(), String> {
        match extras {
            Some(extras) => self.extras.set(meeting, extras)?,
            None => self.extras.remove(meeting)?,
        }
        self.publish(state);
        Ok(())
    }

    /// Puts a saved meeting into a workspace. `None` leaves it where it is.
    pub(crate) fn belongs_to(&mut self, state: &mut WorkbenchState, meeting: &str, workspace: Option<&str>) -> Result<(), String> {
        let Some(workspace) = workspace else { return Ok(()) };
        if self.meeting_workspaces.workspace_of(meeting) != workspace {
            self.meeting_workspaces.set(meeting, workspace, &self.workspaces)?;
            self.publish(state);
        } else if workspace != PERSONAL_WORKSPACE
            && !self.meeting_workspaces.verify_owner(&self.workspaces, meeting, workspace) {
            return Err("The original meeting account could not be verified.".into());
        }
        Ok(())
    }

    /// `workspace`: the one whose project it is, or the one that is shown.
    pub(super) fn set_auto_project(&mut self, state: &mut WorkbenchState, env: &Env, workspace: Option<&str>, project: Option<&str>) -> Result<(), String> {
        let workspace = workspace.map_or_else(|| self.active_id(), str::to_string);
        if let Some(id) = project
            && self.projects.get(id)?.workspace != workspace
        {
            return Err("That project is not in this workspace.".into());
        }
        self.save_workbench_settings(env, |settings| match project {
            Some(id) => drop(settings.auto_tickets.insert(workspace, id.to_string())),
            None => drop(settings.auto_tickets.remove(&workspace)),
        })?;
        self.publish(state);
        Ok(())
    }

    /// File every meeting before considering whether it needs draft tickets.
    pub(crate) fn plan_auto(&mut self, state: &mut WorkbenchState, meeting: &Meeting, workspace: Option<&str>) -> Result<Option<AutoTickets>, String> {
        let destination = workspace.map(str::to_owned).unwrap_or_else(|| state.active().id);
        self.belongs_to(state, &meeting.id, Some(&destination))?;
        let chosen = state.auto_project_in(&destination);
        let Some(project) = chosen.filter(|_| meeting.transcript.trim().chars().count() >= TRANSCRIPT_MIN) else { return Ok(None) };
        Ok(Some(AutoTickets { meeting: meeting.id.clone(), project: project.id.clone() }))
    }

    /// The next meeting whose turn it is, or why its tickets cannot be made. `None`: nothing
    /// waits, or it has to wait longer.
    pub(super) fn next_auto(&mut self, state: &mut WorkbenchState, focus: bool, env: &Env, meeting: impl Fn(&str) -> Option<Meeting>) -> Option<Result<TicketJob, (String, Message)>> {
        while !focus && state.working.is_none() {
            let next = self.auto.pop_front()?;
            // Deleted since, or a person made its tickets meanwhile.
            let Some(meeting) = meeting(&next.meeting).filter(|m| state.meeting_count(&m.id) == 0) else { continue };
            // What a person chose last in the dialog stays the default there.
            let last = state.last_project.clone();
            let job = match self.projects.get(&next.project) {
                Ok(_) => self.begin_tickets(state, false, env, &meeting, Some(&next.project), false),
                Err(_) => Err("Its project was removed.".into()),
            };
            state.last_project = last;
            match job {
                Ok(Some(job)) => {
                    if let Some(working) = state.working.as_mut() {
                        working.auto = true;
                    }
                    return Some(Ok(job));
                }
                Ok(None) => return None,
                Err(e) => return Some(Err((next.meeting, Message::error(format!("Could not create tickets from {}. {e}", quoted(&meeting.title)))))),
            }
        }
        None
    }
}

impl Store {
    pub(crate) fn set_auto_project(&mut self, project: Option<&str>, cx: &mut Context<Self>) {
        self.set_auto_project_in(None, project, cx);
    }

    pub(crate) fn set_auto_project_in(&mut self, workspace: Option<&str>, project: Option<&str>, cx: &mut Context<Self>) {
        let (Some(w), Some(s)) = (self.workbench.as_mut(), self.services.as_ref()) else { return };
        if let Err(e) = w.set_auto_project(&mut self.state.workbench, &s.env, workspace, project) {
            self.notify_user(e, true, cx);
        } else {
            self.checkpoint_transcript();
        }
        cx.emit(StoreEvent::WorkbenchChanged);
    }

    /// Called when a meeting was saved, before its notes.
    pub(crate) fn plan_auto_tickets(&mut self, meeting: &Meeting, workspace: Option<&str>, cx: &mut Context<Self>) -> Option<AutoTickets> {
        match self.workbench.as_mut()?.plan_auto(&mut self.state.workbench, meeting, workspace) {
            Ok(plan) => plan,
            Err(e) => {
                self.workbench_message(Message::error(format!("Tickets for {} are paused. {e}", quoted(&meeting.title))), cx);
                None
            }
        }
    }

    pub(crate) fn stop_ticket_requests(&mut self) {
        if let Some(w) = self.workbench.as_mut() {
            w.auto.clear();
            if let Some(cancel) = w.cancel.take() {
                cancel.cancel();
            }
        }
        self.state.workbench.working = None;
    }

    pub(crate) fn resume_drafts(&mut self, id: &str, cx: &mut Context<Self>) {
        use crate::meetings::Phase::Pending;
        if self.state.access.locked() { return; }
        let Some(work) = self.recovery.get(id).filter(|w| w.tickets == Pending && w.notes != Pending) else { return };
        if self.state.workbench.meeting_count(id) > 0 {
            return self.drafts_finished(id, false, cx);
        }
        let (Some(w), Some(project)) = (self.workbench.as_mut(), &work.project) else { return };
        if w.auto.iter().any(|a| a.meeting == id) || self.state.workbench.working.as_ref().is_some_and(|a| a.auto && a.meeting_id == id) {
            return;
        }
        w.auto.push_back(AutoTickets { meeting: id.to_owned(), project: project.clone() });
        self.next_auto_tickets(cx);
    }

    pub(crate) fn remove_queued_drafts(&mut self, id: &str) {
        if let Some(w) = self.workbench.as_mut() {
            w.auto.retain(|a| a.meeting != id);
            if self.state.workbench.working.as_ref().is_some_and(|a| a.auto && a.meeting_id == id) {
                w.cancel_tickets();
            }
        }
    }

    /// Starts what waits, when it may. Called after every change of the store.
    pub(super) fn next_auto_tickets(&mut self, cx: &mut Context<Self>) {
        if self.state.access.locked() { return; }
        let focus = self.state.focus_active();
        while let (Some(w), Some(s)) = (self.workbench.as_mut().filter(|w| !w.auto.is_empty()), self.services.as_ref()) {
            match w.next_auto(&mut self.state.workbench, focus, &s.env, |id| s.history.get(id).ok()) {
                None => return,
                Some(Ok(job)) => return self.run_tickets(job, cx),
                Some(Err((id, message))) => {
                    self.drafts_finished(&id, true, cx);
                    self.workbench_message(message, cx);
                }
            }
        }
    }
}
