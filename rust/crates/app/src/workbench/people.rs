//! The actions of the People section (`docs/WORKBENCH.md`, "People and invitations").
//!
//! Rules kept here:
//! - Nothing is read until the person presses "Load people", Refresh or Invite. A write happens
//!   only from a confirm panel that is open, with what that panel shows and nothing else, right
//!   after the person confirmed it. Closing the panel at that moment means a second press finds
//!   nothing to send.
//! - After a write the list is read again, once, by the same path as Refresh. A write without
//!   an answer is never repeated.
//! - Meeting focus: no read or write starts, reads are cancelled, a write that started finishes
//!   and its message is held.
use commit_bird_platform::gh::Permission;

use super::*;
use crate::people::{self, CancelDialog, InviteDialog, Note, Outcome, People, Place, PeopleState, Ready, Wanted, Who};

/// What the read after a write says about a write that got no answer.
enum Doubt {
    Invited(Who),
    Cancelled(u64, Who),
}

/// Forgets a chosen repository that is no longer known, and what was read of it.
pub(super) fn prune(state: &mut WorkbenchState) {
    let chosen = state.people.repository.clone();
    if !chosen.is_empty() && !people::repositories(state).iter().any(|n| n.eq_ignore_ascii_case(&chosen)) {
        state.people = PeopleState::default();
    }
}

/// Whether the panel may send now: it belongs to the workspace that is shown, and the tick is set.
pub(super) fn can_confirm(dialog: &InviteDialog, workspace: &str) -> Result<(), &'static str> {
    if dialog.workspace != workspace {
        return Err("The workspace changed. Nothing was sent.");
    }
    if !dialog.understood {
        return Err("Tick \"I checked who is invited, and where\" to send it.");
    }
    Ok(())
}

impl WorkbenchAction {
    /// Whether the action belongs to the People section.
    pub(super) fn is_people(&self) -> bool {
        matches!(
            self,
            Self::LoadPeople
                | Self::ChoosePeopleRepository(_)
                | Self::OpenInvite { .. }
                | Self::InviteUnderstood(_)
                | Self::InviteCancel
                | Self::InviteConfirm
                | Self::OpenCancelInvitation(_)
                | Self::KeepInvitation
                | Self::CancelInvitationConfirm
        )
    }
}

impl Store {
    pub(super) fn people_action(&mut self, action: WorkbenchAction, cx: &mut Context<Self>) {
        match action {
            WorkbenchAction::LoadPeople => {
                self.state.workbench.people.note = None;
                self.load_people(None, true, cx);
            }
            WorkbenchAction::ChoosePeopleRepository(name) => {
                let w = &mut self.state.workbench;
                let known = people::repositories(w).into_iter().find(|n| n.eq_ignore_ascii_case(name.trim()));
                match known.filter(|_| w.active().kind == WorkspaceKind::Owner) {
                    Some(name) => {
                        if w.people.repository != name {
                            w.people = PeopleState { repository: name, ..Default::default() };
                            w.github.errors.remove(&github::Spot::People);
                        }
                    }
                    None => self.workbench_message(Message::error("Choose a repository of the projects of this workspace."), cx),
                }
            }
            WorkbenchAction::OpenInvite { who, team, permission } => self.check_invite(&who, team, permission, cx),
            WorkbenchAction::InviteUnderstood(on) => {
                if let Some(d) = self.state.workbench.people.dialog.as_mut() {
                    d.understood = on;
                }
            }
            WorkbenchAction::InviteCancel => self.state.workbench.people.dialog = None,
            WorkbenchAction::InviteConfirm => self.confirm_invite(cx),
            WorkbenchAction::OpenCancelInvitation(id) => self.open_cancel(id, cx),
            WorkbenchAction::KeepInvitation => self.state.workbench.people.cancel = None,
            WorkbenchAction::CancelInvitationConfirm => self.confirm_cancel(cx),
            _ => {}
        }
        cx.emit(StoreEvent::WorkbenchChanged);
        cx.notify();
    }

    /// The people that are shown, when they were read for the place that is shown now.
    fn shown_people(&self) -> Option<&People> {
        let w = &self.state.workbench;
        let (place, account) = people::place(w)?;
        w.people.people.as_ref().filter(|p| p.place == place && p.account == account)
    }

    fn people_here(&self, workspace: &str, place: &Place, account: &str) -> bool {
        let w = &self.state.workbench;
        w.active().id == workspace && people::place(w).is_some_and(|(here, login)| here == *place && login == account)
    }

