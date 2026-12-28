//! Local ticket drafts: what a meeting turned into, on a four column board. Tickets
//! are plain files, one `<id>.json` each in `tickets/`. Nothing here touches GitHub.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{LoadReport, PERSONAL_WORKSPACE, SkippedFile, is_id, new_id, read_text_file};
use crate::history::{now_ms, write_private_json};
use crate::text::{bounded_text, js_trim};

pub const TICKETS_DIR: &str = "tickets";
/// The next ticket number, kept beside the tickets so a deleted number is not reused.
pub const COUNTER_FILE: &str = "next-number.json";

pub const TITLE_MAX: usize = 200;
pub const DESCRIPTION_MAX: usize = 20_000;
pub const EXCERPT_MAX: usize = 4_000;
/// One acceptance criterion or question.
pub const LINE_MAX: usize = 500;
/// Acceptance criteria, and questions, per ticket.
pub const LINES_MAX: usize = 30;
pub const REPOSITORIES_MAX: usize = 20;
/// Draft tickets one meeting can have.
pub const DRAFTS_PER_MEETING_MAX: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TicketStatus {
    Todo,
    InProgress,
    Review,
    Done,
}

impl TicketStatus {
    pub const ALL: [TicketStatus; 4] = [Self::Todo, Self::InProgress, Self::Review, Self::Done];

    /// The column heading.
    pub fn label(self) -> &'static str {
        match self {
            Self::Todo => "TODO",
            Self::InProgress => "IN PROGRESS",
            Self::Review => "REVIEW",
            Self::Done => "DONE",
        }
    }
}

/// Whether a ticket changes a repository or only reads it for context.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RepoPurpose {
    Change,
    Reference,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TicketRepository {
    pub repository_id: String,
    pub purpose: RepoPurpose,
}

/// A ticket as the AI proposes it. `repository_ids` are the repositories the work
/// touches; they become Change repositories.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftTicket {
    pub title: String,
    pub description: String,
    pub acceptance: Vec<String>,
    pub questions: Vec<String>,
    pub excerpt: String,
    pub repository_ids: Vec<String>,
    /// Who took the work in the meeting: a name of its speakers. Only a suggestion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

/// An approval is for one revision of a ticket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    /// Milliseconds since the Unix epoch.
    pub at: i64,
    pub revision: u64,
}

/// The fields a shared ticket keeps in step with its GitHub issue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Synced {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub acceptance: Vec<String>,
    #[serde(default)]
    pub questions: Vec<String>,
    pub status: TicketStatus,
}

/// The GitHub issue a shared ticket is tied to (the board repository of its project).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteTicket {
    /// `owner/name` of the board repository.
    pub repository: String,
    pub number: u64,
    /// GitHub's `updated_at` as last read.
    #[serde(default)]
    pub updated_at: String,
    /// The local revision that was last in step with the issue.
    pub synced_revision: u64,
    /// Login of the single assignee, as last read.
    #[serde(default)]
    pub owner: Option<String>,
    /// The content last in step with GitHub: what "changed here" and "changed there" are
    /// measured against.
    #[serde(default)]
    pub base: Option<Synced>,
    /// The issue as read while both sides had changed; the conflict waits for the person.
    #[serde(default)]
    pub theirs: Option<Synced>,
    /// The issue is not there any more (or not visible). The local copy stays.
    #[serde(default)]
    pub gone: bool,
    /// The access to the board ended: hidden until it comes back or the person removes it.
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    pub id: String,
    /// Shown as `#number`; never reused.
    pub number: u64,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub acceptance: Vec<String>,
    #[serde(default)]
    pub questions: Vec<String>,
    #[serde(default)]
    pub excerpt: String,
    /// The name of the speaker who took the work in the meeting. It makes nobody the owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_owner: Option<String>,
    pub status: TicketStatus,
    pub workspace: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub repositories: Vec<TicketRepository>,
    #[serde(default)]
    pub meeting_id: Option<String>,
    #[serde(default)]
    pub meeting_title: String,
    /// Milliseconds since the Unix epoch.
    pub created_at: i64,
    pub updated_at: i64,
    /// Starts at 1 and grows with every change to the content or repositories.
    pub revision: u64,
    #[serde(default)]
    pub approval: Option<Approval>,
    /// The issue of a shared ticket; `None` for a draft that is only on this PC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteTicket>,
}

impl Ticket {
    /// The fields kept in step with GitHub, as they are here now.
    pub fn synced(&self) -> Synced {
        Synced {
            title: self.title.clone(),
            description: self.description.clone(),
            acceptance: self.acceptance.clone(),
            questions: self.questions.clone(),
            status: self.status,
        }
    }

    /// A shared ticket whose content or column differs from the last state in step.
    pub fn changed_here(&self) -> bool {
        self.remote.as_ref().is_some_and(|remote| remote.base.as_ref() != Some(&self.synced()))
    }

    pub fn is_shared(&self) -> bool {
        self.remote.is_some()
    }

    /// True only when the approval is for the current revision, so any change to
    /// the content or the repositories asks again.
    pub fn approved(&self) -> bool {
        self.approval
            .is_some_and(|approval| approval.revision == self.revision)
    }

    /// Whether `approve` would accept the ticket: a title and a repository to change.
    pub fn can_approve(&self) -> bool {
        !js_trim(&self.title).is_empty() && self.has_change_repository()
    }

    pub fn has_change_repository(&self) -> bool {
        self.repositories
            .iter()
            .any(|repository| repository.purpose == RepoPurpose::Change)
    }
}

/// What `add_shared` needs to make a ticket from an issue.
#[derive(Clone, Debug)]
pub struct NewShared {
    pub synced: Synced,
    pub workspace: String,
    pub project_id: Option<String>,
    pub repositories: Vec<TicketRepository>,
    pub remote: RemoteTicket,
}

/// The saved meeting a draft came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeetingRef {
    pub id: String,
    pub title: String,
}

/// What a person changed. `None` leaves a field alone; `project_id: Some(None)`
/// takes the ticket out of its project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TicketEdit {
    pub title: Option<String>,
    pub description: Option<String>,
    pub acceptance: Option<Vec<String>>,
    pub questions: Option<Vec<String>>,
    pub excerpt: Option<String>,
    pub project_id: Option<Option<String>>,
    pub repositories: Option<Vec<TicketRepository>>,
}

/// `text` trimmed and cut to at most `max` UTF-16 units, never inside a character.
pub fn clamp_text(text: &str, max: usize) -> String {
    let text = js_trim(text);
    let mut used = 0;
    let mut out = String::new();
    for c in text.chars() {
        used += c.len_utf16();
        if used > max {
            break;
        }
        out.push(c);
    }
    js_trim(&out).to_string()
}

/// Lines trimmed, blank ones dropped, each cut to `max_line` units, at most `max_lines`.
pub fn clamp_lines(lines: &[String], max_line: usize, max_lines: usize) -> Vec<String> {
    lines
        .iter()
        .map(|line| clamp_text(line, max_line))
        .filter(|line| !line.is_empty())
        .take(max_lines)
        .collect()
}

fn strict_lines(lines: &[String], label: &str, plural: &str) -> Result<Vec<String>, String> {
    let lines: Vec<&String> = lines
        .iter()
        .filter(|line| !js_trim(line).is_empty())
        .collect();
    if lines.len() > LINES_MAX {
        return Err(format!("{plural} can have at most {LINES_MAX} lines."));
    }
    lines
        .into_iter()
        .map(|line| bounded_text(Some(line), LINE_MAX, label, false))
        .collect()
}

