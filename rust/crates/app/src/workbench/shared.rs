//! Shared tickets: the board of a project as GitHub Issues (`docs/WORKBENCH.md`, "Shared boards").
//!
//! Rules kept here:
//! - A write happens only right after an action of the person (Publish, Save, Move, Start,
//!   Take over). Never from a timer, start-up, a retry loop or an AI answer. A failed write is
//!   shown and tried again only by the person.
//! - Reads (Refresh, and the periodic read while the Board is open) never write.
//! - Nothing runs during Meeting focus. A write that already started finishes and is recorded;
//!   a read is cancelled.
//! - Everything read from Issues is text of other people: parsed by `sharing::from_issue`,
//!   bounded, plain text, never a path or an instruction.
use std::collections::{BTreeMap, BTreeSet};

use commit_bird_core::workbench::sharing::{
    IssueContent, BOARD_LABEL, Merge, ParsedIssue, field_diffs, from_issue, is_open_for, labels_after, labels_to_create, merge,
};
use commit_bird_core::workbench::sessions::is_session_branch;
use commit_bird_core::workbench::{IgnoredIssues, NewShared, Project, RepoPurpose, Synced, Ticket, TicketRepository, TicketStatus, TicketStore};
use commit_bird_platform::gh::{Cancel, Gh, GhError, IssueFields, IssueState, LabelFields, WriteRequest};
use serde_json::Value;

use super::*;
use crate::github::{BoardCheck, RepoRow, gh};

/// Interval of the periodic read.
pub const POLL_MS: u64 = 60_000;
/// Said when more issues exist than the pages read.
pub const MORE_TEXT: &str = "Read the 300 most recently changed issues. More exist.";

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

// ---------- what the pages show ----------

mod preview;
pub use preview::PublishDialog;

#[derive(Clone, Debug, Default)]
pub struct SharedState {
    /// Refresh or Publish was pressed in this run: only then the periodic read may run.
    pub activated: bool,
    /// When that happened: the first periodic read comes one interval later.
    pub activated_at: u64,
    pub polling: bool,
    pub auto_running: bool,
    /// By lower-case `owner/name`: when the board was last read, and its ETag.
    pub last_read: BTreeMap<String, u64>,
    pub etags: BTreeMap<String, String>,
    pub notes: BTreeMap<String, String>,
    pub backoff_until: u64,
    /// Drafts chosen for Publish.
    pub selected: BTreeSet<String>,
    pub publish: Option<PublishDialog>,
    /// Cached shared tickets of the active workspace whose board is no longer visible.
    pub hidden: usize,
    /// Ticket id to the login that already has it (Start was refused; Take over is offered).
    pub assigned_to: BTreeMap<String, String>,
    /// The last link copied with "Open on GitHub".
    pub copied: Option<String>,
}

pub fn issue_url(repository: &str, number: u64) -> String {
    format!("https://github.com/{repository}/issues/{number}")
}

pub fn poll_interval() -> u64 {
    if std::env::var_os("COMMIT_BIRD_AUTOMATION").is_some()
        && let Some(ms) = std::env::var("COMMIT_BIRD_SHARED_POLL_MS").ok().and_then(|v| v.parse::<u64>().ok())
    {
        return ms.max(200);
    }
    POLL_MS
}

pub fn check_of(row: &RepoRow) -> BoardCheck {
    match (row.role, row.public) {
        (commit_bird_core::workbench::RepositoryRole::None, _) => BoardCheck::NoAccess,
        (_, Some(false)) => BoardCheck::Private,
        _ => BoardCheck::Public,
    }
}

// ---------- jobs (blocking, on the workbench runtime) ----------

pub enum BoardRead {
    NotModified,
    Issues { issues: Vec<Value>, etag: Option<String>, truncated: bool },
}

/// The issues of the board that carry our label, newest change first, up to the pages limit.
pub fn read_board(program: &std::path::Path, account: &str, repo: &str, etag: Option<&str>, cancel: &Cancel) -> Result<BoardRead, GhError> {
    board_page_set(&gh(program), account, repo, etag, cancel)
}

fn board_page_set(g: &Gh, account: &str, repo: &str, etag: Option<&str>, cancel: &Cancel) -> Result<BoardRead, GhError> {
    let query = [("state", "all"), ("labels", BOARD_LABEL), ("per_page", "100"), ("sort", "updated"), ("direction", "desc")];
    let response = g.get_if(account, &format!("repos/{repo}/issues"), &query, etag, cancel)?;
    if response.status == 304 {
        return Ok(BoardRead::NotModified);
    }
    Ok(BoardRead::Issues { issues: response.json.as_array().cloned().ok_or(GhError::Unreadable)?, etag: response.etag, truncated: response.truncated })
}

/// What a read of each board gave.
pub type BoardResults = Vec<(String, Result<BoardRead, GhError>)>;

/// Reads each board in turn. It stops at a rate limit or a sign-in problem, which every other
/// board would share.
pub fn read_boards(program: &std::path::Path, account: &str, boards: Vec<(String, Option<String>)>, cancel: &Cancel) -> Result<BoardResults, GhError> {
    let mut out = Vec::new();
    for (repo, etag) in boards {
        let result = read_board(program, account, &repo, etag.as_deref(), cancel);
        if matches!(result, Err(GhError::Cancelled)) {
            return Err(GhError::Cancelled);
        }
        let stop = matches!(result, Err(GhError::RateLimited { .. } | GhError::NotInstalled | GhError::NotSignedIn | GhError::Expired));
        out.push((repo, result));
        if stop {
            break;
        }
    }
    Ok(out)
}

fn read_issue(g: &Gh, account: &str, repo: &str, number: u64, cancel: &Cancel) -> Result<Value, GhError> {
    g.get(account, &format!("repos/{repo}/issues/{number}"), &[], cancel).map(|r| r.json)
}

/// The branches of a ticket in an answer of `git/matching-refs/heads/ticket-<number>`:
/// `ticket-<number>` and `ticket-<number>-<slug>`. The answer also has those of ticket 12 when
/// it was asked about ticket 1. Names that the app would not make are left out, so nothing
/// else from outside gets into a message.
pub fn ticket_branches(refs: &Value, number: u64) -> Vec<String> {
    let plain = format!("ticket-{number}");
    refs.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r.get("ref")?.as_str()?.strip_prefix("refs/heads/"))
        .filter(|name| *name == plain || (is_session_branch(name) && name.strip_prefix(plain.as_str()).is_some_and(|rest| rest.starts_with('-'))))
        .map(str::to_string)
        .collect()
}