    fn say(&mut self, note: Note, cx: &mut Context<Self>) {
        let message = if note.error { Message::error(note.text.clone()) } else { Message::info(note.text.clone()) };
        self.state.workbench.people.note = Some(note);
        self.workbench_message(message, cx);
    }

    /// Reads the people of the place that is shown. `doubt`: the write before it got no answer,
    /// so what the list shows is said. `told`: the person asked for the read itself.
    fn load_people(&mut self, doubt: Option<Doubt>, told: bool, cx: &mut Context<Self>) -> bool {
        let w = &self.state.workbench;
        let workspace = w.active();
        let Some((place, account)) = people::place(w) else {
            let text = if workspace.kind == WorkspaceKind::Owner { "Choose a repository first." } else { people::PERSONAL_TEXT };
            self.workbench_message(Message::error(text), cx);
            return false;
        };
        let (asked, shown) = (place.clone(), place);
        self.gh_start(
            Work::People,
            github::Spot::People,
            move |program, cancel| people::read(program, &asked, &account, cancel),
            move |store, read, cx| {
                // The person may have gone to another workspace meanwhile.
                if !store.people_here(&workspace.id, &shown, &read.account) {
                    return;
                }
                let said = match &doubt {
                    Some(Doubt::Invited(who)) => Some(people::unknown_text(&read, who)),
                    Some(Doubt::Cancelled(id, who)) => Some(people::unknown_cancel_text(&read, *id, who)),
                    None => None,
                };
                store.keep_people(read);
                if let Some(said) = said {
                    let before = store.state.workbench.people.note.take().map(|n| n.text).unwrap_or_default();
                    store.say(Note::error(format!("{before} {said}").trim().to_string()), cx);
                } else if told {
                    store.workbench_message(Message::info("People read from GitHub."), cx);
                }
            },
            cx,
        )
    }

    fn keep_people(&mut self, read: People) {
        let p = &mut self.state.workbench.people;
        p.people = Some(read);
        p.read_at = now_ms();
        p.stale = false;
        // A pending invitation that is gone has nothing to cancel.
        let ids: Vec<u64> = p.people.iter().filter_map(|x| x.pending.as_ref()).flatten().flat_map(|r| r.rows.iter().map(|i| i.id)).collect();
        if p.cancel.as_ref().is_some_and(|d| !ids.contains(&d.pending.id)) {
            p.cancel = None;
        }
    }

    /// Invite: reads again what is there, then opens the confirm panel or says why not.
    fn check_invite(&mut self, typed: &str, team: Option<u64>, permission: Permission, cx: &mut Context<Self>) {
        let refused = match self.shown_people() {
            None => Some(Note::error("Load people first.")),
            Some(shown) => people::only_text(shown).map(Note::error),
        };
        if let Some(note) = refused {
            return self.say(note, cx);
        }
        let Some((place, account)) = people::place(&self.state.workbench) else { return };
        let who = match people::parse_who(typed, &place) {
            Ok(who) => who,
            Err(why) => return self.say(Note::error(why), cx),
        };
        let workspace = self.state.workbench.active().id;
        let wanted = Wanted { place: place.clone(), account, who, team: team.filter(|_| place.is_organization()), permission };
        let started = self.gh_start(
            Work::PeopleCheck,
            github::Spot::People,
            move |program, cancel| people::check(program, &wanted, cancel),
            move |store, checked, cx| {
                if !store.people_here(&workspace, &place, &checked.people.account) {
                    return;
                }
                store.keep_people(checked.people);
                match checked.verdict {
                    Ok(ready) => store.state.workbench.people.dialog = Some(InviteDialog { workspace, ready, understood: false }),
                    Err(note) => store.say(note, cx),
                }
            },
            cx,
        );
        if started {
            let p = &mut self.state.workbench.people;
            (p.dialog, p.cancel, p.note) = (None, None, None);
        }
    }

