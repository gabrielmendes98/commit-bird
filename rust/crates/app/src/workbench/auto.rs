//! Draft tickets by themselves when a meeting ends, for the project that was chosen on the Meeting
//! page. They are drafts on this PC: publishing, approving and starting the work stay presses of a
//! person. One meeting at a time, never during Meeting focus, never twice, and not at start-up.
use super::*;

/// What is shorter holds no work that is worth a request.
const TRANSCRIPT_MIN: usize = 400;

/// A saved meeting that waits for its tickets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoTickets {
    meeting: String,
    pub(super) project: String,
}

impl WorkbenchState {
    /// The names that may stand before the words of this meeting.
    pub fn speakers(&self, meeting: &str) -> &[Speaker] {
        self.meeting_extras.get(meeting).map_or(&[], |extras| extras.speakers.as_slice())
    }

    /// The project of the active workspace that gets the tickets of the next meetings.
    pub fn auto_project(&self) -> Option<&Project> {
        self.auto_project_in(&self.active().id)
    }

    /// The same of any workspace: a room stays in its own while another one is shown.
    pub fn auto_project_in(&self, workspace: &str) -> Option<&Project> {
        let id = self.settings.auto_tickets.get(workspace)?;
        self.projects_in(workspace).into_iter().find(|p| p.id == *id)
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
        if let Some(workspace) = workspace.filter(|w| self.meeting_workspaces.workspace_of(meeting) != *w) {
            self.meeting_workspaces.set(meeting, workspace, &self.workspaces)?;
            self.publish(state);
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

    /// What the end of this meeting asks for. The meeting goes to the workspace of the project,
    /// because its tickets can only go to a project of its own workspace.
    /// `workspace`: where the meeting was held, when that is not simply the one that is shown.
    pub(super) fn plan_auto(&mut self, state: &mut WorkbenchState, meeting: &Meeting, workspace: Option<&str>) -> Result<Option<AutoTickets>, String> {
        let chosen = workspace.map_or_else(|| state.auto_project(), |w| state.auto_project_in(w));
        let Some(project) = chosen.filter(|_| meeting.transcript.trim().chars().count() >= TRANSCRIPT_MIN) else { return Ok(None) };
        let (project, workspace) = (project.id.clone(), project.workspace.clone());
        self.belongs_to(state, &meeting.id, Some(&workspace))?;
        Ok(Some(AutoTickets { meeting: meeting.id.clone(), project }))
    }

    /// The next meeting whose turn it is, or why its tickets cannot be made. `None`: nothing
    /// waits, or it has to wait longer.
    pub(super) fn next_auto(&mut self, state: &mut WorkbenchState, focus: bool, env: &Env, meeting: impl Fn(&str) -> Option<Meeting>) -> Option<Result<TicketJob, Message>> {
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
                Err(e) => return Some(Err(Message::error(format!("Could not create tickets from {}. {e}", quoted(&meeting.title))))),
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
        }
        cx.emit(StoreEvent::WorkbenchChanged);
    }

    /// Called when a meeting was saved, before its notes.
    pub(crate) fn plan_auto_tickets(&mut self, meeting: &Meeting, workspace: Option<&str>, cx: &mut Context<Self>) -> Option<AutoTickets> {
        match self.workbench.as_mut()?.plan_auto(&mut self.state.workbench, meeting, workspace) {
            Ok(plan) => plan,
            Err(e) => {
                self.workbench_message(Message::error(format!("Could not create tickets from {}. {e}", quoted(&meeting.title))), cx);
                None
            }
        }
    }

    pub(crate) fn queue_auto_tickets(&mut self, plan: Option<AutoTickets>, cx: &mut Context<Self>) {
        if let (Some(w), Some(plan)) = (self.workbench.as_mut(), plan) {
            w.auto.push_back(plan);
        }
        self.next_auto_tickets(cx);
    }

    /// Starts what waits, when it may. Called after every change of the store.
    pub(super) fn next_auto_tickets(&mut self, cx: &mut Context<Self>) {
        let focus = self.state.focus_active();
        while let (Some(w), Some(s)) = (self.workbench.as_mut().filter(|w| !w.auto.is_empty()), self.services.as_ref()) {
            match w.next_auto(&mut self.state.workbench, focus, &s.env, |id| s.history.get(id).ok()) {
                None => return,
                Some(Ok(job)) => return self.run_tickets(job, cx),
                Some(Err(message)) => self.workbench_message(message, cx),
            }
        }
    }
}