/// A failed read cannot have created an issue. Only a dispatched write
/// without a reliable response needs reconciliation.
#[derive(Debug)]
pub enum WriteFail {
    Check(GhError),
    Changed(&'static str),
    Sent(GhError),
}

struct BoardAccount {
    owners: WorkspaceStore,
    owner: Workspace,
}

impl BoardAccount {
    fn login(&self) -> Result<&str, WriteFail> {
        self.owner.account.as_deref().filter(|_| self.owners.matches_saved(&self.owner))
            .ok_or(WriteFail::Changed("The saved GitHub account changed or is unavailable. Reopen the app and review the account."))
    }

    /// Both edits and moves replace issue labels. Check access on the original
    /// repository just before sending instead of relying on a cached role.
    fn verify_update(&self, program: &std::path::Path, repo: &str, cancel: &Cancel) -> Result<(), WriteFail> {
        let row = github::repository(program, self.login()?, repo, cancel)?;
        if !same(repo, &row.full_name) || !commit_bird_core::workbench::allowed(row.role).move_ticket {
            return Err(WriteFail::Changed("Review your GitHub account and board access. Updating issue labels requires triage access or higher."));
        }
        self.login().map(|_| ())
    }
}

impl From<GhError> for WriteFail {
    fn from(error: GhError) -> Self { Self::Check(error) }
}

fn send(g: &Gh, account: &str, request: &WriteRequest, cancel: &Cancel) -> Result<Value, WriteFail> {
    g.write(account, request, cancel).map(|r| r.json).map_err(WriteFail::Sent)
}

fn owner_of(json: &Value) -> Option<String> {
    json.get("assignees").and_then(Value::as_array).and_then(|a| a.first()).and_then(|a| a.get("login")).and_then(Value::as_str).map(str::to_string)
}

pub struct PublishItem {
    pub ticket: String,
    pub content: IssueContent,
}

pub struct Published {
    pub ticket: String,
    pub number: u64,
    pub updated_at: String,
    pub owner: Option<String>,
    /// The issue was already there (an earlier publish that was not recorded): linked, not made again.
    pub base: Option<Synced>,
}

#[derive(Default)]
pub struct PublishResult {
    pub done: Vec<Published>,
    pub failed: Option<(String, WriteFail)>,
    pub skipped: usize,
}

/// Makes the labels the board lacks, then one issue per item. Before anything is made the
/// board is read: an issue that already carries the ticket's id is linked, never repeated.
pub fn publish(program: &std::path::Path, owners: &WorkspaceStore, dialog: &PublishDialog, items: Vec<PublishItem>, cancel: &Cancel) -> Result<PublishResult, WriteFail> {
    let (account, repo) = (dialog.account.as_str(), dialog.repo.as_str());
    let identity = || owners.matches_saved(&dialog.workspace).then_some(())
        .ok_or(WriteFail::Changed("The saved GitHub account changed or is unavailable. Reopen the app and review the account."));
    let verify = || {
        identity()?;
        let row = github::repository(program, account, repo, cancel)?;
        if !dialog.permits(&row) {
            return Err(WriteFail::Changed("The board, its visibility or your access changed. Review the destination again."));
        }
        identity()
    };
    identity()?;
    // The board view stops at three pages. Use the CLI client's full page
    // budget for reconciliation. An incomplete search cannot prove absence.
    let g = Gh::new(program.to_path_buf());
    let BoardRead::Issues { issues, truncated, .. } = board_page_set(&g, account, repo, None, cancel)? else {
        return Err(GhError::Unreadable.into());
    };
    let wanted: BTreeSet<_> = items.iter().map(|item| item.ticket.as_str()).collect();
    let mut existing = BTreeMap::new();
    for parsed in issues.iter().filter_map(from_issue) {
        if wanted.contains(parsed.uid.as_str()) && existing.insert(parsed.uid.clone(), parsed).is_some() {
            return Err(WriteFail::Changed("Multiple issues reference the same draft. Review the board before publishing."));
        }
    }
    let needed = existing.len() < items.len();
    if truncated && needed {
        return Err(WriteFail::Changed("GitHub returned an incomplete issue list. Check the board for existing issues before retrying."));
    }
    let labels = g.get(account, &format!("repos/{repo}/labels"), &[("per_page", "100")], cancel)?;
    let have: Vec<String> = labels.json
        .as_array()
        .ok_or(GhError::Unreadable)?
        .iter()
        .filter_map(|l| l.get("name").and_then(Value::as_str).map(str::to_lowercase))
        .collect();
    // The panel's first visibility check may be stale. Do this even when the
    // only remaining work is to link an issue after a lost response.
    verify()?;
    for (name, color, description) in labels_to_create() {
        if needed && !have.contains(&name.to_lowercase()) {
            if labels.truncated {
                return Err(WriteFail::Changed("GitHub returned an incomplete label list. Review the board labels before retrying."));
            }
            identity()?;
            let label = LabelFields { name: name.into(), color: color.into(), description: description.into() };
            send(&g, account, &WriteRequest::CreateLabel { repo: repo.into(), label }, cancel)?;
        }
    }
    let mut result = PublishResult::default();
    let total = items.len();
    for item in items {
        if let Some(found) = existing.get(&item.ticket) {
            result.done.push(Published { ticket: item.ticket, number: found.number, updated_at: found.updated_at.clone(), owner: found.owner.clone(), base: Some(found.synced.clone()) });
            continue;
        }
        let fields = IssueFields { title: Some(item.content.title.clone()), body: Some(item.content.body.clone()), labels: Some(item.content.labels.clone()), ..Default::default() };
        // Recheck before each payload, preserving any earlier successes if
        // visibility or account access changes partway through the batch.
        match verify().and_then(|()| send(&g, account, &WriteRequest::CreateIssue { repo: repo.into(), fields }, cancel)) {
            Ok(json) => match json.get("number").and_then(Value::as_u64) {
                Some(number) => result.done.push(Published {
                    ticket: item.ticket,
                    number,
                    updated_at: json.get("updated_at").and_then(Value::as_str).unwrap_or("").chars().take(40).collect(),
                    owner: owner_of(&json),
                    base: None,
                }),
                None => {
                    result.failed = Some((item.ticket, WriteFail::Sent(GhError::Unreadable)));
                    break;
                }
            },
            Err(fail) => {
                result.failed = Some((item.ticket, fail));
                break;
            }
        }
    }
    result.skipped = total - result.done.len() - usize::from(result.failed.is_some());
    Ok(result)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveMode {
    /// Any move except to IN PROGRESS.
    Plain,
    /// To IN PROGRESS: takes the ticket unless someone else has it.
    Start,
    /// To IN PROGRESS although someone else has it; the person confirmed.
    TakeOver,
}

pub struct MoveRequest {
    pub repo: String,
    pub number: u64,
    pub target: TicketStatus,
    pub mode: MoveMode,
    /// The Change repositories of the ticket on GitHub, looked at (read only) for a branch.
    pub branch_repos: Vec<String>,
}

pub enum MoveOutcome {
    Moved { parsed: Box<ParsedIssue>, warnings: Vec<String>, lost_to: Option<String> },
    AssignedTo(String),
    Gone,
}

/// Re-reads the issue, applies the column (labels, state and, for IN PROGRESS, the assignee),
/// then for a start re-reads again: if someone else won the race this gives way.
fn move_issue(program: &std::path::Path, writer: &BoardAccount, req: &MoveRequest, cancel: &Cancel) -> Result<MoveOutcome, WriteFail> {
    let account = writer.login()?;
    let g = gh(program);
    let read = |cancel: &Cancel| -> Result<Option<ParsedIssue>, GhError> {
        match read_issue(&g, account, &req.repo, req.number, cancel) {
            Ok(json) => Ok(from_issue(&json)),
            Err(GhError::NoAccess) => Ok(None),
            Err(e) => Err(e),
        }
    };
    let Some(current) = read(cancel)? else { return Ok(MoveOutcome::Gone) };
    let mut warnings = Vec::new();
    if req.mode != MoveMode::Plain {
        if req.mode == MoveMode::Start
            && let Some(owner) = current.owner.as_deref().filter(|o| !same(o, account))
        {
            return Ok(MoveOutcome::AssignedTo(owner.to_string()));
        }
        for repo in &req.branch_repos {
            // Every branch whose name starts like this; an empty list when there is none.
            match g.get(account, &format!("repos/{repo}/git/matching-refs/heads/ticket-{}", req.number), &[], cancel) {
                Ok(found) => warnings.extend(ticket_branches(&found.json, req.number).into_iter().take(3).map(|branch| format!("The branch {branch} already exists in {repo}."))),
                Err(GhError::Cancelled) => return Err(GhError::Cancelled.into()),
                Err(_) => warnings.push(format!("Could not check {repo} for a branch of this ticket.")),
            }
        }
    }
    let mut fields = IssueFields { labels: Some(labels_after(&current.labels, req.target)), ..Default::default() };
    if is_open_for(req.target) != current.open {
        fields.state = Some(if is_open_for(req.target) { IssueState::Open } else { IssueState::Closed });
    }
    if req.mode != MoveMode::Plain {
        fields.assignees = Some(vec![account.to_string()]);
    }
    writer.verify_update(program, &req.repo, cancel)?;
    let json = send(&g, account, &WriteRequest::UpdateIssue { repo: req.repo.clone(), number: req.number, fields }, cancel)?;
    let mut parsed = from_issue(&json);
    let mut lost_to = None;
    if req.mode != MoveMode::Plain {
        parsed = read(cancel).map_err(WriteFail::Sent)?;
        if let Some(owner) = parsed.as_ref().and_then(|p| p.owner.clone()).filter(|o| !same(o, account)) {
            lost_to = Some(owner);
        }
    }
    let parsed = parsed.ok_or(WriteFail::Sent(GhError::Unreadable))?;
    Ok(MoveOutcome::Moved { parsed: Box::new(parsed), warnings, lost_to })
}

pub struct SaveRequest {
    pub repo: String,
    pub number: u64,
    pub content: IssueContent,
    pub status: TicketStatus,
    pub base: Synced,
}

pub enum SaveOutcome {
    Saved(Box<ParsedIssue>),
    /// GitHub changed meanwhile: nothing was written.
    Changed(Box<ParsedIssue>),
    Gone,
}

/// Writes the ticket to its issue, unless the issue changed since the last state in step.
fn save_issue(program: &std::path::Path, writer: &BoardAccount, req: &SaveRequest, cancel: &Cancel) -> Result<SaveOutcome, WriteFail> {
    let account = writer.login()?;
    let g = gh(program);
    let current = match read_issue(&g, account, &req.repo, req.number, cancel) {
        Ok(json) => from_issue(&json),
        Err(GhError::NoAccess) => None,
        Err(e) => return Err(e.into()),
    };
    let Some(current) = current else { return Ok(SaveOutcome::Gone) };
    if current.synced != req.base {
        return Ok(SaveOutcome::Changed(Box::new(current)));
    }
    let mut fields = IssueFields {
        title: Some(req.content.title.clone()),
        body: Some(req.content.body.clone()),
        labels: Some(labels_after(&current.labels, req.status)),
        ..Default::default()
    };
    if is_open_for(req.status) != current.open {
        fields.state = Some(if is_open_for(req.status) { IssueState::Open } else { IssueState::Closed });
    }
    writer.verify_update(program, &req.repo, cancel)?;
    let json = send(&g, account, &WriteRequest::UpdateIssue { repo: req.repo.clone(), number: req.number, fields }, cancel)?;
    let parsed = from_issue(&json).ok_or(WriteFail::Sent(GhError::Unreadable))?;
    Ok(SaveOutcome::Saved(Box::new(parsed)))
}

// ---------- applying what was read (pure on the stores) ----------

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ReadSummary {
    pub imported: usize,
    pub updated: usize,
    pub conflicts: usize,
    pub gone: usize,
    pub linked: usize,
}

/// What a read of one issue means for the shared ticket `t` that is tied to it. Returns what
/// changed: `Some(true)` the ticket took GitHub's version, `Some(false)` a new conflict.
pub fn merge_one(tickets: &mut TicketStore, t: &Ticket, p: &ParsedIssue) -> Result<Option<bool>, String> {
    let Some(r) = t.remote.as_ref() else { return Ok(None) };
    let base = r.base.clone().unwrap_or_else(|| t.synced());
    let (updated_at, owner) = (p.updated_at.clone(), p.owner.clone());
    let meta = |r: &mut commit_bird_core::workbench::RemoteTicket| {
        r.updated_at = updated_at.clone();
        r.owner = owner.clone();
        r.gone = false;
        r.hidden = false;
    };
    match merge(&t.synced(), &base, &p.synced) {
        Merge::TakeRemote if t.synced() != p.synced => {
            tickets.apply_remote(&t.id, &p.synced, &p.updated_at, p.owner.clone())?;
            Ok(Some(true))
        }
        Merge::TakeRemote | Merge::InSync => {
            tickets.update_remote(&t.id, |r| {
                meta(r);
                r.base = Some(p.synced.clone());
                r.theirs = None;
            })?;
            Ok(None)
        }
        Merge::OfferSave => {
            tickets.update_remote(&t.id, |r| {
                meta(r);
                r.theirs = None;
            })?;
            Ok(None)
        }
        Merge::Conflict => {
            let fresh = r.theirs.as_ref() != Some(&p.synced);
            tickets.update_remote(&t.id, |r| {
                meta(r);
                r.theirs = Some(p.synced.clone());
            })?;
            Ok(fresh.then_some(false))
        }
    }
}

/// Brings the issues read from the board of `repo` into the tickets of `workspace`: matched by
/// issue number, new ones become shared tickets of the project that has this board, a ticket
/// whose issue is not there keeps its copy and says so. `complete`: all issues were read.
pub fn merge_issues(tickets: &mut TicketStore, ignored: &IgnoredIssues, projects: &[Project], workspace: &str, repo: &str, issues: &[Value], complete: bool) -> Result<ReadSummary, String> {
    let mut parsed: Vec<ParsedIssue> = Vec::new();
    for p in issues.iter().filter_map(from_issue) {
        if !parsed.iter().any(|q| q.number == p.number) {
            parsed.push(p);
        }
    }
    let mut summary = ReadSummary::default();
    let linked_here = |t: &Ticket| t.workspace == workspace && t.remote.as_ref().is_some_and(|r| same(&r.repository, repo));
    let local: Vec<Ticket> = tickets.list().into_iter().filter(linked_here).collect();
    for t in &local {
        let Some(r) = t.remote.as_ref() else { continue };
        match parsed.iter().find(|p| p.number == r.number) {
            Some(p) => match merge_one(tickets, t, p)? {
                Some(true) => summary.updated += 1,
                Some(false) => summary.conflicts += 1,
                None => {}
            },
            None if complete && !r.gone => {
                tickets.update_remote(&t.id, |r| r.gone = true)?;
                summary.gone += 1;
            }
            None => {}
        }
    }
    for p in &parsed {
        if local.iter().any(|t| t.remote.as_ref().is_some_and(|r| r.number == p.number)) || ignored.contains(repo, p.number) {
            continue;
        }
        // An issue made by an earlier publish that was not recorded: link it, do not copy it.
        let all = tickets.list();
        if let Some(t) = all.iter().find(|t| t.workspace == workspace && t.id == p.uid && t.remote.is_none()) {
            tickets.link(&t.id, repo, p.number, &p.updated_at, p.owner.clone())?;
            tickets.update_remote(&t.id, |r| r.base = Some(p.synced.clone()))?;
            summary.linked += 1;
            continue;
        }
        let candidates: Vec<&Project> = projects.iter().filter(|pr| pr.workspace == workspace && pr.board_repository.as_deref().is_some_and(|b| same(b, repo))).collect();
        let Some(project) = candidates.iter().find(|pr| pr.name == p.project).or(candidates.first()) else { continue };
        let mut repositories: Vec<TicketRepository> = Vec::new();
        for (full, purpose) in &p.repositories {
            let known = project.repositories.iter().find(|r| r.github.as_deref().is_some_and(|g| same(g, full)));
            if let Some(known) = known.filter(|k| !repositories.iter().any(|r| r.repository_id == k.id)) {
                repositories.push(TicketRepository { repository_id: known.id.clone(), purpose: *purpose });
            }
        }
        let remote = commit_bird_core::workbench::RemoteTicket {
            repository: repo.to_string(),
            number: p.number,
            updated_at: p.updated_at.clone(),
            synced_revision: 1,
            owner: p.owner.clone(),
            base: None,
            theirs: None,
            gone: false,
            hidden: false,
        };
        tickets.add_shared(NewShared { synced: p.synced.clone(), workspace: workspace.to_string(), project_id: Some(project.id.clone()), repositories, remote })?;
        summary.imported += 1;
    }
    Ok(summary)
}

/// The conflict of a ticket as the panel shows it: the fields that differ.
pub fn conflict_diffs(ticket: &Ticket) -> Vec<commit_bird_core::workbench::sharing::FieldDiff> {
    ticket.remote.as_ref().and_then(|r| r.theirs.as_ref()).map(|theirs| field_diffs(&ticket.synced(), theirs)).unwrap_or_default()
}

// ---------- the services ----------

impl WorkbenchServices {
    pub(super) fn merge_board(&mut self, workspace: &str, repo: &str, issues: &[Value], complete: bool) -> Result<ReadSummary, String> {
        let projects = self.projects.list();
        merge_issues(&mut self.tickets, &self.ignored, &projects, workspace, repo, issues, complete)
    }

    /// The access to the board ended: its cached shared tickets are hidden, not deleted.
    pub(super) fn hide_board(&mut self, workspace: &str, repo: &str) -> Result<usize, String> {
        let mut count = 0;
        for t in self.tickets.list() {
            if t.workspace == workspace && t.remote.as_ref().is_some_and(|r| same(&r.repository, repo) && !r.hidden) {
                self.tickets.update_remote(&t.id, |r| r.hidden = true)?;
                count += 1;
            }
        }
        Ok(count)
    }

    pub(super) fn remove_hidden(&mut self, workspace: &str) -> Result<usize, String> {
        let hidden: Vec<String> = self.tickets.list().into_iter().filter(|t| t.workspace == workspace && t.remote.as_ref().is_some_and(|r| r.hidden)).map(|t| t.id).collect();
        for id in &hidden {
            self.tickets.delete(id)?;
        }
        Ok(hidden.len())
    }

    pub(super) fn apply_published(&mut self, repo: &str, result: &PublishResult) -> Result<(), String> {
        for done in &result.done {
            self.tickets.link(&done.ticket, repo, done.number, &done.updated_at, done.owner.clone())?;
            if let Some(base) = &done.base {
                self.tickets.update_remote(&done.ticket, |r| r.base = Some(base.clone()))?;
            }
        }
        Ok(())
    }

    pub(super) fn stop_sharing(&mut self, id: &str) -> Result<(), String> {
        let ticket = self.tickets.get(id)?;
        if let Some(remote) = &ticket.remote {
            self.ignored.add(&remote.repository, remote.number)?;
        }
        self.tickets.unlink(id)?;
        Ok(())
    }

    pub(super) fn delete_shared(&mut self, id: &str) -> Result<(), String> {
        if let Some(remote) = self.tickets.get(id)?.remote {
            self.ignored.add(&remote.repository, remote.number)?;
        }
        self.tickets.delete(id)
    }

    pub(super) fn resolve_conflict(&mut self, id: &str, take_theirs: bool) -> Result<(), String> {
        let ticket = self.tickets.get(id)?;
        let Some(theirs) = ticket.remote.as_ref().and_then(|r| r.theirs.clone()) else { return Err("There is no conflict on this ticket.".into()) };
        if take_theirs {
            let (updated_at, owner) = ticket.remote.as_ref().map(|r| (r.updated_at.clone(), r.owner.clone())).unwrap_or_default();
            self.tickets.apply_remote(id, &theirs, &updated_at, owner)?;
        } else {
            // Keep mine: GitHub's version becomes the state in step, so mine is offered as a Save.
            self.tickets.update_remote(id, |r| {
                r.base = Some(theirs.clone());
                r.theirs = None;
            })?;
        }
        Ok(())
    }

    /// The issue content for a ticket of a project: the repositories with a GitHub address and
    /// the project name. `excerpt` only when the person ticked it.
    pub(super) fn issue_for(&self, ticket: &Ticket, excerpt: bool) -> Result<IssueContent, String> {
        let project = ticket.project_id.as_deref().and_then(|id| self.projects.get(id).ok());
        preview::issue_content(ticket, project.as_ref(), excerpt)
    }
}

// ---------- the store: actions of the person ----------

impl WorkbenchAction {
    /// Whether the action is one of the sharing actions handled here.
    pub(super) fn is_sharing(&self, w: &WorkbenchState) -> bool {
        let shared = |id: &String| w.all_tickets.iter().any(|t| &t.id == id && t.is_shared());
        match self {
            Self::RefreshBoard
            | Self::OpenPublish { .. }
            | Self::PublishToggleExcerpt(_)
            | Self::PublishUnderstood(_)
            | Self::PublishCancel
            | Self::PublishConfirm
            | Self::ToggleSelect(_)
            | Self::SaveShared(_)
            | Self::TakeOver(_)
            | Self::StopSharing(_)
            | Self::ResolveConflict { .. }
            | Self::RemoveHidden
            | Self::CopyIssueLink(_) => true,
            Self::MoveTicket { id, .. } | Self::DeleteTicket(id) => shared(id),
            _ => false,
        }
    }
}

fn describe_failure(what: &str, fail: &WriteFail) -> String {
    match fail {
        WriteFail::Changed(message) => format!("{what} stopped. {message}"),
        WriteFail::Check(error) => format!("{what} stopped before sending. {}", crate::github::error_text(error)),
        WriteFail::Sent(error) if error.write_unknown() && !matches!(error, GhError::Cancelled) => {
            let said = crate::github::unanswered_text(error);
            format!("{what} did not get an answer, so it may have reached GitHub. {said} Refresh reads the board before anything is made again.")
        }
        WriteFail::Sent(error) => format!("{what} did not happen. {}", crate::github::error_text(error)),
    }
}

impl Store {
    pub(super) fn shared_action(&mut self, action: WorkbenchAction, cx: &mut Context<Self>) {
        match action {
            WorkbenchAction::RefreshBoard => {
                self.activate();
                self.refresh_board(false, cx);
                self.ensure_poll(cx);
            }
            WorkbenchAction::ToggleSelect(id) => {
                let selected = &mut self.state.workbench.shared.selected;
                if !selected.remove(&id) {
                    selected.insert(id);
                }
                cx.emit(StoreEvent::WorkbenchChanged);
                cx.notify();
            }
            WorkbenchAction::OpenPublish { ids } => self.open_publish(ids, cx),
            WorkbenchAction::PublishToggleExcerpt(id) => {
                if let Some(d) = self.state.workbench.shared.publish.as_mut() {
                    d.toggle(id);
                }
                cx.emit(StoreEvent::WorkbenchChanged);
                cx.notify();
            }
            WorkbenchAction::PublishUnderstood(on) => {
                if let Some(d) = self.state.workbench.shared.publish.as_mut() {
                    d.understood = on;
                }
                cx.emit(StoreEvent::WorkbenchChanged);
                cx.notify();
            }
            WorkbenchAction::PublishCancel => {
                self.state.workbench.shared.publish = None;
                self.state.workbench.github.errors.remove(&github::Spot::Board);
                cx.emit(StoreEvent::WorkbenchChanged);
                cx.notify();
            }
            WorkbenchAction::PublishConfirm => self.confirm_publish(cx),
            WorkbenchAction::SaveShared(id) => self.save_shared(id, cx),
            WorkbenchAction::MoveTicket { id, status } => self.move_shared(id, status, MoveMode::Plain, cx),
            WorkbenchAction::TakeOver(id) => self.move_shared(id, TicketStatus::InProgress, MoveMode::TakeOver, cx),
            WorkbenchAction::StopSharing(id) => self.local_shared(cx, "Stopped sharing on this PC. The issue stays on GitHub.", |w| w.stop_sharing(&id)),
            WorkbenchAction::DeleteTicket(id) => self.local_shared(cx, "Ticket deleted here. The issue stays on GitHub and is not read in again.", |w| w.delete_shared(&id)),
            WorkbenchAction::ResolveConflict { id, take_theirs } => self.local_shared(cx, if take_theirs { "Took GitHub's version. The ticket needs approval again." } else { "Kept your version. Save to GitHub to send it." }, |w| w.resolve_conflict(&id, take_theirs)),
            WorkbenchAction::RemoveHidden => {
                let workspace = self.state.workbench.active_workspace.clone();
                let workspace = if workspace.is_empty() { PERSONAL_WORKSPACE.to_string() } else { workspace };
                let mut removed = 0;
                self.local_shared(cx, "Removed.", |w| w.remove_hidden(&workspace).map(|n| removed = n));
                let _ = removed;
            }
            WorkbenchAction::CopyIssueLink(id) => {
                let link = self.state.workbench.all_tickets.iter().find(|t| t.id == id).and_then(|t| t.remote.as_ref()).map(|r| issue_url(&r.repository, r.number));
                match link {
                    Some(link) => {
                        crate::clipboard::copy(link.clone(), cx);
                        self.state.workbench.shared.copied = Some(link);
                        self.workbench_message(Message::info("Link copied. Paste it in your browser."), cx);
                    }
                    None => self.workbench_message(Message::error("This ticket is only on this PC."), cx),
                }
            }
            _ => {}
        }
    }

    /// A change that only touches this PC's files, then the notice.
    fn local_shared(&mut self, cx: &mut Context<Self>, notice: &str, change: impl FnOnce(&mut WorkbenchServices) -> Result<(), String>) {
        let Some(w) = self.workbench.as_mut() else { return };
        let result = change(w);
        w.publish(&mut self.state.workbench);
        match result {
            Ok(()) => self.workbench_message(Message::info(notice), cx),
            Err(e) => self.workbench_message(Message::error(e), cx),
        }
        cx.emit(StoreEvent::WorkbenchChanged);
        cx.notify();
    }

    fn ticket(&self, id: &str) -> Option<Ticket> {
        self.state.workbench.all_tickets.iter().find(|t| t.id == id).cloned()
    }

    fn board_account(&self, ticket: &Ticket) -> Option<BoardAccount> {
        let owner = self.state.workbench.active();
        if owner.id != ticket.workspace || owner.account.is_none() { return None; }
        Some(BoardAccount { owner, owners: self.workbench.as_ref()?.workspaces.clone() })
    }

    /// The boards (lower-case `owner/name`, as typed) of the projects of the active workspace.
    fn boards(&self) -> Vec<String> {
        let mut boards: Vec<String> = Vec::new();
        for project in self.state.workbench.projects.iter() {
            if let Some(b) = project.board_repository.as_deref().filter(|b| !boards.iter().any(|x| same(x, b))) {
                boards.push(b.to_string());
            }
        }
        boards
    }

    fn refresh_board(&mut self, auto: bool, cx: &mut Context<Self>) {
        let workspace = self.state.workbench.active();
        let (Some(account), false) = (workspace.account.clone(), workspace.kind == WorkspaceKind::Personal) else {
            if !auto {
                self.workbench_message(Message::error("Refresh reads the board of a GitHub workspace. Switch to one first."), cx);
            }
            return;
        };
        let boards = self.boards();
        if boards.is_empty() {
            if !auto {
                self.workbench_message(Message::error("No project of this workspace has a board repository. Set one in Projects."), cx);
            }
            return;
        }
        let jobs: Vec<(String, Option<String>)> = boards.iter().map(|b| (b.clone(), self.state.workbench.shared.etags.get(&b.to_lowercase()).cloned())).collect();
        let spot = if auto { github::Spot::BoardAuto } else { github::Spot::Board };
        self.state.workbench.shared.auto_running = auto;
        let workspace_id = workspace.id.clone();
        self.gh_start(
            Work::Board,
            spot,
            move |program, cancel| read_boards(program, &account, jobs, cancel),
            move |store, results, cx| store.board_read_done(&workspace_id, results, auto, cx),
            cx,
        );
    }

    fn board_read_done(&mut self, workspace: &str, results: BoardResults, auto: bool, cx: &mut Context<Self>) {
        self.state.workbench.shared.auto_running = false;
        let now = now_ms();
        let mut total = ReadSummary::default();
        let (mut changed, mut unchanged) = (false, 0usize);
        let mut problems: Vec<String> = Vec::new();
        for (repo, result) in results {
            let key = repo.to_lowercase();
            let Some(w) = self.workbench.as_mut() else { return };
            match result {
                Ok(BoardRead::NotModified) => {
                    unchanged += 1;
                    self.state.workbench.shared.last_read.insert(key, now);
                }
                Ok(BoardRead::Issues { issues, etag, truncated }) => {
                    match w.merge_board(workspace, &repo, &issues, !truncated) {
                        Ok(s) => {
                            total.imported += s.imported;
                            total.updated += s.updated;
                            total.conflicts += s.conflicts;
                            total.gone += s.gone;
                            total.linked += s.linked;
                            changed = true;
                        }
                        Err(e) => problems.push(e),
                    }
                    let shared = &mut self.state.workbench.shared;
                    match etag {
                        Some(etag) => drop(shared.etags.insert(key.clone(), etag)),
                        None => drop(shared.etags.remove(&key)),
                    }
                    if truncated {
                        shared.notes.insert(key.clone(), MORE_TEXT.into());
                    } else {
                        shared.notes.remove(&key);
                    }
                    shared.last_read.insert(key, now);
                }
                Err(error @ (GhError::NoAccess | GhError::Restricted { .. })) => {
                    let hidden = w.hide_board(workspace, &repo).unwrap_or(0);
                    let shared = &mut self.state.workbench.shared;
                    shared.etags.remove(&key);
                    shared.last_read.insert(key, now);
                    let _ = error;
                    problems.push(format!("Your account cannot see {repo} any more. {} hidden here.", if hidden == 1 { "1 shared ticket is".to_string() } else { format!("{hidden} shared tickets are") }));
                }
                Err(GhError::RateLimited { seconds }) => {
                    self.state.workbench.shared.backoff_until = now + seconds * 1000;
                    problems.push(github::error_text(&GhError::RateLimited { seconds }));
                }
                Err(other) => problems.push(github::error_text(&other)),
            }
        }
        if let Some(w) = self.workbench.as_mut() {
            w.publish(&mut self.state.workbench);
        }
        if let Some(problem) = problems.first() {
            self.state.workbench.github.errors.insert(github::Spot::Board, problem.clone());
            if !auto {
                self.workbench_message(Message::error(problem.clone()), cx);
            }
        }
        if !auto && problems.is_empty() {
            let mut parts: Vec<String> = Vec::new();
            for (n, one, many) in [(total.imported, "new ticket", "new tickets"), (total.updated, "updated", "updated"), (total.conflicts, "conflict", "conflicts"), (total.linked, "linked", "linked"), (total.gone, "no longer on GitHub", "no longer on GitHub")] {
                if n > 0 {
                    parts.push(plural(n, one, many));
                }
            }
            let text = if parts.is_empty() && changed || (parts.is_empty() && unchanged > 0) { "Nothing changed on GitHub.".to_string() } else { format!("Board read: {}.", parts.join(", ")) };
            self.workbench_message(Message::info(text), cx);
        }
    }

    /// Opens the Publish panel and reads the board repository.
    fn open_publish(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        let w = &self.state.workbench;
        let workspace = w.active();
        let Some(account) = workspace.account.clone().filter(|_| workspace.kind != WorkspaceKind::Personal) else {
            return self.workbench_message(Message::error("Publishing needs a GitHub workspace. Personal tickets stay on this PC."), cx);
        };
        let tickets: Vec<Ticket> = ids.iter().filter_map(|id| w.tickets.iter().find(|t| &t.id == id).cloned()).collect();
        if tickets.is_empty() {
            return self.workbench_message(Message::error("Choose the draft tickets to publish."), cx);
        }
        if let Some(t) = tickets.iter().find(|t| t.is_shared() || t.status == TicketStatus::Done) {
            let why = if t.is_shared() { "is already shared" } else { "is done, and a finished ticket is not published" };
            return self.workbench_message(Message::error(format!("Ticket #{} {why}.", t.number)), cx);
        }
        let projects: BTreeSet<Option<String>> = tickets.iter().map(|t| t.project_id.clone()).collect();
        let Some(Some(project_id)) = projects.iter().next().filter(|_| projects.len() == 1).cloned() else {
            return self.workbench_message(Message::error("Choose tickets of one project. Each project has its own board repository."), cx);
        };
        let Some(project) = w.project(&project_id).cloned() else { return self.workbench_message(Message::error("The project of this ticket was not found."), cx) };
        let Some(repo) = project.board_repository.clone() else {
            return self.workbench_message(Message::error(format!("The project {} has no board repository. Set one in Projects, under Board repository.", one_line(&project.name))), cx);
        };
        if tickets.len() != ids.len() {
            return self.workbench_message(Message::error("The selected drafts changed. Review the tickets again."), cx);
        }
        let mut dialog = match PublishDialog::new(workspace, &project, &tickets) {
            Ok(d) => d,
            Err(error) => return self.workbench_message(Message::error(error), cx),
        };
        dialog.unavailable=match self.publication_sources(&tickets){
            Ok(ids)=>ids,
            Err(e)=>return self.workbench_message(Message::error(e),cx),
        };
        let asked = repo;
        let opened = dialog.drafts.clone();
        let started = self.gh_start(
            Work::Check,
            github::Spot::Board,
            move |program, cancel| github::repository(program, &account, &asked, cancel),
            move |store, row, _| {
                if let Some(d) = store.state.workbench.shared.publish.as_mut().filter(|d| Arc::ptr_eq(&d.drafts, &opened)) {
                    d.check = Some(d.target(&row));
                }
            },
            cx,
        );
        if started {
            self.activate();
            self.state.workbench.shared.publish = Some(dialog);
            self.ensure_poll(cx);
        }
    }

    /// Publish in the panel: only after the repository was read, and only with the tick for a
    /// public one.
    fn confirm_publish(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.state.workbench.shared.publish.clone() else { return };
        if self.state.focus_active() {
            return self.workbench_message(Message::info("Meeting focus is on. GitHub waits until it ends."), cx);
        }
        match &dialog.check {
            None => return self.workbench_message(Message::error("Wait until the repository has been read."), cx),
            Some(BoardCheck::NoAccess) => return self.workbench_message(Message::error(format!("Your account cannot see {}. Nothing was published.", dialog.repo)), cx),
            Some(BoardCheck::Public) if !dialog.understood => return self.workbench_message(Message::error(format!("{} is public. Tick \"I understand that everyone can see these tickets\" to publish there.", dialog.repo)), cx),
            _ => {}
        }
        let Some(w) = self.workbench.as_ref() else { return };
        let state = &self.state.workbench;
        let items = match w.projects.get(&dialog.project_id)
            .and_then(|project| dialog.items(&state.active(), &project, &state.tickets)) {
            Ok(items) => items,
            Err(error) => {
                self.state.workbench.shared.publish = None;
                return self.workbench_message(Message::error(error), cx);
            }
        };
        let tickets=dialog.drafts.iter().filter_map(|d|state.tickets.iter().find(|t|t.id==d.id).cloned()).collect::<Vec<_>>();
        let sources=self.publication_sources(&tickets);
        if sources.as_ref()!=Ok(&dialog.unavailable) || dialog.unavailable.iter().any(|id|dialog.excerpt.contains(id)){
            self.state.workbench.shared.publish=None;
            return self.workbench_message(Message::error(sources.err().unwrap_or_else(||"Sources changed. Review this publication again without unavailable excerpts.".into())),cx)
        }
        let owners = w.workspaces.clone();
        let done_repo = dialog.repo.clone();
        let started = self.gh_start_with(
            false,
            Work::Write,
            github::Spot::Board,
            move |program, cancel| Ok(publish(program, &owners, &dialog, items, cancel)),
            move |store, result, cx| store.publish_done(&done_repo, result, cx),
            cx,
        );
        if started {
            self.state.workbench.shared.publish = None;
        }
    }

    fn publish_done(&mut self, repo: &str, result: Result<PublishResult, WriteFail>, cx: &mut Context<Self>) {
        let Some(w) = self.workbench.as_mut() else { return };
        let message = match result {
            Err(fail) => Message::error(describe_failure("Publishing", &fail)),
            Ok(result) => {
                let recorded = w.apply_published(repo, &result);
                let published: BTreeSet<&String> = result.done.iter().map(|d| &d.ticket).collect();
                self.state.workbench.shared.selected.retain(|id| !published.contains(id));
                let linked = result.done.iter().filter(|d| d.base.is_some()).count();
                let made = result.done.len() - linked;
                let mut text = format!("Published {} to {repo}.", plural(made, "ticket", "tickets"));
                if linked > 0 {
                    text.push_str(&format!(" {} already there and linked.", plural(linked, "issue was", "issues were")));
                }
                match (&result.failed, recorded) {
                    (_, Err(e)) => Message::error(format!("{text} But the tickets could not be marked as shared here. {e}")),
                    (Some((_, fail)), _) => Message::error(format!("{text} {}", describe_failure(&format!("The next ticket ({} not published)", plural(result.skipped + 1, "ticket", "tickets")), fail))),
                    (None, _) => Message::info(text),
                }
            }
        };
        if let Some(w) = self.workbench.as_mut() {
            w.publish(&mut self.state.workbench);
        }
        if message.error {
            self.state.workbench.github.errors.insert(github::Spot::Board, message.text.clone());
        }
        self.workbench_message(message, cx);
    }

    fn save_shared(&mut self, id: String, cx: &mut Context<Self>) {
        let (Some(ticket), Some(w)) = (self.ticket(&id), self.workbench.as_ref()) else { return };
        let Some(remote) = ticket.remote.clone() else {
            return self.workbench_message(Message::error("This ticket is only on this PC."), cx);
        };
        let Some(writer) = self.board_account(&ticket) else {
            return self.workbench_message(Message::error("Reopen the original GitHub board before changing this issue."), cx);
        };
        if remote.theirs.is_some() {
            return self.workbench_message(Message::error("Resolve the conflict first: keep yours or take theirs."), cx);
        }
        if !ticket.changed_here() {
            return self.workbench_message(Message::info("Nothing to save: GitHub has this version."), cx);
        }
        let content = match w.issue_for(&ticket, false) {
            Ok(c) => c,
            Err(e) => return self.workbench_message(Message::error(e), cx),
        };
        let request = SaveRequest { repo: remote.repository.clone(), number: remote.number, content, status: ticket.status, base: remote.base.clone().unwrap_or_else(|| ticket.synced()) };
        self.gh_start_with(
            false,
            Work::Write,
            github::Spot::Board,
            move |program, cancel| Ok(save_issue(program, &writer, &request, cancel)),
            move |store, result, cx| store.save_done(&id, result, cx),
            cx,
        );
    }

    fn save_done(&mut self, id: &str, result: Result<SaveOutcome, WriteFail>, cx: &mut Context<Self>) {
        let ticket = self.ticket(id);
        let (Some(w), Some(ticket)) = (self.workbench.as_mut(), ticket) else { return };
        let message = match result {
            Err(fail) => Message::error(describe_failure("Saving to GitHub", &fail)),
            Ok(SaveOutcome::Saved(parsed)) => match w.tickets.after_save(id, &parsed.updated_at, parsed.owner.clone()) {
                Ok(_) => Message::info("Saved to GitHub."),
                Err(e) => Message::error(e),
            },
            Ok(SaveOutcome::Changed(parsed)) => {
                // Nothing was written: GitHub changed first, so the two versions are merged.
                let _ = merge_one(&mut w.tickets, &ticket, &parsed);
                Message::error("GitHub has changed since you last read it, so nothing was saved. Check the ticket: you may have to choose between the two versions.")
            }
            Ok(SaveOutcome::Gone) => {
                let _ = w.tickets.update_remote(id, |r| r.gone = true);
                Message::error("This issue is no longer visible on GitHub. Your copy stays here.")
            }
        };
        w.publish(&mut self.state.workbench);
        if message.error {
            self.state.workbench.github.errors.insert(github::Spot::Board, message.text.clone());
        }
        self.workbench_message(message, cx);
    }

    /// Moves a shared ticket: GitHub first, then this PC. A move to IN PROGRESS takes the ticket.
    fn move_shared(&mut self, id: String, status: TicketStatus, mode: MoveMode, cx: &mut Context<Self>) {
        let Some(ticket) = self.ticket(&id) else { return };
        let Some(remote) = ticket.remote.clone() else {
            return self.workbench_message(Message::error("This ticket is only on this PC."), cx);
        };
        let Some(writer) = self.board_account(&ticket) else {
            return self.workbench_message(Message::error("Reopen the original GitHub board before changing this issue."), cx);
        };
        if ticket.status == status && mode == MoveMode::Plain {
            return;
        }
        if remote.theirs.is_some() {
            return self.workbench_message(Message::error("Resolve the conflict first: keep yours or take theirs."), cx);
        }
        if remote.gone || remote.hidden {
            return self.workbench_message(Message::error("This issue is not visible on GitHub. Refresh first."), cx);
        }
        if ticket.status == TicketStatus::Todo && !ticket.approved() {
            return self.workbench_message(Message::error("Approve the ticket before moving it out of TODO."), cx);
        }
        let mode = if status == TicketStatus::InProgress && mode == MoveMode::Plain { MoveMode::Start } else { mode };
        let branch_repos: Vec<String> = self
            .state
            .workbench
            .project_of(&ticket)
            .into_iter()
            .flat_map(|p| p.repositories.iter())
            .filter(|r| ticket.repositories.iter().any(|t| t.repository_id == r.id && t.purpose == RepoPurpose::Change))
            .filter_map(|r| r.github.clone())
            .collect();
        let request = MoveRequest { repo: remote.repository.clone(), number: remote.number, target: status, mode, branch_repos };
        self.gh_start_with(
            false,
            Work::Write,
            github::Spot::Board,
            move |program, cancel| Ok(move_issue(program, &writer, &request, cancel)),
            move |store, result, cx| store.move_done(&id, status, result, cx),
            cx,
        );
    }

    fn move_done(&mut self, id: &str, status: TicketStatus, result: Result<MoveOutcome, WriteFail>, cx: &mut Context<Self>) {
        let ticket = self.ticket(id);
        let (Some(w), Some(ticket)) = (self.workbench.as_mut(), ticket) else { return };
        self.state.workbench.shared.assigned_to.remove(id);
        let message = match result {
            Err(fail) => Message::error(describe_failure("The move", &fail)),
            Ok(MoveOutcome::AssignedTo(login)) => {
                self.state.workbench.shared.assigned_to.insert(id.to_string(), login.clone());
                Message::error(format!("{login} already has this ticket. Use Take over to start it anyway."))
            }
            Ok(MoveOutcome::Gone) => {
                let _ = w.tickets.update_remote(id, |r| r.gone = true);
                Message::error("This issue is no longer visible on GitHub. Your copy stays here.")
            }
            Ok(MoveOutcome::Moved { parsed, warnings, lost_to: Some(login) }) => {
                // Someone else won: this PC shows what GitHub has now.
                let _ = merge_one(&mut w.tickets, &ticket, &parsed);
                let extra = warnings.join(" ");
                Message::error(format!("{login} took this ticket first, so you did not start it. {extra}").trim().to_string())
            }
            Ok(MoveOutcome::Moved { parsed, warnings, lost_to: None }) => match w.tickets.after_move(id, status, &parsed.updated_at, parsed.owner.clone()) {
                Ok(_) => {
                    let tail = if warnings.is_empty() { String::new() } else { format!(" {}", warnings.join(" ")) };
                    if warnings.is_empty() { Message::info(format!("Moved to {}.", status.label())) } else { Message::error(format!("Moved to {}.{tail}", status.label())) }
                }
                Err(e) => Message::error(e),
            },
        };
        w.publish(&mut self.state.workbench);
        if message.error {
            self.state.workbench.github.errors.insert(github::Spot::Board, message.text.clone());
        }
        self.workbench_message(message, cx);
        cx.emit(StoreEvent::WorkbenchChanged);
    }

    // ---------- the periodic read ----------

    /// The person pressed Refresh or Publish: the periodic read may run from now on.
    fn activate(&mut self) {
        let shared = &mut self.state.workbench.shared;
        if !shared.activated {
            shared.activated = true;
            shared.activated_at = now_ms();
        }
    }

    pub(super) fn ensure_poll(&mut self, cx: &mut Context<Self>) {
        if self.state.workbench.shared.polling {
            return;
        }
        self.state.workbench.shared.polling = true;
        let every = poll_interval();
        let tick = (every / 4).clamp(100, 2_000);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(tick)).await;
                if this.update(cx, |store, cx| store.poll_tick(every, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Reads the board again when it is due: only while the Board page is open, the window is
    /// visible, Meeting focus is off, nothing else runs, and the person pressed Refresh or
    /// Publish once in this run. A read never writes.
    fn poll_tick(&mut self, every: u64, cx: &mut Context<Self>) {
        let s = &self.state;
        let shared = &s.workbench.shared;
        let visible = cx.try_global::<crate::windows::AppWindows>().and_then(|w| w.workspace.as_ref()).is_some_and(|(_, _, hwnd)| crate::win::visible(*hwnd));
        let now = now_ms();
        let last = self.boards().iter().filter_map(|b| shared.last_read.get(&b.to_lowercase()).copied()).min().unwrap_or(0).max(shared.activated_at);
        let due = now >= last + every && now >= shared.backoff_until;
        if shared.activated && due && visible && s.page == Page::Board && !s.focus_active() && s.workbench.github.work.is_none() && shared.publish.is_none() {
            self.refresh_board(true, cx);
        }
    }
}
