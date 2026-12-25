//! Pair programming: one CLI wrote the code, the other one reviewed it, and the findings go back
//! to the first. Off until it is switched on in Settings.
//!
//! Every step is a press of the person. The app types nothing into a terminal that is open: a CLI
//! that asks for an approval would take the letters for an answer (the console of Windows 10 takes
//! out the marks that tell a program it is a paste). So the findings go into `FINDINGS.md`, and a
//! new terminal starts with a fixed sentence about that file. A CLI that is still open is closed
//! first, when the person agrees, or the person pastes the sentence.
use commit_bird_core::workbench::reviews::{Review, Verdict, findings_file};
use commit_bird_core::workbench::sessions::{PAIR_ROUNDS, write_findings_file};
use commit_bird_core::workbench::PullState;
use commit_bird_core::workbench::sessions::SessionTree;
use commit_bird_term::{FIX, Task};

use super::super::pulls::{PullSpot, review_trees, tree_names};
use super::*;

/// Where a ticket is between its two CLIs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairStep {
    /// Nothing was reviewed yet, or the code changed since (`again`).
    Ask { again: bool },
    Reading { cancelling: bool },
    /// The newest review is about the code as it is, and it says something to change.
    Found,
    /// The author has it.
    Sent,
    Ready,
    /// It went back [`PAIR_ROUNDS`] times and there is still something: the person decides.
    Enough,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub step: PairStep,
    /// How often findings went back to the author.
    pub sent: usize,
    pub verdict: Option<Verdict>,
    pub findings: usize,
    /// Who reviewed or will review. `None` until it was looked for, `Err` says why nobody can.
    pub reviewer: Option<Result<&'static str, String>>,
    /// Who wrote what the newest review is about. Never the reviewer.
    pub author: Option<CliKind>,
    /// Files that are not committed, so no review reads them.
    pub open_files: usize,
    /// There are commits that the open pull request does not have, and the review reads it there.
    pub unpushed: bool,
    /// Why the last review of this ticket did not come.
    pub error: Option<String>,
}

/// Only with a review that names one known CLI as the author, and another one as the reviewer.
fn author_of(review: &Review) -> Option<CliKind> {
    review.author.as_deref().and_then(cli_id).filter(|id| *id != review.reviewer).and_then(CliKind::named)
}

/// The step of the open session of a ticket. `None` while pair programming is off.
pub fn pair_of(w: &WorkbenchState, session: &CodeSession) -> Option<Pair> {
    if !w.settings.pairs() || session.closed {
        return None;
    }
    let ticket = w.all_tickets.iter().find(|t| t.id == session.ticket_id)?;
    let trees = review_trees(ticket, session);
    let read = w.code.work.get(&session.id).map(|work| work.trees.clone()).unwrap_or_default();
    let here = |tree: &SessionTree| read.iter().find(|t| t.repository == tree.repository_id).map(|t| t.head.as_str()).filter(|head| !head.is_empty());
    let there = |tree: &SessionTree| tree.pull.as_ref().filter(|p| p.state == PullState::Open).map(|p| p.head_sha.clone());
    let of_ticket: Vec<&Review> = w.pulls.reviews.iter().filter(|r| r.ticket_id == ticket.id).collect();
    let newest = of_ticket.first().copied();
    // Compared where the review reads: on the pull request, else the commits on this PC.
    let changed = newest.is_some_and(|review| {
        review.heads.len() != trees.len() || trees.iter().zip(tree_names(&trees)).any(|(tree, name)| {
            let now = there(tree).or_else(|| here(tree).map(str::to_string));
            now.is_some_and(|now| review.head_of(&name) != Some(now.as_str()))
        })
    });
    let clean = |review: &Review| review.verdict == Verdict::Ready && review.findings.is_empty();
    let sent = of_ticket.iter().take_while(|r| !clean(r)).filter(|r| session.pair_sent.contains(&r.id)).count();
    let run = w.pulls.review_run.as_ref().filter(|run| run.ticket == ticket.id);
    let step = match (run, newest) {
        (Some(run), _) => PairStep::Reading { cancelling: run.cancelling },
        (None, None) => PairStep::Ask { again: false },
        (None, Some(_)) if changed => PairStep::Ask { again: true },
        (None, Some(review)) if clean(review) => PairStep::Ready,
        (None, Some(review)) if session.pair_sent.contains(&review.id) => PairStep::Sent,
        _ if sent >= PAIR_ROUNDS => PairStep::Enough,
        _ => PairStep::Found,
    };
    let reviewer = match (&step, newest) {
        (PairStep::Ask { .. }, _) | (_, None) => w.pulls.reviewer.get(&ticket.id).cloned(),
        (PairStep::Reading { .. }, _) => run.map(|run| Ok(run.reviewer)),
        (_, Some(review)) => cli_id(&review.reviewer).map(Ok),
    };
    let failed = w.pulls.review_failed.as_deref() == Some(&ticket.id) && run.is_none();
    Some(Pair {
        step,
        sent,
        verdict: newest.map(|r| r.verdict),
        findings: newest.map_or(0, |r| r.findings.len()),
        reviewer,
        author: newest.and_then(author_of),
        open_files: read.iter().map(|t| t.open_files.len() + t.more_open_files).sum(),
        unpushed: trees.iter().any(|tree| there(tree).zip(here(tree)).is_some_and(|(there, here)| there != here)),
        error: w.pulls.errors.get(&PullSpot::Review).filter(|_| failed).cloned(),
    })
}