    /// Confirm in the panel: sends exactly what it shows. The panel closes as the write starts.
    fn confirm_invite(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.state.workbench.people.dialog.clone() else { return };
        if self.state.focus_active() {
            return self.workbench_message(Message::info("Meeting focus is on. GitHub waits until it ends."), cx);
        }
        let workspace = self.state.workbench.active().id;
        if let Err(why) = can_confirm(&dialog, &workspace) {
            return self.workbench_message(Message::error(why), cx);
        }
        if !self.people_here(&workspace, dialog.ready.place(), dialog.ready.account()) {
            self.state.workbench.people.dialog = None;
            return self.workbench_message(Message::error("The GitHub account or destination changed. Review the invitation again."), cx);
        }
        let Some(owners) = self.workbench.as_ref().map(|w| w.workspaces.clone()) else { return };
        let owner = self.state.workbench.active();
        let (sending, sent) = (dialog.ready.clone(), dialog.ready);
        let started = self.gh_start(
            Work::Invite,
            github::Spot::People,
            move |program, stop| Ok(people::invite(program, &sending, stop, || owners.matches_saved(&owner))),
            move |store, outcome, cx| store.invite_done(&workspace, &sent, outcome, cx),
            cx,
        );
        if started {
            let p = &mut self.state.workbench.people;
            (p.dialog, p.note) = (None, None);
        }
    }

    fn invite_done(&mut self, workspace: &str, ready: &Ready, outcome: Outcome, cx: &mut Context<Self>) {
        let what = format!("The invitation of {} to {}", ready.who().text(), ready.place().name());
        let note = people::outcome_note(&what, ready.place(), ready.account(), ready.who(), &outcome);
        if matches!(outcome, Outcome::Invited | Outcome::Added) {
            self.state.workbench.people.sent += 1;
        }
        let doubt = matches!(outcome, Outcome::Unknown(_)).then(|| Doubt::Invited(ready.who().clone()));
        self.after_write(workspace, (ready.place(), ready.account()), note, &outcome, doubt, cx);
    }

    fn open_cancel(&mut self, id: u64, cx: &mut Context<Self>) {
        let workspace = self.state.workbench.active().id;
        let found = match self.shown_people() {
            Some(shown) if shown.may_invite => {
                let pending = shown.pending.as_ref().and_then(|p| p.as_ref().ok()).and_then(|r| r.rows.iter().find(|i| i.id == id));
                pending.map(|pending| CancelDialog { workspace, place: shown.place.clone(), account: shown.account.clone(), pending: pending.clone() })
            }
            _ => None,
        };
        match found {
            Some(dialog) => {
                let p = &mut self.state.workbench.people;
                (p.cancel, p.dialog, p.note) = (Some(dialog), None, None);
            }
            None => self.workbench_message(Message::error("That invitation is not in the list. Choose Refresh."), cx),
        }
    }

    /// Confirm of a cancelled invitation: only that invitation, by its id.
    fn confirm_cancel(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.state.workbench.people.cancel.clone() else { return };
        if self.state.focus_active() {
            return self.workbench_message(Message::info("Meeting focus is on. GitHub waits until it ends."), cx);
        }
        if !self.people_here(&dialog.workspace, &dialog.place, &dialog.account) {
            self.state.workbench.people.cancel = None;
            return self.workbench_message(Message::error("The GitHub account or destination changed. Refresh the invitation list."), cx);
        }
        let Some(owners) = self.workbench.as_ref().map(|w| w.workspaces.clone()) else { return };
        let owner = self.state.workbench.active();
        let sending = dialog.clone();
        let started = self.gh_start(
            Work::Invite,
            github::Spot::People,
            move |program, stop| Ok(people::cancel_invitation(program, &sending, stop, || owners.matches_saved(&owner))),
            move |store, outcome, cx| {
                let note = people::cancel_note(&dialog, &outcome);
                let doubt = matches!(outcome, Outcome::Unknown(_)).then(|| Doubt::Cancelled(dialog.pending.id, dialog.pending.who.clone()));
                store.after_write(&dialog.workspace, (&dialog.place, &dialog.account), note, &outcome, doubt, cx);
            },
            cx,
        );
        if started {
            let p = &mut self.state.workbench.people;
            (p.cancel, p.note) = (None, None);
        }
    }

    /// Says what the write did, then reads the list again: it shows the result.
    fn after_write(&mut self, workspace: &str, (place, account): (&Place, &str), note: Note, outcome: &Outcome, doubt: Option<Doubt>, cx: &mut Context<Self>) {
        if !self.people_here(workspace, place, account) {
            // Another workspace is shown: only the message, nothing is read for it.
            let message = if note.error { Message::error(note.text) } else { Message::info(note.text) };
            return self.workbench_message(message, cx);
        }
        self.say(note, cx);
        // Nothing was sent before Meeting focus started: there is nothing new to read.
        if matches!(outcome, Outcome::NotSent(_)) {
            return;
        }
        self.state.workbench.people.stale = true;
        if !matches!(outcome, Outcome::AccountChanged) && !self.state.focus_active() {
            self.load_people(doubt, false, cx);
        }
    }
}