/// Repository ids that are well formed, once each, at most [`REPOSITORIES_MAX`].
fn change_repositories(ids: &[String]) -> Vec<TicketRepository> {
    let mut seen = HashSet::new();
    ids.iter()
        .map(|id| js_trim(id))
        .filter(|id| is_id(id) && seen.insert(*id))
        .take(REPOSITORIES_MAX)
        .map(|id| TicketRepository {
            repository_id: id.to_string(),
            purpose: RepoPurpose::Change,
        })
        .collect()
}

/// A draft cut to the limits; `None` when it has no title.
fn normalize_draft(draft: &DraftTicket) -> Option<DraftTicket> {
    let title = clamp_text(&draft.title, TITLE_MAX);
    if title.is_empty() {
        return None;
    }
    Some(DraftTicket {
        title,
        description: clamp_text(&draft.description, DESCRIPTION_MAX),
        acceptance: clamp_lines(&draft.acceptance, LINE_MAX, LINES_MAX),
        questions: clamp_lines(&draft.questions, LINE_MAX, LINES_MAX),
        excerpt: clamp_text(&draft.excerpt, EXCERPT_MAX),
        repository_ids: change_repositories(&draft.repository_ids)
            .into_iter()
            .map(|repository| repository.repository_id)
            .collect(),
        owner: draft.owner.as_deref().and_then(super::meetings::speaker_name),
    })
}

fn check_repositories(repositories: &[TicketRepository]) -> Result<(), String> {
    if repositories.len() > REPOSITORIES_MAX {
        return Err(format!(
            "A ticket can have at most {REPOSITORIES_MAX} repositories."
        ));
    }
    let mut seen = HashSet::new();
    for repository in repositories {
        if !is_id(&repository.repository_id) {
            return Err("Invalid repository identifier.".into());
        }
        if !seen.insert(repository.repository_id.as_str()) {
            return Err("A repository can only be listed once on a ticket.".into());
        }
    }
    Ok(())
}

fn check_ids(ticket: &Ticket) -> Result<(), String> {
    if ticket.project_id.as_deref().is_some_and(|id| !is_id(id)) {
        return Err("Invalid project identifier.".into());
    }
    if ticket.meeting_id.as_deref().is_some_and(|id| !is_id(id)) {
        return Err("Invalid meeting identifier.".into());
    }
    Ok(())
}