/// The terminals of a session in which this CLI still runs.
pub fn open_clis(code: &CodeState, session: &str, kind: CliKind) -> Vec<String> {
    let is_open = |tab: &&Tab| tab.kind == TabKind::Cli(kind) && (tab.starting || (tab.running && tab.program));
    code.tabs_of(session).into_iter().filter(is_open).map(|tab| tab.id.clone()).collect()
}

pub(super) fn review_heads(w: &WorkbenchState, session: &str, review: &str) -> Result<Vec<(PathBuf, String)>, String> {
    let session = w.code.session(session).ok_or(SESSION_GONE)?;
    let ticket = w.all_tickets.iter().find(|t| t.id == session.ticket_id).ok_or(TICKET_GONE)?;
    let review = w.pulls.reviews.iter().find(|r| r.ticket_id == session.ticket_id && r.id == review)
        .ok_or("That review is no longer available.")?;
    let trees = review_trees(ticket, session);
    if trees.is_empty() || trees.len() != review.heads.len() {
        return Err("The reviewed repositories changed. Ask for a new review.".into());
    }
    trees.iter().zip(tree_names(&trees)).map(|(tree, name)| {
        let head = review.head_of(&name).ok_or("The review is missing a commit. Review again.")?;
        Ok((tree.path.clone(), head.to_string()))
    }).collect()
}

/// The newest review of a session and who gets it, or why it cannot go now.
fn to_send(w: &WorkbenchState, session: &CodeSession) -> Result<(Review, CliKind), String> {
    let pair = pair_of(w, session).ok_or("Pair programming is off. Switch it on in Settings, under Code and reviews.")?;
    match pair.step {
        PairStep::Found | PairStep::Sent => {}
        PairStep::Ask { again: true } => return Err("The code changed since that review. Ask for a new one first.".into()),
        PairStep::Ask { again: false } => return Err("There is no review of this ticket yet.".into()),
        PairStep::Reading { .. } => return Err("A review runs. Wait for it, or cancel it.".into()),
        PairStep::Ready => return Err("The review has nothing to change.".into()),
        PairStep::Enough => return Err(format!("The findings went back {PAIR_ROUNDS} times. Read what is left, then choose to go on.")),
    }
    let review = w.pulls.reviews.iter().find(|r| r.ticket_id == session.ticket_id).cloned().ok_or("There is no review of this ticket yet.")?;
    let author = author_of(&review).ok_or("The review does not say which tool wrote this code, so nobody gets the findings. Read them on Pull requests.")?;
    Ok((review, author))
}