/// Checks the text, id and repository rules of a ticket read from disk.
fn check_loaded(ticket: &Ticket) -> Result<(), String> {
    if ticket.number == 0 || ticket.revision == 0 {
        return Err("The ticket has no number or revision.".into());
    }
    bounded_text(Some(&ticket.title), TITLE_MAX, "Title", false)?;
    bounded_text(
        Some(&ticket.description),
        DESCRIPTION_MAX,
        "Description",
        true,
    )?;
    bounded_text(Some(&ticket.excerpt), EXCERPT_MAX, "Excerpt", true)?;
    strict_lines(&ticket.acceptance, "Acceptance line", "Acceptance criteria")?;
    strict_lines(&ticket.questions, "Question", "Questions")?;
    check_repositories(&ticket.repositories)?;
    check_ids(ticket)?;
    if let Some(remote) = &ticket.remote {
        let name = &remote.repository;
        if remote.number == 0 || super::projects::github_address(&format!("https://github.com/{name}")).as_deref() != Some(name.as_str()) {
            return Err("The ticket has an invalid GitHub issue.".into());
        }
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct Counter {
    next: u64,
}

/// The tickets of the data folder.
#[derive(Clone, Debug)]
pub struct TicketStore {
    dir: PathBuf,
    tickets: Vec<Ticket>,
    next_number: u64,
}

impl TicketStore {
    /// `dir` is the data folder; tickets live in its `tickets` folder.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            tickets: Vec::new(),
            next_number: 1,
        }
    }

    pub fn tickets_dir(&self) -> PathBuf {
        self.dir.join(TICKETS_DIR)
    }

    fn file(&self, id: &str) -> Result<PathBuf, String> {
        if !is_id(id) {
            return Err("Invalid ticket identifier.".into());
        }
        Ok(self.tickets_dir().join(format!("{id}.json")))
    }

    /// Reads every ticket file. A file that is corrupt, foreign, too large, or
    /// does not match its name is skipped and listed in the report; the others
    /// load. A missing folder is an empty store. Errs only when the folder itself
    /// cannot be read.
    pub fn load(&mut self) -> Result<LoadReport, String> {
        self.tickets.clear();
        self.next_number = 1;
        let dir = self.tickets_dir();
        if !dir.exists() {
            return Ok(LoadReport::default());
        }
        let mut names: Vec<String> = fs::read_dir(&dir)
            .map_err(|error| error.to_string())?
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.ends_with(".json"))
            .collect();
        names.sort();
        let mut report = LoadReport::default();
        let mut counter = 1;
        let mut loaded: Vec<Ticket> = Vec::new();
        for name in names {
            if name == COUNTER_FILE {
                counter = read_text_file(&dir.join(&name))
                    .ok()
                    .and_then(|text| serde_json::from_str::<Counter>(&text).ok())
                    .map_or(1, |counter| counter.next);
                continue;
            }
            let stem = name.trim_end_matches(".json");
            let result = if is_id(stem) {
                read_text_file(&dir.join(&name))
                    .and_then(|text| {
                        serde_json::from_str::<Ticket>(&text)
                            .map_err(|_| "It is not a ticket.".to_string())
                    })
                    .and_then(|ticket| {
                        if ticket.id != stem {
                            return Err("The ticket does not match its file name.".into());
                        }
                        check_loaded(&ticket)?;
                        Ok(ticket)
                    })
            } else {
                Err("It is not a ticket file.".into())
            };
            match result {
                Ok(ticket) => loaded.push(ticket),
                Err(reason) => report.skipped.push(SkippedFile { file: name, reason }),
            }
        }
        loaded
            .sort_by(|a, b| (a.number, a.created_at, &a.id).cmp(&(b.number, b.created_at, &b.id)));
        for ticket in loaded {
            if self
                .tickets
                .last()
                .is_some_and(|last| last.number == ticket.number)
            {
                report.skipped.push(SkippedFile {
                    file: format!("{}.json", ticket.id),
                    reason: format!("Number {} is used by another ticket.", ticket.number),
                });
            } else {
                self.tickets.push(ticket);
            }
        }
        report.loaded = self.tickets.len();
        // Numbers are never reused, even when the highest ticket was deleted.
        self.next_number = counter.max(self.tickets.last().map_or(1, |last| last.number + 1));
        Ok(report)
    }

    /// All tickets, by number.
    pub fn list(&self) -> Vec<Ticket> {
        self.tickets.clone()
    }

    pub fn get(&self, id: &str) -> Result<Ticket, String> {
        self.index(id).map(|index| self.tickets[index].clone())
    }

    fn index(&self, id: &str) -> Result<usize, String> {
        if !is_id(id) {
            return Err("Invalid ticket identifier.".into());
        }
        self.tickets
            .iter()
            .position(|ticket| ticket.id == id)
            .ok_or_else(|| "Ticket not found.".to_string())
    }

    /// Turns drafts into TODO tickets of `meeting`, numbered one after another.
    /// Drafts are cut to the limits and one without a title is dropped. A meeting
    /// can have at most 30 tickets. All or none are written: when a write fails the
    /// ones already written are removed.
    pub fn add_drafts(
        &mut self,
        meeting: &MeetingRef,
        project: Option<&str>,
        drafts: &[DraftTicket],
    ) -> Result<Vec<Ticket>, String> {
        self.add_drafts_in(meeting, project, PERSONAL_WORKSPACE, drafts)
    }

    /// [`add_drafts`](Self::add_drafts) for a ticket of `workspace` (`personal` or the
    /// id of a workspace; the caller checks that it exists).
    pub fn add_drafts_in(
        &mut self,
        meeting: &MeetingRef,
        project: Option<&str>,
        workspace: &str,
        drafts: &[DraftTicket],
    ) -> Result<Vec<Ticket>, String> {
        if workspace != PERSONAL_WORKSPACE && !is_id(workspace) {
            return Err("The workspace is not valid.".into());
        }
        if !is_id(&meeting.id) {
            return Err("Invalid meeting identifier.".into());
        }
        if project.is_some_and(|id| !is_id(id)) {
            return Err("Invalid project identifier.".into());
        }
        let drafts: Vec<DraftTicket> = drafts.iter().filter_map(normalize_draft).collect();
        if drafts.is_empty() {
            return Ok(Vec::new());
        }
        let existing = self
            .tickets
            .iter()
            .filter(|ticket| ticket.meeting_id.as_deref() == Some(meeting.id.as_str()))
            .count();
        if existing + drafts.len() > DRAFTS_PER_MEETING_MAX {
            return Err(format!(
                "A meeting can have at most {DRAFTS_PER_MEETING_MAX} draft tickets."
            ));
        }
        self.insert_drafts(Some(meeting), project, workspace, drafts,None)
    }

    pub fn add_proposals(&mut self,meeting:&MeetingRef,project:Option<&str>,owner:&str,drafts:&[DraftTicket],reserved:&[String])->Result<Vec<Ticket>,String>{
        if drafts.len()!=reserved.len() || !is_id(&meeting.id) || project.is_some_and(|id|!is_id(id)) || owner!=PERSONAL_WORKSPACE && !is_id(owner){
            return Err("Review the meeting and ticket destination.".into())
        }
        let mut seen=HashSet::new();
        let mut pending=vec![];let mut ids=vec![];let mut linked=vec![];
        for (draft,id) in drafts.iter().zip(reserved){
            if !is_id(id){return Err("Invalid ticket link.".into())}
            if !seen.insert(id){continue}
            if let Some(t)=self.tickets.iter().find(|t|t.id==*id){
                if t.meeting_id.as_deref()!=Some(&meeting.id)||t.workspace!=owner||t.project_id.as_deref()!=project{
                    return Err("The original ticket moved. Review its destination.".into())
                }
                linked.push(t.clone());
            }else{
                if self.file(id)?.try_exists().map_err(|e|e.to_string())?{return Err("Reload the board to reconcile this ticket.".into())}
                pending.push(normalize_draft(draft).ok_or("A draft needs a title.")?);
                ids.push(id.clone());
            }
        }
        if self.tickets.iter().filter(|t|t.meeting_id.as_deref()==Some(&meeting.id)).count()+pending.len()>DRAFTS_PER_MEETING_MAX{
            return Err("Too many drafts from this meeting.".into())
        }
        if !pending.is_empty(){linked.extend(self.insert_drafts(Some(meeting),project,owner,pending,Some(&ids))?)}
        Ok(linked)

    }

    /// A local To do card. No meeting, issue, or approval is implied.
    pub fn add_manual(
        &mut self,
        workspace: &str,
        project: &str,
        title: &str,
        description: &str,
        repository: Option<&str>,
    ) -> Result<Ticket, String> {
        if workspace != PERSONAL_WORKSPACE && !is_id(workspace) {
            return Err("The workspace is not valid.".into());
        }
        if !is_id(project) || repository.is_some_and(|id| !is_id(id)) {
            return Err("Invalid project or repository identifier.".into());
        }
        let draft = DraftTicket {
            title: bounded_text(Some(title), TITLE_MAX, "Title", false)?,
            description: bounded_text(Some(description), DESCRIPTION_MAX, "Description", true)?,
            repository_ids: repository.map(String::from).into_iter().collect(),
            ..Default::default()
        };
        self.insert_drafts(None, Some(project), workspace, vec![draft],None)?
            .pop()
            .ok_or_else(|| "Could not create the ticket.".into())
    }

    fn insert_drafts(
        &mut self,
        meeting: Option<&MeetingRef>,
        project: Option<&str>,
        workspace: &str,
        drafts: Vec<DraftTicket>,
        reserved:Option<&[String]>,
    ) -> Result<Vec<Ticket>, String> {
        let now = now_ms();
        let meeting_title = meeting.map(|m| clamp_text(&m.title, TITLE_MAX));
        let mut number = self.next_number;
        let tickets: Vec<Ticket> = drafts
            .into_iter()
            .enumerate().map(|(index,draft)| {
                number += 1;
                Ticket {
                    id: reserved.map_or_else(new_id,|ids|ids[index].clone()),
                    number: number - 1,
                    title: draft.title,
                    description: draft.description,
                    acceptance: draft.acceptance,
                    questions: draft.questions,
                    excerpt: draft.excerpt,
                    suggested_owner: draft.owner,
                    status: TicketStatus::Todo,
                    workspace: workspace.to_string(),
                    project_id: project.map(str::to_string),
                    repositories: change_repositories(&draft.repository_ids),
                    meeting_id: meeting.map(|m| m.id.clone()),
                    meeting_title: meeting_title.clone().unwrap_or_default(),
                    created_at: now,
                    updated_at: now,
                    revision: 1,
                    approval: None,
                    remote: None,
                }
            })
            .collect();
        // The counter goes first: a crash can leave a gap, never a reused number.
        write_private_json(
            &self.tickets_dir().join(COUNTER_FILE),
            &Counter { next: number },
        )?;
        self.next_number = number;
        let mut written: Vec<PathBuf> = Vec::new();
        for ticket in &tickets {
            let result = self
                .file(&ticket.id)
                .and_then(|file| write_private_json(&file, ticket).map(|()| file));
            match result {
                Ok(file) => written.push(file),
                Err(error) => {
                    for file in written {
                        let _ = fs::remove_file(file);
                    }
                    return Err(error);
                }
            }
        }
        self.tickets.extend(tickets.iter().cloned());
        Ok(tickets)
    }

    /// Applies an edit. A change to the title, description, acceptance criteria,
    /// questions, excerpt, project or repositories makes a new revision, which loses
    /// the approval; an edit that changes nothing does not. Text over a limit is
    /// refused, not cut.
    pub fn edit(&mut self, id: &str, edit: TicketEdit) -> Result<Ticket, String> {
        let index = self.index(id)?;
        let mut ticket = self.tickets[index].clone();
        if let Some(title) = &edit.title {
            ticket.title = bounded_text(Some(title), TITLE_MAX, "Title", false)?;
        }
        if let Some(description) = &edit.description {
            ticket.description =
                bounded_text(Some(description), DESCRIPTION_MAX, "Description", true)?;
        }
        if let Some(excerpt) = &edit.excerpt {
            ticket.excerpt = bounded_text(Some(excerpt), EXCERPT_MAX, "Excerpt", true)?;
        }
        if let Some(lines) = &edit.acceptance {
            ticket.acceptance = strict_lines(lines, "Acceptance line", "Acceptance criteria")?;
        }
        if let Some(lines) = &edit.questions {
            ticket.questions = strict_lines(lines, "Question", "Questions")?;
        }
        if let Some(project_id) = edit.project_id {
            ticket.project_id = project_id
                .map(|id| js_trim(&id).to_string())
                .filter(|id| !id.is_empty());
        }
        if let Some(repositories) = edit.repositories {
            ticket.repositories = repositories;
        }
        check_repositories(&ticket.repositories)?;
        check_ids(&ticket)?;
        let old = &self.tickets[index];
        let changed = (
            &old.title,
            &old.description,
            &old.excerpt,
            &old.acceptance,
            &old.questions,
            &old.project_id,
            &old.repositories,
        ) != (
            &ticket.title,
            &ticket.description,
            &ticket.excerpt,
            &ticket.acceptance,
            &ticket.questions,
            &ticket.project_id,
            &ticket.repositories,
        );
        if !changed {
            return Ok(ticket);
        }
        ticket.revision += 1;
        ticket.updated_at = now_ms();
        self.store(index, ticket)
    }

    /// Approves the current revision. Needs a title and at least one repository to
    /// change.
    pub fn approve(&mut self, id: &str) -> Result<Ticket, String> {
        let index = self.index(id)?;
        let mut ticket = self.tickets[index].clone();
        if js_trim(&ticket.title).is_empty() {
            return Err("Give the ticket a title before approving it.".into());
        }
        if !ticket.has_change_repository() {
            return Err(
                "Choose at least one repository to change before approving the ticket.".into(),
            );
        }
        if ticket.approved() {
            return Ok(ticket);
        }
        let now = now_ms();
        ticket.approval = Some(Approval {
            at: now,
            revision: ticket.revision,
        });
        ticket.updated_at = now;
        self.store(index, ticket)
    }

    /// Moves a ticket to another column. Leaving TODO needs an approval of the
    /// current revision; going back to TODO is always allowed.
    pub fn move_to(&mut self, id: &str, status: TicketStatus) -> Result<Ticket, String> {
        let index = self.index(id)?;
        let mut ticket = self.tickets[index].clone();
        if ticket.status == status {
            return Ok(ticket);
        }
        if ticket.status == TicketStatus::Todo && !ticket.approved() {
            return Err("Approve the ticket before moving it out of TODO.".into());
        }
        ticket.status = status;
        ticket.updated_at = now_ms();
        self.store(index, ticket)
    }

    /// Deletes a ticket; its number is not used again. Deleting one that is gone
    /// succeeds.
    pub fn delete(&mut self, id: &str) -> Result<(), String> {
        let file = self.file(id)?;
        let Ok(index) = self.index(id) else {
            return Ok(());
        };
        match fs::remove_file(file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(error.to_string());
            }
            _ => {}
        }
        self.tickets.remove(index);
        Ok(())
    }

    // ---- shared tickets (see `sharing`) ----

    /// Ties a draft to the issue made for it. The content did not change, so neither does the
    /// revision or the approval.
    pub fn link(&mut self, id: &str, repository: &str, number: u64, updated_at: &str, owner: Option<String>) -> Result<Ticket, String> {
        let index = self.index(id)?;
        let mut ticket = self.tickets[index].clone();
        ticket.remote = Some(RemoteTicket {
            repository: repository.to_string(),
            number,
            updated_at: updated_at.to_string(),
            synced_revision: ticket.revision,
            owner,
            base: Some(ticket.synced()),
            theirs: None,
            gone: false,
            hidden: false,
        });
        self.store(index, ticket)
    }

    /// Changes only the link of a shared ticket (what was read about its issue); the content
    /// and the approval stay.
    pub fn update_remote(&mut self, id: &str, change: impl FnOnce(&mut RemoteTicket)) -> Result<Ticket, String> {
        let index = self.index(id)?;
        let mut ticket = self.tickets[index].clone();
        let Some(remote) = ticket.remote.as_mut() else {
            return Err("This ticket is only on this PC.".into());
        };
        let before = remote.clone();
        change(remote);
        if *remote == before {
            return Ok(ticket);
        }
        self.store(index, ticket)
    }

    /// Takes what GitHub has: the content and column of `synced`. This is a new revision, so
    /// the approval is lost and the person who runs the code approves again.
    pub fn apply_remote(&mut self, id: &str, synced: &Synced, updated_at: &str, owner: Option<String>) -> Result<Ticket, String> {
        let index = self.index(id)?;
        let mut ticket = self.tickets[index].clone();
        let Some(mut remote) = ticket.remote.take() else {
            return Err("This ticket is only on this PC.".into());
        };
        ticket.title = synced.title.clone();
        ticket.description = synced.description.clone();
        ticket.acceptance = synced.acceptance.clone();
        ticket.questions = synced.questions.clone();
        ticket.status = synced.status;
        check_loaded(&ticket)?;
        ticket.revision += 1;
        ticket.updated_at = now_ms();
        remote.base = Some(synced.clone());
        remote.theirs = None;
        remote.synced_revision = ticket.revision;
        remote.updated_at = updated_at.to_string();
        remote.owner = owner;
        remote.gone = false;
        remote.hidden = false;
        ticket.remote = Some(remote);
        self.store(index, ticket)
    }

    /// After the person's own move was written to GitHub: the column and the owner as GitHub
    /// now has them. Not a new revision; the approval stays.
    pub fn after_move(&mut self, id: &str, status: TicketStatus, updated_at: &str, owner: Option<String>) -> Result<Ticket, String> {
        let index = self.index(id)?;
        let mut ticket = self.tickets[index].clone();
        let Some(remote) = ticket.remote.as_mut() else {
            return Err("This ticket is only on this PC.".into());
        };
        ticket.status = status;
        if let Some(base) = remote.base.as_mut() {
            base.status = status;
        }
        remote.updated_at = updated_at.to_string();
        remote.owner = owner;
        remote.gone = false;
        ticket.updated_at = now_ms();
        self.store(index, ticket)
    }

    /// After the person's own save was written to GitHub: what is here is now what is there.
    pub fn after_save(&mut self, id: &str, updated_at: &str, owner: Option<String>) -> Result<Ticket, String> {
        let index = self.index(id)?;
        let mut ticket = self.tickets[index].clone();
        let synced = ticket.synced();
        let revision = ticket.revision;
        let Some(remote) = ticket.remote.as_mut() else {
            return Err("This ticket is only on this PC.".into());
        };
        remote.base = Some(synced);
        remote.theirs = None;
        remote.synced_revision = revision;
        remote.updated_at = updated_at.to_string();
        remote.owner = owner;
        remote.gone = false;
        self.store(index, ticket)
    }

    /// Takes the ticket off GitHub on this PC only. The issue stays where it is.
    pub fn unlink(&mut self, id: &str) -> Result<Ticket, String> {
        let index = self.index(id)?;
        let mut ticket = self.tickets[index].clone();
        if ticket.remote.take().is_none() {
            return Ok(ticket);
        }
        self.store(index, ticket)
    }

    /// A new shared ticket for an issue that someone else made, numbered here. Its approval is
    /// empty: whoever runs the code approves it on their own PC.
    pub fn add_shared(&mut self, shared: NewShared) -> Result<Ticket, String> {
        if shared.workspace != PERSONAL_WORKSPACE && !is_id(&shared.workspace) {
            return Err("The workspace is not valid.".into());
        }
        let now = now_ms();
        let number = self.next_number;
        let mut remote = shared.remote;
        remote.base = Some(shared.synced.clone());
        remote.synced_revision = 1;
        let ticket = Ticket {
            id: new_id(),
            number,
            title: shared.synced.title,
            description: shared.synced.description,
            acceptance: shared.synced.acceptance,
            questions: shared.synced.questions,
            excerpt: String::new(),
            suggested_owner: None,
            status: shared.synced.status,
            workspace: shared.workspace,
            project_id: shared.project_id,
            repositories: shared.repositories,
            meeting_id: None,
            meeting_title: String::new(),
            created_at: now,
            updated_at: now,
            revision: 1,
            approval: None,
            remote: Some(remote),
        };
        check_loaded(&ticket)?;
        write_private_json(&self.tickets_dir().join(COUNTER_FILE), &Counter { next: number + 1 })?;
        self.next_number = number + 1;
        self.store_new(ticket)
    }

    fn store_new(&mut self, ticket: Ticket) -> Result<Ticket, String> {
        write_private_json(&self.file(&ticket.id)?, &ticket)?;
        self.tickets.push(ticket.clone());
        Ok(ticket)
    }

    /// Writes `ticket`, and only then replaces the one at `index`.
    fn store(&mut self, index: usize, ticket: Ticket) -> Result<Ticket, String> {
        write_private_json(&self.file(&ticket.id)?, &ticket)?;
        self.tickets[index] = ticket.clone();
        Ok(ticket)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::js_len;

    fn meeting() -> MeetingRef {
        MeetingRef {
            id: new_id(),
            title: "Planning".into(),
        }
    }

    fn draft(title: &str, repositories: &[&str]) -> DraftTicket {
        DraftTicket {
            title: title.into(),
            description: "Do it".into(),
            acceptance: vec!["Works".into()],
            questions: vec!["When?".into()],
            excerpt: "We said so".into(),
            repository_ids: repositories.iter().map(|id| id.to_string()).collect(), owner: None
        }
    }

    struct Fixture {
        dir: tempfile::TempDir,
        store: TicketStore,
        repo: String,
        other: String,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let store = TicketStore::new(dir.path());
        Fixture {
            dir,
            store,
            repo: new_id(),
            other: new_id(),
        }
    }

    #[test]
    fn manual_tickets_keep_the_project_and_have_no_meeting_or_approval() {
        let mut f = fixture();
        let workspace = new_id();
        let project = new_id();
        for title in ["   ", &"x".repeat(TITLE_MAX + 1)] {
            assert!(f.store.add_manual(&workspace, &project, title, "", None).is_err());
        }
        let t = f.store.add_manual(&workspace, &project, "  Fix tabs  ", "Keep focus", Some(&f.repo)).unwrap();
        assert_eq!((t.title.as_str(), t.description.as_str()), ("Fix tabs", "Keep focus"));
        assert_eq!(t.status, TicketStatus::Todo);
        assert_eq!(t.workspace, workspace);
        assert_eq!(t.project_id.as_deref(), Some(project.as_str()));
        assert_eq!(t.repositories, change_repositories(&[f.repo.clone()]));
        assert!(t.meeting_id.is_none() && t.meeting_title.is_empty() && !t.approved() && !t.is_shared());
        let mut reopened = TicketStore::new(f.dir.path());
        reopened.load().unwrap();
        assert_eq!(reopened.get(&t.id).unwrap(), t);
        let other = reopened.add_manual(&workspace, &project, "Track only", "", None).unwrap();
        assert!(other.repositories.is_empty() && other.number > t.number);
    }

    impl Fixture {
        fn add(&mut self, title: &str) -> Ticket {
            let repo = self.repo.clone();
            self.store
                .add_drafts(&meeting(), None, &[draft(title, &[&repo])])
                .unwrap()
                .remove(0)
        }

        fn reload(&self) -> (TicketStore, LoadReport) {
            let mut store = TicketStore::new(self.dir.path());
            let report = store.load().unwrap();
            (store, report)
        }
    }

    #[test]
    fn labels_and_names() {
        let labels: Vec<_> = TicketStatus::ALL
            .iter()
            .map(|status| status.label())
            .collect();
        assert_eq!(labels, ["TODO", "IN PROGRESS", "REVIEW", "DONE"]);
        assert_eq!(
            serde_json::to_value(TicketStatus::InProgress).unwrap(),
            "inProgress"
        );
        assert_eq!(
            serde_json::to_value(RepoPurpose::Reference).unwrap(),
            "reference"
        );
    }

    #[test]
    fn drafts_become_numbered_todo_tickets_with_change_repositories() {
        let mut f = fixture();
        let (repo, other) = (f.repo.clone(), f.other.clone());
        let project = new_id();
        let m = meeting();
        let tickets = f
            .store
            .add_drafts(
                &m,
                Some(&project),
                &[
                    draft("  First  ", &[&repo, &repo, "not-an-id", &other]),
                    draft("Second", &[]),
                    draft("   ", &[&repo]),
                ],
            )
            .unwrap();
        assert_eq!(tickets.len(), 2, "a draft without a title is dropped");
        assert_eq!(tickets.iter().map(|t| t.number).collect::<Vec<_>>(), [1, 2]);
        let first = &tickets[0];
        assert_eq!(first.title, "First");
        assert_eq!(first.status, TicketStatus::Todo);
        assert_eq!(first.workspace, "personal");
        assert_eq!(first.project_id.as_deref(), Some(project.as_str()));
        assert_eq!(first.meeting_id.as_deref(), Some(m.id.as_str()));
        assert_eq!(first.meeting_title, "Planning");
        assert_eq!(first.revision, 1);
        assert!(first.approval.is_none() && !first.approved());
        assert_eq!(
            first.repositories,
            [
                TicketRepository {
                    repository_id: repo,
                    purpose: RepoPurpose::Change
                },
                TicketRepository {
                    repository_id: other,
                    purpose: RepoPurpose::Change
                },
            ]
        );
        assert!(tickets[1].repositories.is_empty());
        assert_eq!(f.store.list(), tickets);
        // Everything is on disk, one file each, and reloads the same.
        let (again, report) = f.reload();
        assert_eq!(
            report,
            LoadReport {
                loaded: 2,
                skipped: vec![]
            }
        );
        assert_eq!(again.list(), tickets);
        assert_eq!(f.store.get(&first.id).unwrap(), *first);
    }

    #[test]
    fn drafts_are_cut_to_the_limits() {
        let mut f = fixture();
        let long = DraftTicket {
            title: "t".repeat(TITLE_MAX + 50),
            description: "d".repeat(DESCRIPTION_MAX + 1),
            acceptance: (0..40)
                .map(|i| format!("{i} {}", "a".repeat(600)))
                .chain([" ".into()])
                .collect(),
            questions: vec!["q".repeat(501), "".into(), "short".into()],
            excerpt: "😀".repeat(EXCERPT_MAX),
            repository_ids: (0..30).map(|_| new_id()).collect(),
            owner: Some(format!("Pri:ya\n{}", "x".repeat(200))),
        };
        let ticket = f
            .store
            .add_drafts(&meeting(), None, &[long])
            .unwrap()
            .remove(0);
        let owner = ticket.suggested_owner.as_deref().unwrap();
        assert!(owner.starts_with("Pri ya x") && owner.chars().count() == 80, "{owner}");
        assert_eq!(js_len(&ticket.title), TITLE_MAX);
        assert_eq!(js_len(&ticket.description), DESCRIPTION_MAX);
        assert_eq!(ticket.acceptance.len(), LINES_MAX);
        assert!(
            ticket
                .acceptance
                .iter()
                .all(|line| js_len(line) <= LINE_MAX)
        );
        assert_eq!(ticket.questions.len(), 2);
        assert_eq!(js_len(&ticket.questions[0]), LINE_MAX);
        assert_eq!(js_len(&ticket.excerpt), EXCERPT_MAX);
        assert_eq!(ticket.excerpt.chars().count(), EXCERPT_MAX / 2);
        assert_eq!(ticket.repositories.len(), REPOSITORIES_MAX);
        // A cut never splits a character.
        assert_eq!(clamp_text("a😀", 2), "a");
        assert_eq!(clamp_text("  a😀 ", 3), "a😀");
    }

    #[test]
    fn a_meeting_has_at_most_30_drafts() {
        let mut f = fixture();
        let m = meeting();
        let many: Vec<DraftTicket> = (0..DRAFTS_PER_MEETING_MAX)
            .map(|i| draft(&format!("T{i}"), &[]))
            .collect();
        f.store.add_drafts(&m, None, &many).unwrap();
        let error = f
            .store
            .add_drafts(&m, None, &[draft("One more", &[])])
            .unwrap_err();
        assert_eq!(error, "A meeting can have at most 30 draft tickets.");
        assert_eq!(f.store.list().len(), 30);
        // Another meeting is not affected, and 31 at once are refused too.
        f.store
            .add_drafts(&meeting(), None, &[draft("Other", &[])])
            .unwrap();
        let thirty_one: Vec<DraftTicket> = (0..=DRAFTS_PER_MEETING_MAX)
            .map(|i| draft(&format!("T{i}"), &[]))
            .collect();
        assert!(f.store.add_drafts(&meeting(), None, &thirty_one).is_err());
        assert_eq!(f.store.list().len(), 31);
        // An empty list is fine and writes nothing.
        assert!(
            f.store
                .add_drafts(&meeting(), None, &[])
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn bad_ids_are_refused_before_anything_is_written() {
        let mut f = fixture();
        let bad = MeetingRef {
            id: "../x".into(),
            title: "x".into(),
        };
        assert_eq!(
            f.store
                .add_drafts(&bad, None, &[draft("a", &[])])
                .unwrap_err(),
            "Invalid meeting identifier."
        );
        assert_eq!(
            f.store
                .add_drafts(&meeting(), Some("..\\p"), &[draft("a", &[])])
                .unwrap_err(),
            "Invalid project identifier."
        );
        for id in [
            "../x",
            "..\\x",
            "",
            "ABCDEFAB-ABCD-ABCD-ABCD-ABCDEFABCDEF",
            "a/b",
        ] {
            assert_eq!(
                f.store.get(id).unwrap_err(),
                "Invalid ticket identifier.",
                "{id}"
            );
            assert!(f.store.edit(id, TicketEdit::default()).is_err());
            assert!(f.store.approve(id).is_err());
            assert!(f.store.move_to(id, TicketStatus::Done).is_err());
            assert!(f.store.delete(id).is_err());
        }
        assert!(!f.store.tickets_dir().exists());
        assert_eq!(f.store.get(&new_id()).unwrap_err(), "Ticket not found.");
        assert!(f.store.delete(&new_id()).is_ok());
    }

    #[test]
    fn numbers_are_never_reused_after_deleting() {
        let mut f = fixture();
        let a = f.add("A");
        let b = f.add("B");
        let c = f.add("C");
        assert_eq!([a.number, b.number, c.number], [1, 2, 3]);
        f.store.delete(&c.id).unwrap();
        assert_eq!(
            f.add("D").number,
            4,
            "the deleted 3 is not handed out again"
        );
        // Delete the highest ticket, then restart: its number stays used.
        let (mut again, _) = f.reload();
        let last = again.list().last().unwrap().id.clone();
        again.delete(&last).unwrap();
        let (mut restarted, report) = f.reload();
        assert_eq!(report.loaded, 2);
        let repo = f.repo.clone();
        let next = restarted
            .add_drafts(&meeting(), None, &[draft("E", &[&repo])])
            .unwrap();
        assert_eq!(next[0].number, 5);
        // Delete is idempotent and removes the file.
        f.store.delete(&a.id).unwrap();
        f.store.delete(&a.id).unwrap();
        assert!(
            !f.store
                .tickets_dir()
                .join(format!("{}.json", a.id))
                .exists()
        );
    }

    #[test]
    fn a_lost_counter_falls_back_to_the_highest_number() {
        let mut f = fixture();
        f.add("A");
        f.add("B");
        fs::write(f.store.tickets_dir().join(COUNTER_FILE), "garbage").unwrap();
        let (mut store, report) = f.reload();
        assert!(report.skipped.is_empty(), "the counter is not a ticket");
        let repo = f.repo.clone();
        assert_eq!(
            store
                .add_drafts(&meeting(), None, &[draft("C", &[&repo])])
                .unwrap()[0]
                .number,
            3
        );
    }

    #[test]
    fn approval_needs_a_title_and_a_change_repository() {
        let mut f = fixture();
        let no_repo = f
            .store
            .add_drafts(&meeting(), None, &[draft("No repo", &[])])
            .unwrap()
            .remove(0);
        assert_eq!(
            f.store.approve(&no_repo.id).unwrap_err(),
            "Choose at least one repository to change before approving the ticket."
        );
        // A reference repository alone is not enough.
        let reference = TicketRepository {
            repository_id: f.repo.clone(),
            purpose: RepoPurpose::Reference,
        };
        f.store
            .edit(
                &no_repo.id,
                TicketEdit {
                    repositories: Some(vec![reference.clone()]),
                    ..TicketEdit::default()
                },
            )
            .unwrap();
        assert!(f.store.approve(&no_repo.id).is_err());
        let change = TicketRepository {
            repository_id: f.repo.clone(),
            purpose: RepoPurpose::Change,
        };
        f.store
            .edit(
                &no_repo.id,
                TicketEdit {
                    repositories: Some(vec![reference, change]),
                    ..TicketEdit::default()
                },
            )
            .unwrap_err();
        let both = vec![
            TicketRepository {
                repository_id: f.repo.clone(),
                purpose: RepoPurpose::Reference,
            },
            TicketRepository {
                repository_id: f.other.clone(),
                purpose: RepoPurpose::Change,
            },
        ];
        f.store
            .edit(
                &no_repo.id,
                TicketEdit {
                    repositories: Some(both),
                    ..TicketEdit::default()
                },
            )
            .unwrap();
        let approved = f.store.approve(&no_repo.id).unwrap();
        assert!(approved.approved());
        assert_eq!(approved.approval.unwrap().revision, approved.revision);
        // Approving again keeps the first approval.
        assert_eq!(
            f.store.approve(&no_repo.id).unwrap().approval,
            approved.approval
        );
        // It is on disk.
        assert!(f.reload().0.get(&no_repo.id).unwrap().approved());
    }

    #[test]
    fn any_change_loses_the_approval_and_it_can_be_given_again() {
        let mut f = fixture();
        let other = f.other.clone();
        let edits: Vec<(&str, TicketEdit)> = vec![
            (
                "title",
                TicketEdit {
                    title: Some("New title".into()),
                    ..TicketEdit::default()
                },
            ),
            (
                "description",
                TicketEdit {
                    description: Some("New".into()),
                    ..TicketEdit::default()
                },
            ),
            (
                "acceptance",
                TicketEdit {
                    acceptance: Some(vec!["New".into()]),
                    ..TicketEdit::default()
                },
            ),
            (
                "questions",
                TicketEdit {
                    questions: Some(vec![]),
                    ..TicketEdit::default()
                },
            ),
            (
                "excerpt",
                TicketEdit {
                    excerpt: Some("New".into()),
                    ..TicketEdit::default()
                },
            ),
            (
                "project",
                TicketEdit {
                    project_id: Some(Some(new_id())),
                    ..TicketEdit::default()
                },
            ),
            (
                "repositories",
                TicketEdit {
                    repositories: Some(vec![TicketRepository {
                        repository_id: other,
                        purpose: RepoPurpose::Change,
                    }]),
                    ..TicketEdit::default()
                },
            ),
        ];
        for (what, edit) in edits {
            let ticket = f.add("T");
            let approved = f.store.approve(&ticket.id).unwrap();
            assert!(approved.approved(), "{what}");
            let edited = f.store.edit(&ticket.id, edit).unwrap();
            assert_eq!(edited.revision, approved.revision + 1, "{what}");
            assert!(
                !edited.approved(),
                "{what}: the approval is for an older revision"
            );
            assert!(edited.approval.is_some());
            assert!(!f.reload().0.get(&ticket.id).unwrap().approved(), "{what}");
            let again = f.store.approve(&ticket.id).unwrap();
            assert!(again.approved(), "{what}");
            assert_eq!(again.approval.unwrap().revision, edited.revision);
        }
    }

    #[test]
    fn an_edit_that_changes_nothing_keeps_the_approval() {
        let mut f = fixture();
        let ticket = f.add("Same");
        let approved = f.store.approve(&ticket.id).unwrap();
        for edit in [
            TicketEdit::default(),
            TicketEdit {
                title: Some("  Same ".into()),
                ..TicketEdit::default()
            },
            TicketEdit {
                acceptance: Some(vec!["Works".into(), "  ".into()]),
                ..TicketEdit::default()
            },
            TicketEdit {
                repositories: Some(ticket.repositories.clone()),
                ..TicketEdit::default()
            },
            TicketEdit {
                project_id: Some(None),
                ..TicketEdit::default()
            },
        ] {
            let edited = f.store.edit(&ticket.id, edit).unwrap();
            assert_eq!(edited.revision, approved.revision);
            assert!(edited.approved());
        }
        // Moving columns is not a content change either.
        let moved = f
            .store
            .move_to(&ticket.id, TicketStatus::InProgress)
            .unwrap();
        assert!(moved.approved());
        assert_eq!(moved.revision, approved.revision);
    }

    #[test]
    fn leaving_todo_needs_a_current_approval_and_going_back_is_free() {
        let mut f = fixture();
        let ticket = f.add("Move me");
        for target in [
            TicketStatus::InProgress,
            TicketStatus::Review,
            TicketStatus::Done,
        ] {
            assert_eq!(
                f.store.move_to(&ticket.id, target).unwrap_err(),
                "Approve the ticket before moving it out of TODO."
            );
        }
        assert_eq!(
            f.store
                .move_to(&ticket.id, TicketStatus::Todo)
                .unwrap()
                .status,
            TicketStatus::Todo
        );
        f.store.approve(&ticket.id).unwrap();
        assert_eq!(
            f.store
                .move_to(&ticket.id, TicketStatus::InProgress)
                .unwrap()
                .status,
            TicketStatus::InProgress
        );
        assert_eq!(
            f.store
                .move_to(&ticket.id, TicketStatus::Review)
                .unwrap()
                .status,
            TicketStatus::Review
        );
        assert_eq!(
            f.store
                .move_to(&ticket.id, TicketStatus::Done)
                .unwrap()
                .status,
            TicketStatus::Done
        );
        assert_eq!(
            f.store
                .move_to(&ticket.id, TicketStatus::InProgress)
                .unwrap()
                .status,
            TicketStatus::InProgress
        );
        // Back to TODO is allowed, and leaving again asks for an approval of the
        // revision that is current by then.
        f.store.move_to(&ticket.id, TicketStatus::Todo).unwrap();
        f.store
            .edit(
                &ticket.id,
                TicketEdit {
                    title: Some("Changed".into()),
                    ..TicketEdit::default()
                },
            )
            .unwrap();
        assert!(
            f.store
                .move_to(&ticket.id, TicketStatus::InProgress)
                .is_err()
        );
        f.store.approve(&ticket.id).unwrap();
        assert!(
            f.store
                .move_to(&ticket.id, TicketStatus::InProgress)
                .is_ok()
        );
        // The status is kept on disk.
        assert_eq!(
            f.reload().0.get(&ticket.id).unwrap().status,
            TicketStatus::InProgress
        );
        // Moving to the column it is in changes nothing.
        let before = f.store.get(&ticket.id).unwrap();
        assert_eq!(
            f.store
                .move_to(&ticket.id, TicketStatus::InProgress)
                .unwrap(),
            before
        );
    }

    #[test]
    fn an_edit_after_approval_blocks_leaving_todo() {
        let mut f = fixture();
        let ticket = f.add("Gate");
        f.store.approve(&ticket.id).unwrap();
        f.store
            .edit(
                &ticket.id,
                TicketEdit {
                    description: Some("Different".into()),
                    ..TicketEdit::default()
                },
            )
            .unwrap();
        assert!(
            f.store
                .move_to(&ticket.id, TicketStatus::InProgress)
                .is_err()
        );
    }

    #[test]
    fn edits_are_checked_against_the_limits_and_change_nothing_when_refused() {
        let mut f = fixture();
        let ticket = f.add("Limits");
        let edit = |edit: TicketEdit| f.store.clone().edit(&ticket.id, edit);
        assert_eq!(
            edit(TicketEdit {
                title: Some("  ".into()),
                ..TicketEdit::default()
            })
            .unwrap_err(),
            "Title must contain between 1 and 200 characters."
        );
        assert!(
            edit(TicketEdit {
                title: Some("t".repeat(201)),
                ..TicketEdit::default()
            })
            .is_err()
        );
        assert!(
            edit(TicketEdit {
                title: Some("t".repeat(200)),
                ..TicketEdit::default()
            })
            .is_ok()
        );
        assert!(
            edit(TicketEdit {
                title: Some("😀".repeat(101)),
                ..TicketEdit::default()
            })
            .is_err()
        );
        assert!(
            edit(TicketEdit {
                title: Some("😀".repeat(100)),
                ..TicketEdit::default()
            })
            .is_ok()
        );
        assert_eq!(
            edit(TicketEdit {
                description: Some("d".repeat(20_001)),
                ..TicketEdit::default()
            })
            .unwrap_err(),
            "Description must contain at most 20000 characters."
        );
        assert!(
            edit(TicketEdit {
                description: Some("d".repeat(20_000)),
                ..TicketEdit::default()
            })
            .is_ok()
        );
        assert!(
            edit(TicketEdit {
                excerpt: Some("e".repeat(4_001)),
                ..TicketEdit::default()
            })
            .is_err()
        );
        assert!(
            edit(TicketEdit {
                excerpt: Some("e".repeat(4_000)),
                ..TicketEdit::default()
            })
            .is_ok()
        );
        assert_eq!(
            edit(TicketEdit {
                acceptance: Some(vec!["a".repeat(501)]),
                ..TicketEdit::default()
            })
            .unwrap_err(),
            "Acceptance line must contain between 1 and 500 characters."
        );
        assert!(
            edit(TicketEdit {
                acceptance: Some(vec!["a".repeat(500)]),
                ..TicketEdit::default()
            })
            .is_ok()
        );
        assert_eq!(
            edit(TicketEdit {
                questions: Some(vec!["q".repeat(501)]),
                ..TicketEdit::default()
            })
            .unwrap_err(),
            "Question must contain between 1 and 500 characters."
        );
        let thirty: Vec<String> = (0..30).map(|i| format!("line {i}")).collect();
        assert!(
            edit(TicketEdit {
                acceptance: Some(thirty.clone()),
                ..TicketEdit::default()
            })
            .is_ok()
        );
        let mut thirty_one = thirty.clone();
        thirty_one.push("one more".into());
        assert_eq!(
            edit(TicketEdit {
                acceptance: Some(thirty_one.clone()),
                ..TicketEdit::default()
            })
            .unwrap_err(),
            "Acceptance criteria can have at most 30 lines."
        );
        assert_eq!(
            edit(TicketEdit {
                questions: Some(thirty_one),
                ..TicketEdit::default()
            })
            .unwrap_err(),
            "Questions can have at most 30 lines."
        );
        // Blank lines do not count.
        let mut padded = thirty;
        padded.extend(["".into(), "   ".into()]);
        assert!(
            edit(TicketEdit {
                acceptance: Some(padded),
                ..TicketEdit::default()
            })
            .is_ok()
        );
        // Repositories: 20 at most, lower-case UUIDs, once each.
        let repositories = |n: usize| -> Vec<TicketRepository> {
            (0..n)
                .map(|_| TicketRepository {
                    repository_id: new_id(),
                    purpose: RepoPurpose::Change,
                })
                .collect()
        };
        assert!(
            edit(TicketEdit {
                repositories: Some(repositories(20)),
                ..TicketEdit::default()
            })
            .is_ok()
        );
        assert_eq!(
            edit(TicketEdit {
                repositories: Some(repositories(21)),
                ..TicketEdit::default()
            })
            .unwrap_err(),
            "A ticket can have at most 20 repositories."
        );
        let mut twice = repositories(1);
        twice.push(twice[0].clone());
        assert_eq!(
            edit(TicketEdit {
                repositories: Some(twice),
                ..TicketEdit::default()
            })
            .unwrap_err(),
            "A repository can only be listed once on a ticket."
        );
        let bad = vec![TicketRepository {
            repository_id: "../repo".into(),
            purpose: RepoPurpose::Change,
        }];
        assert_eq!(
            edit(TicketEdit {
                repositories: Some(bad),
                ..TicketEdit::default()
            })
            .unwrap_err(),
            "Invalid repository identifier."
        );
        assert_eq!(
            edit(TicketEdit {
                project_id: Some(Some("../p".into())),
                ..TicketEdit::default()
            })
            .unwrap_err(),
            "Invalid project identifier."
        );
        // Nothing above was applied to the real store.
        assert_eq!(f.store.get(&ticket.id).unwrap(), ticket);
    }

    #[test]
    fn a_failed_write_changes_nothing() {
        let mut f = fixture();
        let ticket = f.add("Stays");
        let file = f.store.tickets_dir().join(format!("{}.json", ticket.id));
        // The file cannot be replaced: a folder stands where it is.
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(
            f.store
                .edit(
                    &ticket.id,
                    TicketEdit {
                        title: Some("New".into()),
                        ..TicketEdit::default()
                    }
                )
                .is_err()
        );
        assert!(f.store.approve(&ticket.id).is_err());
        assert_eq!(
            f.store.get(&ticket.id).unwrap(),
            ticket,
            "the old state is kept in memory"
        );
        let temporary: Vec<_> = fs::read_dir(f.store.tickets_dir())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(temporary.is_empty());
    }

    #[test]
    fn a_failed_add_writes_nothing() {
        let mut f = fixture();
        f.add("First");
        let dir = f.store.tickets_dir();
        // Block the counter so the whole add fails before any ticket is written.
        fs::remove_file(dir.join(COUNTER_FILE)).unwrap();
        fs::create_dir(dir.join(COUNTER_FILE)).unwrap();
        let before = f.store.list();
        assert!(
            f.store
                .add_drafts(&meeting(), None, &[draft("A", &[]), draft("B", &[])])
                .is_err()
        );
        assert_eq!(f.store.list(), before);
        let files = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_type().unwrap().is_file())
            .count();
        assert_eq!(files, 1);
    }

    #[test]
    fn a_corrupt_or_foreign_file_does_not_stop_the_others() {
        let mut f = fixture();
        let a = f.add("A");
        let b = f.add("B");
        let dir = f.store.tickets_dir();
        let (corrupt, foreign_id, mismatch) = (new_id(), new_id(), new_id());
        fs::write(dir.join(format!("{corrupt}.json")), "{ nope").unwrap();
        fs::write(
            dir.join(format!("{foreign_id}.json")),
            r#"{"hello":"world"}"#,
        )
        .unwrap();
        fs::write(dir.join("notes.json"), "[]").unwrap();
        fs::write(dir.join("readme.txt"), "ignored").unwrap();
        fs::write(
            dir.join(format!("{}.json.1234.tmp", new_id())),
            "half written",
        )
        .unwrap();
        fs::create_dir(dir.join(format!("{}.json", new_id()))).unwrap();
        // A real ticket under the wrong file name.
        let mut stolen = a.clone();
        stolen.number = 99;
        fs::write(
            dir.join(format!("{mismatch}.json")),
            serde_json::to_string(&stolen).unwrap(),
        )
        .unwrap();
        // A ticket that breaks a limit, one with number 0, and a duplicate number.
        let mut huge = b.clone();
        huge.id = new_id();
        huge.number = 50;
        huge.title = "t".repeat(201);
        fs::write(
            dir.join(format!("{}.json", huge.id)),
            serde_json::to_string(&huge).unwrap(),
        )
        .unwrap();
        let mut zero = b.clone();
        zero.id = new_id();
        zero.number = 0;
        fs::write(
            dir.join(format!("{}.json", zero.id)),
            serde_json::to_string(&zero).unwrap(),
        )
        .unwrap();
        let mut twin = b.clone();
        twin.id = new_id();
        twin.created_at += 1;
        fs::write(
            dir.join(format!("{}.json", twin.id)),
            serde_json::to_string(&twin).unwrap(),
        )
        .unwrap();

        let (store, report) = f.reload();
        assert_eq!(report.loaded, 2);
        assert_eq!(
            store
                .list()
                .iter()
                .map(|t| t.id.clone())
                .collect::<Vec<_>>(),
            [a.id, b.id]
        );
        let mut skipped: Vec<String> = report.skipped.iter().map(|s| s.file.clone()).collect();
        skipped.sort();
        let mut expected = vec![
            format!("{corrupt}.json"),
            format!("{foreign_id}.json"),
            "notes.json".to_string(),
            format!("{mismatch}.json"),
            format!("{}.json", huge.id),
            format!("{}.json", zero.id),
            format!("{}.json", twin.id),
        ];
        expected.sort();
        assert_eq!(skipped, expected);
        assert!(report.skipped.iter().all(|s| !s.reason.is_empty()));
        let reason = |file: &str| {
            report
                .skipped
                .iter()
                .find(|s| s.file == file)
                .unwrap()
                .reason
                .clone()
        };
        assert_eq!(reason(&format!("{corrupt}.json")), "It is not a ticket.");
        assert_eq!(reason("notes.json"), "It is not a ticket file.");
        assert_eq!(
            reason(&format!("{mismatch}.json")),
            "The ticket does not match its file name."
        );
        assert_eq!(
            reason(&format!("{}.json", twin.id)),
            "Number 2 is used by another ticket."
        );
        // The skipped files are left on disk untouched.
        assert_eq!(
            fs::read_to_string(dir.join(format!("{corrupt}.json"))).unwrap(),
            "{ nope"
        );
        // Numbers still continue after the highest number in use.
        assert_eq!(store.next_number, 3);
    }

    #[test]
    fn the_stored_ticket_has_camel_case_names() {
        let mut f = fixture();
        let ticket = f.add("Format");
        let text =
            fs::read_to_string(f.store.tickets_dir().join(format!("{}.json", ticket.id))).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        for key in [
            "id",
            "number",
            "title",
            "description",
            "acceptance",
            "questions",
            "excerpt",
            "status",
            "workspace",
            "projectId",
            "repositories",
            "meetingId",
            "meetingTitle",
            "createdAt",
            "updatedAt",
            "revision",
            "approval",
        ] {
            assert!(value.get(key).is_some(), "{key}");
        }
        assert_eq!(value["status"], "todo");
        assert_eq!(value["repositories"][0]["purpose"], "change");
        assert!(value["repositories"][0].get("repositoryId").is_some());
    }

    #[test]
    fn a_missing_folder_is_an_empty_store() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = TicketStore::new(dir.path().join("nothing-here"));
        assert_eq!(store.load().unwrap(), LoadReport::default());
        assert!(store.list().is_empty());
    }

    #[test]
    fn drafts_can_be_added_to_another_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = TicketStore::new(dir.path());
        store.load().unwrap();
        let meeting = MeetingRef { id: new_id(), title: "Sync".into() };
        let draft = DraftTicket { title: "Do it".into(), ..Default::default() };
        let workspace = new_id();
        let made = store.add_drafts_in(&meeting, None, &workspace, std::slice::from_ref(&draft)).unwrap();
        assert_eq!(made[0].workspace, workspace);
        assert_eq!(store.add_drafts(&meeting, None, std::slice::from_ref(&draft)).unwrap()[0].workspace, "personal");
        assert!(store.add_drafts_in(&meeting, None, "team", &[draft]).is_err());
        let mut again = TicketStore::new(dir.path());
        again.load().unwrap();
        assert!(again.list().iter().any(|t| t.workspace == workspace));
    }
}