impl WorkbenchServices {
    /// Records the file hash immediately so a retry can update it safely.
    pub(super) fn write_findings(&mut self, state: &mut WorkbenchState, session: &str, review: &Review) -> Result<(), String> {
        let found = self.open_session(session)?;
        let ticket = state.all_tickets.iter().find(|t| t.id == found.ticket_id).ok_or(SESSION_GONE)?;
        let trees = review_trees(ticket, &found);
        let folder = |tree: &SessionTree| tree.path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
        let folders: Vec<(String, String)> = tree_names(&trees).into_iter().zip(&trees).map(|(name, tree)| (name, folder(tree))).collect();
        let hash = write_findings_file(&found, &findings_file(review, found.ticket_number, &folders))?;
        self.change_session(state, session, |s| s.findings_hash = Some(hash))
    }

    /// Only after a successful terminal launch or an explicit copy.
    pub(super) fn mark_sent(&mut self, state: &mut WorkbenchState, session: &str, review: &str) -> Result<(), String> {
        self.change_session(state, session, |s| {
            if !s.pair_sent.iter().any(|id| id == review) {
                s.pair_sent.push(review.to_owned());
                let over = s.pair_sent.len().saturating_sub(PAIR_ROUNDS);
                s.pair_sent.drain(..over);
            }
        })
    }
}

impl Store {
    /// Gives the findings to the CLI that wrote the code, in a new terminal. With one still open
    /// it asks first; `close` is the agreement that it ends.
    pub(super) fn pair_send(&mut self, session: &str, close: bool, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(found) = self.state.workbench.code.session(session).cloned() else { return Err(SESSION_GONE.into()) };
        let (review, author) = to_send(&self.state.workbench, &found)?;
        let code = &self.state.workbench.code;
        if code.clis.iter().any(|c| c.kind == author && c.path.is_none()) {
            return Err(format!("{} was not found, so it cannot get the findings. Install it, then check again in Settings.", author.label()));
        }
        let open = open_clis(code, session, author);
        if !open.is_empty() && !close {
            self.state.workbench.code.pair_ask = Some((session.to_string(), author));
            return Ok(());
        }
        self.state.workbench.code.pair_ask = None;
        let Some(w) = self.workbench.as_mut() else { return Ok(()) };
        w.write_findings(&mut self.state.workbench, session, &review)?;
        for tab in open {
            self.close_tab(tab, true, cx)?;
        }
        self.open_terminal(session, Some(author), Task::Fix, Some(review.id), cx)
    }

    /// The same for a CLI that stays open: the person pastes the sentence there.
    pub(super) fn pair_copy(&mut self, session: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(found) = self.state.workbench.code.session(session).cloned() else { return Err(SESSION_GONE.into()) };
        let (review, author) = to_send(&self.state.workbench, &found)?;
        self.state.workbench.code.pair_ask = None;
        let Some(w) = self.workbench.as_mut() else { return Ok(()) };
        w.write_findings(&mut self.state.workbench, session, &review)?;
        if let Some(tab) = open_clis(&self.state.workbench.code, session, author).first() {
            self.state.workbench.code.select(tab);
        }
        self.copy_text(Some(FIX.into()), &format!("Message copied. Paste it into {} when it waits for you.", author.label()), cx)?;
        let Some(w) = self.workbench.as_mut() else { return Err(SESSION_GONE.into()) };
        w.mark_sent(&mut self.state.workbench, session, &review.id)
    }

    /// The person wants more rounds.
    pub(super) fn pair_go_on(&mut self, session: &str) -> Result<(), String> {
        match self.workbench.as_mut() {
            Some(w) => w.change_session(&mut self.state.workbench, session, |s| s.pair_sent.clear()),
            None => Ok(()),
        }
    }
}
