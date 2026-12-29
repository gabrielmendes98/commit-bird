//! Pull requests and their reviews (`docs/PULL_REQUESTS.md`, "Rechecking a draft").
//!
//! Rules kept here:
//! - A push, a draft and a review comment are sent only right after a press of the person
//!   (`ConfirmCreate`, `RetryCreate`, `ConfirmPost`), once. Nothing here tries again by itself,
//!   and after no answer the next press reads before it writes.
//! - Reads (the page opens, Refresh, every 5 minutes while it is open) never write to GitHub.
//! - Nothing starts during Meeting focus. Reads are cancelled, a write that runs finishes and is
//!   recorded, and a review that runs goes on without a message until Meeting focus ends.
//! - A worker never changes the stores of the app. It writes a session file under the claim of
//!   its ticket, and the app loads the sessions again.
//! - No path of this PC, no token and nothing of the meeting gets into a text that is shown or
//!   sent, except the ticket text when the person ticked it.
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use commit_bird_core::capture_temp::ReviewFiles;
use commit_bird_core::workbench::pulls::{
    Checks, Diff, PULL_BODY_MAX, PULL_TITLE_MAX, PullDetails, PullReview, PullWarning, ReviewState, StatusStep, already_posted, parse_checks, parse_diff, parse_files, parse_pull, parse_pull_reviews, plain_line, pull_text, pulls_of_branch,
    commit_warning, status_step, warnings,
};
use commit_bird_core::workbench::reviews::{ReviewDiff, cli_id, cli_label, parse_review, review_comment, review_files, reviewer_for};
use commit_bird_core::workbench::sessions::{Claim, CodeSession, SessionTree, text_hash};
use commit_bird_core::workbench::{ChangeRepository, Progress, PullOptions, PullPlace, PullRef, PullState, RepoPurpose, Review, RepositoryRole, allowed, ticket_progress};
use commit_bird_platform::gh::{Gh, GhError, PullRead, Response, WriteRequest};
use commit_bird_platform::git::{Changes, Git, GitError, GitHubAccess, GitHubOrigin, push_reviewed_tree, tree_work};
use serde_json::{Value, json};

use super::*;

/// Interval of the periodic read while the page is open.
pub const POLL_MS: u64 = 300_000;
/// Time a review may take.
pub const REVIEW_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// Output a review may give.
pub const REVIEW_OUTPUT_MAX: usize = 8 * 1024 * 1024;
/// Worktrees whose pull request is read in one go, newest session first.
const TREES_MAX: usize = 60;
/// How long a step waits for a short write to the same session.
const CLAIM_WAIT: Duration = Duration::from_secs(3);
const FOCUS_WAITS: &str = "Meeting focus is on. Pull requests wait until it ends.";
const NOT_LISTED: &str = "This pull request is not in the list.";
const REVIEW_STOPPED: &str = "The review was stopped. Nothing of it was kept.";
const ONE_WRITE: &str = "Wait until the pull request that is being sent is done.";

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn now() -> i64 {
    now_ms() as i64
}

// ---------- texts ----------

/// A message of git, of a hook or of a CLI can name folders of this PC. They are left out.
fn without_paths(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let before = i.checked_sub(1).map(|at| chars[at]);
        let rest = |word: &str| chars[i..].iter().zip(word.chars()).filter(|(a, b)| a.eq_ignore_ascii_case(b)).count() == word.chars().count();
        let drive = chars[i].is_ascii_alphabetic() && chars.get(i + 1) == Some(&':') && matches!(chars.get(i + 2), Some('\\' | '/'));
        let root = ["\\\\", "//", "/home/", "/users/", "/tmp/", "/var/", "/private/", "~/", "file:"].iter().any(|start| rest(start));
        if (drive || root) && before.is_none_or(|c| !c.is_alphanumeric() && c != ':' && c != '/') {
            let quote = before.filter(|c| matches!(c, '\'' | '"' | '`'));
            while i < chars.len() && quote.map_or(!chars[i].is_whitespace(), |q| chars[i] != q) {
                i += 1;
            }
            out.push_str("(a folder)");
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// A message about one worktree: its folders are named in words first, because a path may have
/// spaces.
fn plain_message(text: &str, tree: &SessionTree) -> String {
    let mut text = text.to_string();
    let folders = [Some(tree.path.as_path()), tree.path.parent(), Some(tree.original.as_path())];
    for folder in folders.into_iter().flatten() {
        let shown = folder.to_string_lossy().into_owned();
        for form in [shown.replace('\\', "/"), shown.replace('/', "\\"), shown.replace('\\', "\\\\")] {
            text = text.replace(&form, "(a folder)");
        }
    }
    crate::github::bounded(&without_paths(&text))
}

fn git_message(error: &GitError, tree: &SessionTree) -> String {
    plain_message(&error.message(), tree)
}

/// The dialog, the page and the state say what is not committed in the same words.
pub fn uncommitted_text(count: usize) -> Option<String> {
    (count > 0).then(|| format!("{} not committed and will not be in it.", if count == 1 { "1 file is".into() } else { format!("{count} files are") }))
}

/// Outside text of several lines for showing: each line plain, and not longer than a text may be.
fn shown_text(text: &str) -> String {
    let mut out = String::new();
    for line in text.trim_end().lines() {
        let line = plain_line(line, PULL_BODY_MAX);
        if out.len() + line.len() + 1 > PULL_BODY_MAX {
            out.push('…');
            break;
        }
        out.push_str(&line);
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// Text a person typed: line breaks and tabs stay, other control characters do not.
fn typed(text: &str) -> String {
    text.replace("\r\n", "\n").chars().map(|c| if c == '\r' { '\n' } else { c }).filter(|c| matches!(c, '\n' | '\t') || !c.is_control()).collect()
}

/// The names of the worktrees for the page and for a review: each one once.
pub(super) fn tree_names<'a>(trees: impl IntoIterator<Item = &'a SessionTree>) -> Vec<String> {
    let mut taken = BTreeSet::new();
    let name = |tree: &SessionTree| Some(plain_line(tree.name.trim(), 190)).filter(|n| !n.is_empty()).unwrap_or_else(|| "repository".into());
    trees
        .into_iter()
        .map(|tree| {
            let name = name(tree);
            let mut unique = name.clone();
            let mut count = 1;
            while !taken.insert(unique.to_lowercase()) {
                count += 1;
                unique = format!("{name} {count}");
            }
            unique
        })
        .collect()
}

// ---------- state: creating ----------

/// What the button of a step that failed does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    /// Nothing was sent by the step that failed: it can run again.
    Again,
    /// No answer came, so it may have worked: the next press looks first.
    ReadFirst,
}

/// One step that did not work, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepFail {
    pub text: String,
    pub retry: Retry,
}

impl StepFail {
    fn again(text: impl Into<String>) -> Self {
        Self { text: text.into(), retry: Retry::Again }
    }

    fn read_first(text: impl Into<String>) -> Self {
        Self { text: text.into(), retry: Retry::ReadFirst }
    }
}

/// How far one repository is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CreateStep {
    #[default]
    Ready,
    Pushing,
    Creating,
    Done(PullRef),
    /// The person marked it: no change needed.
    NotNeeded,
    /// Nothing was committed yet, so there is nothing to send.
    NoCommits,
    Failed { text: String, retry: Retry },
}

impl CreateStep {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Pushing => "pushing",
            Self::Creating => "creating",
            Self::Done(_) => "done",
            Self::NotNeeded => "notNeeded",
            Self::NoCommits => "noCommits",
            Self::Failed { .. } => "failed",
        }
    }
}

/// One Change repository in the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatePart {
    /// The name shown to the person; it names the part in the actions.
    pub repository: String,
    /// The stored id of the repository.
    pub repository_id: String,
    /// `owner/name` (empty when it has none) and who can see it.
    pub place: PullPlace,
    pub base: String,
    pub branch: String,
    /// The first lines of the commit messages, oldest first.
    pub commits: Vec<String>,
    /// Derived while borrowing full commit messages. The bodies never enter the dialog.
    commit_warnings: Vec<PullWarning>,
    /// Files that are not committed: see [`uncommitted_text`].
    pub uncommitted: usize,
    pub body: String,
    /// The person changed the body, so a tick does not write it again.
    pub edited: bool,
    /// What the body was made with.
    pub options: PullOptions,
    pub warnings: Vec<PullWarning>,
    /// The tick under the warnings.
    pub understood: bool,
    /// More to know, one sentence each.
    pub notes: Vec<String>,
    /// The pull request that is there already: a press only pushes the new commits to it.
    pub pull: Option<PullRef>,
    /// The commit that reached GitHub in this dialog. The step after it does not push again.
    pub pushed: Option<String>,
    pub step: CreateStep,
    /// The local target and commit that produced this preview.
    tree: SessionTree,
    origin: Option<GitHubOrigin>,
    /// Merge base for a draft, or the last published commit for an update.
    compare_from: String,
    head: String,
    board: Option<String>,
    /// Closed pull requests of this branch that the person was told about.
    closed: Vec<u64>,
    /// Git and the repository were read. Without it, trying again reads them.
    checked: bool,
}

/// Only the open preview holds a patch. Automation sees counts, never paths or lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftPreview {
    pub repository: String,
    pub range: String,
    pub read: Option<Result<Arc<Diff>, String>>,
}

/// The dialog "Create pull request" of one ticket.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreateDialog {
    /// The id of the ticket.
    pub ticket: String,
    /// The number of the ticket on this PC.
    pub number: u64,
    pub session: String,
    /// Captured on open. A missing owner never means Personal.
    owner: Option<Workspace>,
    /// The login the pull requests are made with. Empty until it was read.
    pub account: String,
    /// The accounts to choose from; only the one of the workspace outside Personal.
    pub accounts: Vec<String>,
    pub options: PullOptions,
    /// One title for every repository.
    pub title: String,
    pub parts: Vec<CreatePart>,
    pub preview: Option<DraftPreview>,
    /// Git and GitHub are being read.
    pub checking: bool,
    /// Why the dialog could not be read in full.
    pub problem: Option<String>,
    /// Pull requests are being sent. Nothing can be changed and the dialog stays open.
    pub running: bool,
}

/// One of the two ticks of the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateOption {
    /// "Include the ticket text": the description and the acceptance criteria, from a meeting.
    TicketText,
    /// `Refs owner/board#12`.
    BoardReference,
}

impl CreatePart {
    /// An update only pushes commits. Replacing a closed PR creates a new
    /// draft, so its title, body and action must be visible in the preview.
    pub fn updating(&self) -> Option<u64> {
        self.pull.as_ref().filter(|pull| pull.state == PullState::Open).map(|pull| pull.number)
    }

    pub fn can_preview(&self) -> bool {
        self.checked && !self.compare_from.is_empty() && !self.head.is_empty()
            && matches!(self.step, CreateStep::Ready | CreateStep::Failed { .. })
    }

    fn preview(&self) -> DraftPreview {
        let label = self.updating().map_or_else(|| self.base.clone(), |n| format!("PR #{n}"));
        DraftPreview {
            repository: self.repository.clone(),
            range: format!("{label} ({:.8}) → {} ({:.8})", self.compare_from, self.branch, self.head),
            read: None,
        }
    }

    fn change_base(&mut self, base: String) -> String {
        // The preview is edited before the next read. Comparing the two base
        // names in apply alone would compare the new name with itself.
        self.understood = false;
        std::mem::replace(&mut self.base, base)
    }

    fn destination_checked(&self) -> bool {
        self.checked && !self.head.is_empty() && self.place.public.is_some()
    }

    /// Writes the body again unless the person changed it, and the warnings.
    fn refresh(&mut self, ticket: &Ticket) {
        if !self.edited {
            self.body = pull_text(ticket, &self.commits, &self.options).body;
        }
        // A failed Git check still leaves an editable preview. Show its privacy
        // warnings, but never accept consent for an unverified destination.
        let warnings = if matches!(self.step, CreateStep::Ready | CreateStep::Failed { .. }) && !self.place.repository.is_empty() {
            let mut all = warnings(ticket, &[], &self.place, &self.options);
            all.extend_from_slice(&self.commit_warnings);
            all
        } else {
            Vec::new()
        };
        if warnings != self.warnings || !self.destination_checked() {
            self.understood = false;
        }
        self.warnings = warnings;
    }
}

impl CreateDialog {
    pub fn part(&self, repository: &str) -> Option<&CreatePart> {
        self.parts.iter().find(|p| p.repository == repository)
    }

    fn part_mut(&mut self, repository: &str) -> Option<&mut CreatePart> {
        self.parts.iter_mut().find(|p| p.repository == repository)
    }

    /// Takes over what was read. What the person typed stays.
    fn apply(&mut self, ticket: &Ticket, read: Checked) {
        self.checking = false;
        self.preview = None;
        self.problem = read.problem;
        let same_account = self.problem.is_none() && same(&self.account, &read.account);
        if !read.account.is_empty() || self.account.is_empty() {
            self.account = read.account;
        }
        if !read.accounts.is_empty() {
            self.accounts = read.accounts;
        }
        if self.title.is_empty() {
            self.title = pull_text(ticket, &[], &PullOptions::default()).title;
        }
        let first = self.parts.is_empty();
        let old = std::mem::take(&mut self.parts);
        for mut part in read.parts {
            let before = old.iter().find(|p| p.repository_id == part.repository_id);
            if let Some(before) = before {
                if same_account && part.tree == before.tree && part.origin == before.origin && part.head == before.head && part.place == before.place && part.board == before.board {
                    part.pushed = before.pushed.clone();
                    part.understood = before.understood && part.base == before.base && part.compare_from == before.compare_from
                        && part.updating() == before.updating() && part.closed == before.closed;
                }
                part.warnings = before.warnings.clone();
                part.options = before.options;
                if before.edited {
                    (part.edited, part.body) = (true, before.body.clone());
                }
            } else {
                part.options = PullOptions::suggested(ticket, &part.place);
                part.options.include_ticket_text = self.options.include_ticket_text;
            }
            part.refresh(ticket);
            self.parts.push(part);
        }
        if first {
            self.options.include_board_reference = self.parts.iter().any(|p| p.options.include_board_reference);
        }
    }

    fn set_option(&mut self, ticket: &Ticket, option: CreateOption, on: bool) {
        match option {
            CreateOption::TicketText => self.options.include_ticket_text = on,
            CreateOption::BoardReference => self.options.include_board_reference = on && ticket.is_shared(),
        }
        for part in self.parts.iter_mut().filter(|p| !p.edited) {
            match option {
                CreateOption::TicketText => part.options.include_ticket_text = on,
                CreateOption::BoardReference => part.options.include_board_reference = on && ticket.is_shared(),
            }
            part.refresh(ticket);
        }
    }

    /// A body that says what the app would write is not a change.
    fn set_body(&mut self, ticket: &Ticket, repository: &str, text: &str) {
        if let Some(part) = self.part_mut(repository) {
            part.body = typed(text);
            part.edited = part.body != pull_text(ticket, &part.commits, &part.options).body;
        }
    }

    fn check_account(&self) -> Result<(), String> {
        if self.preview.is_some() {
            return Err("Return to the draft before sending changes.".into());
        }
        if self.checking {
            return Err("Wait until the repositories have been read.".into());
        }
        if let Some(problem) = &self.problem {
            return Err(problem.clone());
        }
        if self.account.is_empty() {
            return Err("Choose a GitHub account first.".into());
        }
        Ok(())
    }

    /// The repositories a press on Create sends, or why it cannot.
    fn ready(&self) -> Result<Vec<String>, String> {
        self.check_account()?;
        let ready: Vec<&CreatePart> = self.parts.iter().filter(|p| p.step == CreateStep::Ready).collect();
        if ready.is_empty() {
            return Err("There is nothing to create. Commit the work first, or try again where it failed.".into());
        }
        ready.iter().try_for_each(|part| self.can_send(part))?;
        Ok(ready.iter().map(|p| p.repository.clone()).collect())
    }

    pub fn can_acknowledge(&self, part: &CreatePart) -> bool {
        !self.running && self.check_account().is_ok() && part.destination_checked() && !part.warnings.is_empty()
    }

    fn acknowledge(&mut self, repository: &str, on: bool) {
        let accepted = on && self.part(repository).is_some_and(|part| self.can_acknowledge(part));
        if let Some(part) = self.part_mut(repository) {
            part.understood = accepted;
        }
    }

    fn can_send(&self, part: &CreatePart) -> Result<(), String> {
        self.check_account()?;
        let name = &part.repository;
        if !part.destination_checked() {
            return Err(format!("Check access to {name} and reopen the draft."));
        }
        if self.title.trim().is_empty() {
            return Err("Write a title first.".into());
        }
        if part.base.is_empty() || part.base == part.branch {
            return Err(format!("{name}: name the branch the work goes into."));
        }
        if part.body.len() > PULL_BODY_MAX {
            return Err(format!("{name}: the text is too long. Shorten it."));
        }
        if !part.warnings.is_empty() && !part.understood {
            return Err(format!("{name}: read the warnings and tick them first."));
        }
        Ok(())
    }
}

// ---------- state: the page ----------

/// The chips above the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PullFilter {
    #[default]
    All,
    /// Open and not a draft.
    Open,
    Draft,
    Merged,
    Closed,
}

impl PullFilter {
    pub const ALL: [PullFilter; 5] = [Self::All, Self::Open, Self::Draft, Self::Merged, Self::Closed];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Open => "Open",
            Self::Draft => "Draft",
            Self::Merged => "Merged",
            Self::Closed => "Closed",
        }
    }

    pub fn shows(self, pull: &PullRef) -> bool {
        match self {
            Self::All => true,
            Self::Open => pull.state == PullState::Open && !pull.draft,
            Self::Draft => pull.state == PullState::Open && pull.draft,
            Self::Merged => pull.state == PullState::Merged,
            Self::Closed => pull.state == PullState::Closed,
        }
    }
}

/// `Draft`, `Open`, `Merged` or `Closed`.
pub fn pull_label(pull: &PullRef) -> &'static str {
    if pull.state == PullState::Open && pull.draft { "Draft" } else { pull.state.label() }
}

/// What the people on GitHub said, in one line: the last word of each reviewer counts.
pub fn review_line(reviews: &[PullReview]) -> &'static str {
    let mut last: BTreeMap<String, ReviewState> = BTreeMap::new();
    let mut commented = false;
    for review in reviews {
        match review.state {
            ReviewState::Commented => commented = true,
            ReviewState::Approved | ReviewState::ChangesRequested | ReviewState::Dismissed => drop(last.insert(review.author.to_lowercase(), review.state)),
            ReviewState::Other => {}
        }
    }
    if last.values().any(|s| *s == ReviewState::ChangesRequested) {
        "Changes requested"
    } else if last.values().any(|s| *s == ReviewState::Approved) {
        "Approved"
    } else if commented {
        "Commented"
    } else {
        "No review yet"
    }
}

/// One pull request in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRow {
    /// The id of the ticket, its number and title on this PC (no title when it was deleted).
    pub ticket: String,
    pub ticket_number: u64,
    pub ticket_title: String,
    /// The name of the repository in the session; `pull.repository` is `owner/name`.
    pub name: String,
    pub pull: PullRef,
    pub title: String,
    pub branch: String,
    /// `None` until they were read in this run.
    pub checks: Option<Checks>,
    /// See [`review_line`]; `None` until it was read.
    pub review: Option<&'static str>,
    /// Milliseconds since 1970, for the age.
    pub opened_at: Option<i64>,
    /// Why this one could not be read the last time.
    pub problem: Option<String>,
}

/// What the pull requests of a ticket say about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketPulls {
    pub progress: Progress,
    /// One sentence for each repository that keeps the ticket from the next step.
    pub notes: Vec<String>,
    /// "Move to REVIEW" or "Move to DONE", for [`PullAction::AcceptDone`].
    pub offer: Option<TicketStatus>,
    /// The move was pressed and is written as soon as GitHub is free.
    pub moving: bool,
}

/// The pull request that is open on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullView {
    pub details: PullDetails,
    /// Its text as GitHub has it now, plain and bounded. Show it as text, never as Markdown or HTML.
    pub body: String,
    pub opened_at: Option<i64>,
    pub diff: Arc<Diff>,
    /// Oldest first.
    pub reviews: Arc<Vec<PullReview>>,
    /// When it was read, in milliseconds since 1970.
    pub read_at: i64,
}

/// The committed changes of one repository of a ticket, from git: what a pull request would
/// show, before there is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalChanges {
    pub ticket: String,
    pub repository: String,
    pub branch: String,
    /// `None` while it is read.
    pub read: Option<LocalRead>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalRead {
    pub head: String,
    pub diff: Arc<Diff>,
    pub uncommitted: usize,
    pub read_at: i64,
}

/// A review that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewRun {
    pub ticket: String,
    /// The id of the CLI, for `cli_label`.
    pub reviewer: &'static str,
    /// Milliseconds since 1970, for the time on the page.
    pub started_at: u64,
    pub cancelling: bool,
}

/// The dialog "Post to the pull request".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostDialog {
    target: CommentTarget,
    pub review: String,
    /// The name in the session, and the pull request it goes to.
    pub repository: String,
    pub pull: PullRef,
    /// The commit that was reviewed: the comment is about it.
    pub commit: String,
    pub account: String,
    /// Exactly what is sent.
    pub text: String,
    pub sending: bool,
    /// Texts that were sent without an answer: the next press looks for them first.
    sent: Vec<String>,
}

/// What runs now. Only one of `Create` and `Post` at a time; the others may run beside them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PullWork {
    /// Reading what the dialog "Create pull request" shows.
    Check,
    Preview,
    Create,
    List,
    Details,
    Changes,
    Review,
    Post,
}

impl PullWork {
    pub fn name(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Preview => "preview",
            Self::Create => "create",
            Self::List => "list",
            Self::Details => "details",
            Self::Changes => "changes",
            Self::Review => "review",
            Self::Post => "post",
        }
    }

    /// Reads end when Meeting focus starts. A review is not a read of GitHub: it goes on.
    fn is_read(self) -> bool {
        matches!(self, Self::Check | Self::Preview | Self::List | Self::Details | Self::Changes)
    }
}

/// Where an error belongs on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PullSpot {
    Create,
    List,
    Details,
    Review,
    Post,
}

impl PullSpot {
    pub fn name(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::List => "list",
            Self::Details => "details",
            Self::Review => "review",
            Self::Post => "post",
        }
    }
}

/// What the Pull requests page shows.
#[derive(Clone, Debug, Default)]
pub struct PullsState {
    /// Every review on this PC, newest first.
    pub reviews: Arc<Vec<Review>>,
    /// Reviews about another commit than the one that is there now.
    pub stale: BTreeSet<String>,
    /// The dialog that creates the pull requests of a ticket.
    pub create: Option<CreateDialog>,
    /// The pull requests of the active workspace, newest ticket first. See [`PullsState::shown`].
    pub list: Arc<Vec<PullRow>>,
    pub filter: PullFilter,
    /// There are more worktrees than were read.
    pub more: bool,
    /// When the list was last read, in milliseconds since 1970.
    pub read_at: Option<u64>,
    /// `owner/name` and number of the pull request on the page.
    pub open: Option<(String, u64)>,
    /// The last that was read of it. An older one stays while a new one is read.
    pub details: Option<Arc<PullView>>,
    pub changes: Option<LocalChanges>,
    /// By ticket id, for every ticket with a code session.
    pub tickets: BTreeMap<String, TicketPulls>,
    /// By ticket id: the CLI that will review, or why none can. Empty until it was looked for.
    pub reviewer: BTreeMap<String, Result<&'static str, String>>,
    pub review_run: Option<ReviewRun>,
    /// The review that ended last, for the page to show.
    pub last_review: Option<String>,
    pub post: Option<PostDialog>,
    pub work: BTreeSet<PullWork>,
    pub errors: BTreeMap<PullSpot, String>,
    /// The ticket that the error at [`PullSpot::Review`] is about.
    pub review_failed: Option<String>,
    /// The address `CopyLink` put on the clipboard.
    pub copied: Option<String>,
    /// Counts the presses on "Read" of the Code page: the page opens what it is about with the
    /// review.
    pub read_review: u64,
}

impl PullsState {
    /// The rows under the chosen chip.
    pub fn shown(&self) -> Vec<&PullRow> {
        self.list.iter().filter(|row| self.filter.shows(&row.pull)).collect()
    }

    /// The count on a chip.
    pub fn count(&self, filter: PullFilter) -> usize {
        self.list.iter().filter(|row| filter.shows(&row.pull)).count()
    }

    pub fn row(&self, repository: &str, number: u64) -> Option<&PullRow> {
        self.list.iter().find(|row| same(&row.pull.repository, repository) && row.pull.number == number)
    }

    /// What went wrong with the review of this ticket. Another ticket shows nothing of it.
    pub fn review_error(&self, ticket: &str) -> Option<&String> {
        self.errors.get(&PullSpot::Review).filter(|_| self.review_failed.as_deref() == Some(ticket))
    }

    /// Another workspace has other pull requests. What is being sent stays until it is done.
    pub(super) fn leave_workspace(&mut self) {
        if self.create.as_ref().is_some_and(|d| !d.running) {
            self.create = None;
        }
        if self.post.as_ref().is_some_and(|d| !d.sending) {
            self.post = None;
        }
        (self.open, self.details, self.changes, self.filter, self.read_at, self.more) = (None, None, None, PullFilter::All, None, false);
        self.errors.clear();
    }

    fn fail(&mut self, spot: PullSpot, text: impl Into<String>) {
        self.errors.insert(spot, text.into());
    }
}

#[derive(Clone, Debug)]
pub enum PullAction {
    /// Opens the dialog that creates the pull requests of this ticket. Nothing is sent.
    OpenCreate(String),
    SetOption { option: CreateOption, on: bool },
    SetTitle(String),
    /// `repository` is the name of the part, here and below.
    SetBody { repository: String, text: String },
    SetBase { repository: String, base: String },
    SetAccount(String),
    Understood { repository: String, on: bool },
    PreviewDraft(String),
    ClosePreview,
    /// The press on "Create pull request": pushes and creates, one repository after the other.
    ConfirmCreate,
    /// The press on "Try again" of one repository: only what is left of it.
    RetryCreate(String),
    CloseCreate,
    Refresh,
    SetFilter(PullFilter),
    /// `repository` is `owner/name`.
    Open { repository: String, number: u64 },
    /// The committed changes of a ticket, from git. `repository` is the name in the session.
    OpenChanges { ticket: String, repository: String },
    CloseOpen,
    StartReview(String),
    /// Opens what the newest review of a ticket is about, with the review.
    ReadReview(String),
    CancelReview,
    /// `repository` is the name in the review.
    OpenPost { review: String, repository: String },
    SetPostText(String),
    /// The press on "Post": sends the text as a comment.
    ConfirmPost,
    ClosePost,
    DeleteReview(String),
    /// "Move to DONE" or "Move to REVIEW", as offered for the ticket.
    AcceptDone(String),
    /// `repository` is `owner/name`. No browser is started.
    CopyLink { repository: String, number: u64 },
}

// ---------- workers: accounts ----------

/// The accounts of the CLI that can be used, in its order.
fn usable_accounts(gh: &Gh, cancel: &Cancel) -> Result<Vec<String>, GhError> {
    let accounts: Vec<String> = gh.accounts(cancel)?.into_iter().filter(|a| a.usable).map(|a| a.login).collect();
    if accounts.is_empty() { Err(GhError::Expired) } else { Ok(accounts) }
}

/// Which account reads a repository: the one of the workspace and no other, or in Personal the
/// one that worked the last time, else the first that can see it.
struct Readers {
    workspace: Option<String>,
    /// Lower-case `owner/name` to login.
    known: BTreeMap<String, String>,
    usable: Option<Vec<String>>,
}

impl Readers {
    fn new(workspace: Option<String>, known: BTreeMap<String, String>) -> Self {
        Self { workspace, known, usable: None }
    }

    fn read<T>(&mut self, gh: &Gh, repository: &str, cancel: &Cancel, read: impl Fn(&str) -> Result<T, GhError>) -> Result<(String, T), GhError> {
        if let Some(account) = &self.workspace {
            return read(account).map(|value| (account.clone(), value));
        }
        let key = repository.to_lowercase();
        let first = self.known.get(&key).cloned();
        let refused = |error: &GhError| matches!(error, GhError::NoAccess | GhError::Restricted { .. } | GhError::Expired);
        if let Some(account) = &first {
            match read(account) {
                Err(error) if refused(&error) => {}
                answer => return answer.map(|value| (account.clone(), value)),
            }
        }
        if self.usable.is_none() {
            self.usable = Some(usable_accounts(gh, cancel)?);
        }
        let mut last = GhError::NoAccess;
        for account in self.usable.iter().flatten().filter(|a| Some(*a) != first.as_ref()) {
            match read(account) {
                Ok(value) => {
                    self.known.insert(key, account.clone());
                    return Ok((account.clone(), value));
                }
                Err(error) if refused(&error) => last = error,
                Err(error) => return Err(error),
            }
        }
        Err(last)
    }
}

// ---------- workers: the dialog ----------

/// What the dialog needs to know.
struct CheckJob {
    session: CodeSession,
    /// The ids of the Change repositories of the ticket.
    change: BTreeSet<String>,
    board: Option<String>,
    /// The account of the workspace; `None` in Personal.
    workspace: Option<String>,
    /// The account the person chose in Personal.
    wanted: Option<String>,
    /// Base branches the person changed, by repository id.
    bases: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
struct Checked {
    account: String,
    accounts: Vec<String>,
    problem: Option<String>,
    parts: Vec<CreatePart>,
}

/// The worktrees that count for the ticket: the Change repositories, and one that has a pull
/// request anyway.
fn counts(tree: &SessionTree, change: &BTreeSet<String>) -> bool {
    change.contains(&tree.repository_id) || tree.pull.is_some()
}

fn change_ids(ticket: &Ticket) -> BTreeSet<String> {
    ticket.repositories.iter().filter(|r| r.purpose == RepoPurpose::Change).map(|r| r.repository_id.clone()).collect()
}

type Rows = BTreeMap<String, RepoRow>;

fn rows_of(program: &Path, account: &str, repositories: &[String], cancel: &Cancel) -> Result<Rows, GhError> {
    repositories.iter().map(|name| Ok((name.to_lowercase(), github::repository(program, account, name, cancel)?))).collect()
}

/// The account the pull requests are made with, the accounts to choose from and what that
/// account sees. In Personal the default is the first that can push to every repository.
fn choose_account(program: &Path, job: &CheckJob, repositories: &[String], cancel: &Cancel) -> Result<(String, Vec<String>, Rows), GhError> {
    if let Some(account) = &job.workspace {
        return Ok((account.clone(), vec![account.clone()], rows_of(program, account, repositories, cancel)?));
    }
    let usable = usable_accounts(&Gh::new(program.to_path_buf()), cancel)?;
    if let Some(wanted) = &job.wanted {
        let account = usable.iter().find(|login| same(login, wanted)).ok_or(GhError::Expired)?;
        return Ok((account.clone(), usable.clone(), rows_of(program, account, repositories, cancel)?));
    }
    let mut first = None;
    for account in &usable {
        let rows = rows_of(program, account, repositories, cancel)?;
        if rows.values().all(|row| allowed(row.role).push) {
            return Ok((account.clone(), usable.clone(), rows));
        }
        first.get_or_insert((account.clone(), rows));
    }
    let (account, rows) = first.ok_or(GhError::Expired)?;
    Ok((account, usable, rows))
}

/// Reads git and GitHub for the dialog. Nothing is written. Without GitHub the dialog still
/// shows what git knows, and says why the rest is missing.
fn check_create(program: &Path, git: &Git, job: &CheckJob, cancel: &Cancel) -> Checked {
    let trees: Vec<&SessionTree> = job.session.worktrees.iter().filter(|t| counts(t, &job.change)).collect();
    let mut wanted: Vec<String> = trees.iter().filter_map(|t| t.github.clone()).collect();
    wanted.sort();
    wanted.dedup();
    let gh = Gh::new(program.to_path_buf());
    let mut checked = Checked::default();
    let rows = match choose_account(program, job, &wanted, cancel) {
        Ok((account, accounts, rows)) => {
            (checked.account, checked.accounts) = (account, accounts);
            rows
        }
        Err(error) => {
            checked.problem = Some(github::error_text(&error));
            Rows::new()
        }
    };
    let online = checked.problem.is_none();
    let board_public = job.board.as_ref().filter(|_| online).and_then(|board| github::repository(program, &checked.account, board, cancel).ok()?.public);
    for (tree, name) in trees.iter().zip(tree_names(trees.iter().copied())) {
        let mut part = CreatePart {
            repository: name.clone(),
            repository_id: tree.repository_id.clone(),
            tree: (*tree).clone(),
            origin: None,
            compare_from: String::new(),
            head: String::new(),
            board: job.board.clone(),
            place: PullPlace { repository: tree.github.clone().unwrap_or_default(), public: None, board_public },
            base: job.bases.get(&tree.repository_id).unwrap_or(&tree.base_branch).clone(),
            branch: tree.branch.clone(),
            commits: Vec::new(),
            commit_warnings: Vec::new(),
            uncommitted: 0,
            body: String::new(),
            edited: false,
            options: PullOptions::default(),
            warnings: Vec::new(),
            understood: false,
            notes: Vec::new(),
            pull: tree.pull.clone(),
            pushed: None,
            step: CreateStep::Ready,
            closed: Vec::new(),
            checked: false,
        };
        let problem = check_part(&gh, git, tree, online.then_some(checked.account.as_str()), &rows, &mut part, cancel).err();
        part.step = match (&part.pull, problem) {
            (Some(pull), _) if pull.state == PullState::Merged => CreateStep::Done(pull.clone()),
            (_, Some(text)) => CreateStep::Failed { text, retry: Retry::Again },
            (Some(pull), None) if pull.state == PullState::Open && part.commits.is_empty() => CreateStep::Done(pull.clone()),
            (Some(_), None) => CreateStep::Ready,
            (None, None) if tree.no_change => CreateStep::NotNeeded,
            (None, None) if part.commits.is_empty() => CreateStep::NoCommits,
            (None, None) => CreateStep::Ready,
        };
        checked.parts.push(part);
    }
    checked
}

/// Compare with the locally fetched base. An untouched session can still use
/// its recorded starting point when the remote-tracking ref is unavailable.
fn draft_base(git: &Git, tree: &SessionTree, branch: &str, head: &str, cancel: &Cancel) -> Result<String, String> {
    let tip = match git.origin_branch(&tree.path, branch, cancel).map_err(|e| git_message(&e, tree))? {
        Some(tip) => tip,
        None if branch == tree.base_branch => tree.base_commit.clone(),
        None => return Err("Fetch the selected base branch before previewing this draft.".into()),
    };
    git.merge_base(&tree.path, &tip, head, cancel).map_err(|e| git_message(&e, tree))?
        .ok_or_else(|| "The selected base and this branch have no common commit. Choose another base.".into())
}

/// One repository of the dialog. `Err` is why nothing can be sent from it.
fn check_part(gh: &Gh, git: &Git, tree: &SessionTree, account: Option<&str>, rows: &Rows, part: &mut CreatePart, cancel: &Cancel) -> Result<(), String> {
    let name = part.repository.clone();
    let repository = tree.github.as_deref();
    if let Some(row) = repository.and_then(|full| rows.get(&full.to_lowercase())) {
        part.place.public = row.public;
        if row.role == RepositoryRole::None {
            part.notes.push(format!("{} cannot see {}.", account.unwrap_or("This account"), row.full_name));
        } else if !allowed(row.role).push {
            part.notes.push(format!("{} can only read {}, so the push will be refused.", account.unwrap_or("This account"), row.full_name));
        }
    }
    if let (Some(account), Some(repository)) = (account, repository)
        && let Ok(answer) = gh.read_pull(account, &PullRead::OfBranch { repo: repository, branch: &tree.branch }, None, cancel)
        && let Ok(found) = pulls_of_branch(&answer.json, repository, &tree.branch, now())
    {
        part.closed = found.iter().filter(|p| p.state == PullState::Closed).map(|p| p.number).collect();
        part.pull = found.into_iter().next();
    }
    if part.pull.as_ref().is_some_and(|p| p.state == PullState::Merged) {
        return Ok(());
    }
    if repository.is_none() {
        return Err(format!("{name} has no GitHub address, so there can be no pull request. Add the address in Projects."));
    }
    if !tree.is_on_disk() {
        return Err(format!("The folder of {name} is not there any more."));
    }
    let status = git.status(&tree.path, false, cancel).map_err(|e| format!("{name} could not be read. {}", git_message(&e, tree)))?;
    part.uncommitted = status.changed.len() + status.untracked.len();
    if status.branch.as_deref() != Some(tree.branch.as_str()) {
        return Err(format!("Another branch is checked out in the folder of {name}. Switch it back to {}.", tree.branch));
    }
    let head = status.commit.ok_or("Commit the changes before opening a draft.")?;
    let from = match part.pull.as_ref() {
        Some(pull) if pull.state == PullState::Open => {
            if pull.head_sha != head && git.merge_base(&tree.path, &pull.head_sha, &head, cancel)
                .map_err(|e| git_message(&e, tree))?.as_ref() != Some(&pull.head_sha) {
                return Err("The pull request has other commits. Update the local branch before reviewing it.".into());
            }
            pull.head_sha.clone()
        }
        other => {
            if let Some(pull) = other {
                part.notes.push(format!("Pull request #{} was closed without a merge. A new one is created.", pull.number));
            }
            draft_base(git, tree, &part.base, &head, cancel)?
        }
    };
    let mut closing = None;
    let log = git.draft_log(&tree.path, &from, &head, cancel, |message| {
        if closing.is_none() {
            closing = commit_warning(message);
        }
    }).map_err(|e| git_message(&e, tree))?;
    part.commit_warnings.extend(closing);
    if log.truncated {
        part.commit_warnings.push(PullWarning::MoreCommits { scanned: log.subjects.len() });
    }
    part.commits = log.subjects.into_iter().rev().collect();
    if let Some(number) = part.updating() && !part.commits.is_empty() {
        part.notes.push(format!("Pull request #{number} is there. The new commits are pushed to it."));
    }
    if let Some(row) = repository.and_then(|full| rows.get(&full.to_lowercase()))
        && (!same(&row.full_name, &part.place.repository) || row.public.is_none() || !allowed(row.role).push)
    {
        return Err(format!("Check GitHub write access to {} for {} and try again.", part.place.repository, account.unwrap_or("this account")));
    }
    let origin = git.github_origin(tree, cancel).map_err(|e| git_message(&e, tree))?;
    if origin.push_uses_ssh() {
        part.notes.push("Git uses your SSH key for the push. The selected GitHub account creates the draft.".into());
    }
    part.origin = Some(origin);
    part.compare_from = from;
    part.head = head;
    part.checked = true;
    Ok(())
}

// ---------- workers: push and create ----------

/// What is needed to send one repository.
#[derive(Clone, Debug)]
struct PartJob {
    ticket: String,
    session: String,
    tree: SessionTree,
    origin: Option<GitHubOrigin>,
    compare_from: String,
    head: String,
    place: PullPlace,
    board: Option<String>,
    owner: Option<Workspace>,
    owners: WorkspaceStore,
    updating: Option<u64>,
    account: String,
    title: String,
    body: String,
    base: String,
    closed: Vec<u64>,
    read_first: bool,
}

/// The Personal account is selected in the dialog. All other owners keep
/// their original, persisted GitHub identity until the dialog is closed.
fn verify_owner(owners: &WorkspaceStore, owner: Option<&Workspace>, account: &str) -> Result<(), String> {
    let matches = owner.is_some_and(|expected| {
        if expected.id == PERSONAL_WORKSPACE {
            expected == &Workspace::personal() && !account.is_empty()
        } else {
            expected.account.as_deref() == Some(account) && owners.matches_saved(expected)
        }
    });
    if matches { Ok(()) } else { Err("Reconnect the original GitHub account and reopen the preview.".into()) }
}

impl PartJob {
    fn new(dialog: &CreateDialog, part: &CreatePart, owners: &WorkspaceStore, read_first: bool) -> Self {
        Self {
            ticket: dialog.ticket.clone(),
            session: dialog.session.clone(),
            tree: part.tree.clone(),
            origin: part.origin,
            compare_from: part.compare_from.clone(),
            head: part.head.clone(),
            place: part.place.clone(),
            board: part.board.clone().filter(|_| part.options.include_board_reference),
            owner: dialog.owner.clone(),
            owners: owners.clone(),
            updating: part.updating(),
            account: dialog.account.clone(),
            title: dialog.title.clone(),
            body: part.body.clone(),
            base: part.base.clone(),
            closed: part.closed.clone(),
            read_first,
        }
    }

    fn stopped(&self, text: impl Into<String>) -> StepFail {
        if self.read_first { StepFail::read_first(text) } else { StepFail::again(text) }
    }

    fn verify_owner(&self) -> Result<(), StepFail> {
        verify_owner(&self.owners, self.owner.as_ref(), &self.account).map_err(|text| self.stopped(text))
    }

    fn check_base(&self, git: &Git, tree: &SessionTree, cancel: &Cancel) -> Result<(), String> {
        if self.updating.is_none() && draft_base(git, tree, &self.base, &self.head, cancel)? != self.compare_from {
            return Err("The base changed. Reopen the draft to review the commits.".into());
        }
        Ok(())
    }

    fn check_branch(&self, gh: &Gh, cancel: &Cancel) -> Result<(), StepFail> {
        let repo = &self.place.repository;
        let branch = &self.tree.branch;
        let answer = gh.read_pull(&self.account, &PullRead::OfBranch { repo, branch }, None, cancel)
            .map_err(|error| self.stopped(github::error_text(&error)))?;
        let pulls = pulls_of_branch(&answer.json, repo, branch, now()).map_err(|error| self.stopped(error))?;
        let mut open = pulls.iter().filter(|pull| pull.state == PullState::Open);
        let current = open.next();
        if answer.truncated || current.map(|pull| pull.number) != self.updating || open.next().is_some()
            || current.is_some_and(|pull| pull.head_sha != self.compare_from && !(self.read_first && pull.head_sha == self.head))
            || pulls.iter().any(|pull| pull.state == PullState::Merged || (pull.state == PullState::Closed && !self.closed.contains(&pull.number)))
        {
            return Err(self.stopped("The pull requests on this branch changed. Reopen the draft to review them before pushing."));
        }
        Ok(())
    }

    /// Ask GitHub again before each write. An earlier discovery or push
    /// is not evidence of current permission or repository visibility.
    fn verify_access(&self, program: &Path, cancel: &Cancel) -> Result<(), StepFail> {
        self.verify_owner()?;
        let read = |full: &str| github::repository(program, &self.account, full, cancel)
            .map_err(|error| self.stopped(github::error_text(&error)));
        let repository = &self.place.repository;
        let row = read(repository)?;
        if !allowed(row.role).push {
            return Err(self.stopped(format!("Check GitHub write access to {repository} for {} and try again.", self.account)));
        }
        if !same(&row.full_name, repository) || row.public.is_none() || row.public != self.place.public {
            return Err(self.stopped("The repository or its visibility changed. Reopen the draft and review the destination."));
        }
        if let Some(board) = &self.board {
            let row = read(board)?;
            if !same(&row.full_name, board) || row.public.is_none() || row.public != self.place.board_public {
                return Err(self.stopped("The linked board or its visibility changed. Reopen the draft and review the board reference."));
            }
        }
        self.verify_owner()
    }
}

/// The claim of a ticket, so that its session is not closed meanwhile. A short write of the
/// periodic read is waited for.
fn claim(sessions: &SessionStore, ticket: &str) -> Result<Claim, String> {
    let until = std::time::Instant::now() + CLAIM_WAIT;
    loop {
        match sessions.claim(ticket) {
            Ok(claim) => return Ok(claim),
            Err(error) if std::time::Instant::now() >= until => return Err(error),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// The worktree as it is on disk now. The claim is held by the caller.
fn claimed_tree(sessions: &mut SessionStore, job: &PartJob) -> Result<SessionTree, StepFail> {
    sessions.load().map_err(|_| StepFail::again("The code session could not be read. Try again."))?;
    let session = sessions.get(&job.session).ok().filter(|s| !s.closed)
        .ok_or_else(|| job.stopped("The code session of this ticket is closed. Nothing was sent."))?;
    let changed = || job.stopped("The ticket, repository or branch changed. Reopen the draft to review the changes.");
    if session.ticket_id != job.ticket || job.owner.as_ref().is_none_or(|owner| owner.id != session.workspace) {
        return Err(changed());
    }
    let tree = session.worktrees.into_iter().find(|tree| tree.repository_id == job.tree.repository_id).ok_or_else(changed)?;
    // A periodic read may have learned the latest PR state. It may not
    // replace the checkout, branch or repository that the person reviewed.
    let expected = SessionTree { pull: tree.pull.clone(), ..job.tree.clone() };
    if tree != expected || tree.github.as_ref() != Some(&job.place.repository) || job.head.is_empty() || !tree.is_on_disk() {
        return Err(changed());
    }
    job.verify_owner()?;
    Ok(tree)
}

/// Compare the exact commits from the dialog. Git reads local objects only.
/// A branch name alone would let a newer commit change an already open preview.
fn draft_diff(git: &Git, sessions: &mut SessionStore, job: &PartJob, cancel: &Cancel) -> Result<Arc<Diff>, String> {
    let tree = claimed_tree(sessions, job).map_err(|failure| failure.text)?;
    let origin = job.origin.ok_or("Reopen the draft to verify its Git destination.")?;
    origin.recheck(git, &tree, cancel).map_err(|error| git_message(&error, &tree))?;
    let status = git.status(&tree.path, false, cancel).map_err(|error| git_message(&error, &tree))?;
    if status.branch.as_ref() != Some(&tree.branch) || status.commit.as_ref() != Some(&job.head) {
        return Err("The branch or commit changed. Reopen the draft before reviewing it.".into());
    }
    job.check_base(git, &tree, cancel)?;
    let changes = Changes::Between { from: job.compare_from.clone(), to: job.head.clone() };
    let patch = git.patch(&tree.path, &changes, cancel).map_err(|error| git_message(&error, &tree))?;
    let mut diff = parse_diff(patch.text.as_bytes());
    diff.cut |= patch.cut;
    Ok(Arc::new(diff))
}

/// Pushes the branch. After a push without an answer (`read_first`) it asks the remote first.
/// Returns the commit that is there.
fn push_part(program: &Path, git: &Git, sessions: &mut SessionStore, job: &PartJob) -> Result<String, StepFail> {
    let _claim = claim(sessions, &job.ticket).map_err(StepFail::again)?;
    let tree = claimed_tree(sessions, job)?;
    // A push is never stopped half way by the app.
    let never = Cancel::new();
    let gh = Gh::new(program.to_path_buf());
    let retry = if job.read_first { Retry::ReadFirst } else { Retry::Again };
    let origin = job.origin.ok_or_else(|| job.stopped("Check the GitHub destination and reopen the draft."))?;
    job.verify_access(program, &never)?;
    job.check_branch(&gh, &never)?;
    let token = gh.token(&job.account, &never).map_err(|e| StepFail { text: format!("The branch was not pushed. {}", github::error_text(&e)), retry })?;
    let access = GitHubAccess { gh: gh.program().to_path_buf(), token };
    if job.read_first {
        origin.recheck(git, &tree, &never).map_err(|error| job.stopped(git_message(&error, &tree)))?;
        match git.fetch(&tree.path, &tree.branch, origin.fetch_access(&access), &never) {
            Ok(()) => {
                let (there, here) = (git.origin_branch(&tree.path, &tree.branch, &never), git.local_branch(&tree.path, &tree.branch, &never));
                if let (Ok(Some(there)), Ok(Some(here))) = (there, here)
                    && there == here && here == job.head
                {
                    return Ok(here);
                }
            }
            Err(GitError::NoSuchBranch) => {}
            Err(error) => return Err(StepFail::read_first(format!("It is still not known whether the branch is on GitHub. {}", git_message(&error, &tree)))),
        }
    }
    job.verify_owner()?;
    job.check_base(git, &tree, &never).map_err(|text| job.stopped(text))?;
    push_reviewed_tree(git, &tree, &job.head, origin, &access, &never).map_err(|error| {
        let said = git_message(&error, &tree);
        if error.push_unknown() {
            StepFail::read_first(format!("The push got no answer, so the branch may be on GitHub. {said} The next try looks there first."))
        } else {
            StepFail::again(format!("The branch was not pushed. {said}"))
        }
    })
}

#[derive(Debug, PartialEq, Eq)]
struct Made {
    pull: PullRef,
    /// It was there already.
    found: bool,
    /// It exists, but the session file could not be written.
    unrecorded: bool,
}

/// The draft for a branch that was pushed: looks whether there is one, creates it when there is
/// none, and keeps it in the session file before anything else happens.
fn create_part(program: &Path, sessions: &mut SessionStore, job: &PartJob) -> Result<Made, StepFail> {
    let _claim = claim(sessions, &job.ticket).map_err(StepFail::again)?;
    let tree = claimed_tree(sessions, job)?;
    let repository = tree.github.clone().unwrap_or_default();
    let never = Cancel::new();
    let gh = Gh::new(program.to_path_buf());
    let unread = |said: String| StepFail {
        text: format!("The branch was pushed, but GitHub could not be asked for its pull request, so none was created. {said}"),
        retry: if job.read_first { Retry::ReadFirst } else { Retry::Again },
    };
    let answer = gh.read_pull(&job.account, &PullRead::OfBranch { repo: &repository, branch: &tree.branch }, None, &never).map_err(|e| unread(github::error_text(&e)))?;
    let found = pulls_of_branch(&answer.json, &repository, &tree.branch, now()).map_err(unread)?;
    if answer.truncated || found.iter().filter(|pull| pull.state == PullState::Open).count() > 1 {
        return Err(job.stopped("The branch was pushed. Check its pull requests on GitHub before trying again."));
    }
    let there = found.into_iter().find(|p| p.state != PullState::Closed || !job.closed.contains(&p.number));
    if let Some(number) = job.updating
        && there.as_ref().is_none_or(|pull| pull.number != number)
    {
        return Err(job.stopped("The branch was pushed but its pull request changed. Reopen the preview before creating another draft."));
    }
    let (pull, found) = match there {
        Some(pull) => (pull, true),
        None => {
            job.verify_access(program, &never)?;
            let branch = gh.get(&job.account, &format!("repos/{repository}/branches/{}", tree.branch), &[], &never)
                .map_err(|error| job.stopped(format!("Check the pushed branch before creating the draft. {}", github::error_text(&error))))?;
            if branch.json["name"] != tree.branch || branch.json["commit"]["sha"] != job.head {
                return Err(job.stopped("The branch on GitHub changed after the push. Reopen the draft to review its commits."));
            }
            job.verify_owner()?;
            let request = WriteRequest::CreatePullRequest { repo: repository.clone(), title: job.title.clone(), body: job.body.clone(), head: tree.branch.clone(), base: job.base.clone() };
            let answer = gh.write(&job.account, &request, &never).map_err(|error| {
                if error.write_unknown() {
                    StepFail::read_first(format!("The branch was pushed. Creating the pull request got no answer, so it may be on GitHub. {} The next try looks there first.", github::unanswered_text(&error)))
                } else {
                    StepFail::again(format!("The branch was pushed, but the pull request was not created. {} The next try does not push again.", github::error_text(&error)))
                }
            })?;
            let number = answer.json["number"].as_u64().unwrap_or(0);
            let made = parse_pull(&answer.json, &repository, number, Checks::default(), now());
            let pull = made.map_err(|_| StepFail::read_first("The branch was pushed. The answer about the pull request could not be read, so it may be on GitHub. The next try looks there first."))?.pull;
            (pull, false)
        }
    };
    let unrecorded = record(sessions, &job.session, &job.tree.repository_id, &pull).is_err();
    Ok(Made { pull, found, unrecorded })
}

/// Keeps a pull request in the session file. The claim of the ticket is held by the caller.
fn record(sessions: &mut SessionStore, session: &str, repository_id: &str, pull: &PullRef) -> Result<(), String> {
    sessions.update(session, |s| {
        if let Some(tree) = s.worktrees.iter_mut().find(|t| t.repository_id == repository_id) {
            tree.pull = Some(pull.clone());
        }
    })?;
    Ok(())
}

// ---------- workers: reading ----------

/// An answer that is kept: GitHub answers 304 to its ETag when nothing changed.
#[derive(Clone, Debug)]
struct Kept<T> {
    etag: Option<String>,
    value: T,
}

fn read_kept<T: Clone>(gh: &Gh, account: &str, read: &PullRead, kept: Option<&Kept<T>>, cancel: &Cancel, parse: impl FnOnce(&Response) -> Result<T, String>) -> Result<Kept<T>, GhError> {
    let answer = gh.read_pull(account, read, kept.and_then(|k| k.etag.as_deref()), cancel)?;
    if let Some(kept) = kept.filter(|_| answer.status == 304) {
        return Ok(kept.clone());
    }
    let value = parse(&answer).map_err(|_| GhError::Unreadable)?;
    Ok(Kept { etag: answer.etag, value })
}

/// The two answers about the checks of one commit; `None` in one that the account may not read.
#[derive(Clone, Debug)]
struct KeptChecks {
    sha: String,
    runs: Kept<Option<Value>>,
    status: Kept<Option<Value>>,
}

impl KeptChecks {
    fn checks(&self) -> Checks {
        parse_checks(self.runs.value.as_ref(), self.status.value.as_ref())
    }
}

/// Only what `parse_checks` looks at.
fn slim(answer: &Response, list: &str, fields: &[&str]) -> Option<Value> {
    let items: Vec<Value> = answer.json.get(list)?.as_array()?.iter().map(|item| Value::Object(fields.iter().map(|f| (f.to_string(), item[*f].clone())).collect())).collect();
    Some(json!({"total_count": answer.json["total_count"], list: items}))
}

fn read_checks(gh: &Gh, account: &str, repo: &str, sha: &str, kept: Option<&KeptChecks>, cancel: &Cancel) -> Result<KeptChecks, GhError> {
    let kept = kept.filter(|k| k.sha == sha);
    let allowed = |answer: Result<Kept<Option<Value>>, GhError>| match answer {
        Err(GhError::NoAccess | GhError::Restricted { .. }) => Ok(Kept { etag: None, value: None }),
        other => other,
    };
    Ok(KeptChecks {
        sha: sha.to_string(),
        runs: allowed(read_kept(gh, account, &PullRead::CheckRuns { repo, sha }, kept.map(|k| &k.runs), cancel, |a| Ok(slim(a, "check_runs", &["status", "conclusion"]))))?,
        status: allowed(read_kept(gh, account, &PullRead::Status { repo, sha }, kept.map(|k| &k.status), cancel, |a| Ok(slim(a, "statuses", &["state"]))))?,
    })
}

fn opened_at(item: &Value) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(item["created_at"].as_str()?).ok().map(|t| t.timestamp_millis())
}

/// A worktree by the ids of its session and of its repository.
type TreeKey = (String, String);

/// What was last read about the branch of one worktree.
#[derive(Clone, Debug)]
struct Known {
    account: String,
    /// The pull request that counts for the branch, as the list gives it.
    branch: Kept<Option<(PullDetails, Option<i64>)>>,
    checks: Option<KeptChecks>,
    reviews: Option<Kept<Arc<Vec<PullReview>>>>,
}

#[derive(Clone, Debug)]
struct ReadTree {
    key: TreeKey,
    ticket: String,
    repository: String,
    branch: String,
    path: PathBuf,
    known: Option<Known>,
    pull: Option<PullRef>,
}

#[derive(Debug, Default)]
struct ListRead {
    known: Vec<(TreeKey, Known)>,
    problems: BTreeMap<TreeKey, String>,
    /// The last commit of the worktrees without a pull request.
    heads: BTreeMap<TreeKey, String>,
    /// Tickets whose pull requests changed, and were written to their session.
    changed: BTreeSet<String>,
    accounts: BTreeMap<String, String>,
    /// The read stopped here.
    error: Option<GhError>,
}

/// Errors that are the same for the next repository: the read stops.
fn stops(error: &GhError) -> bool {
    !matches!(error, GhError::NoAccess | GhError::Restricted { .. } | GhError::Refused { .. } | GhError::Unreadable | GhError::MissingScope)
}

fn read_tree(gh: &Gh, readers: &mut Readers, tree: &ReadTree, cancel: &Cancel) -> Result<Known, GhError> {
    let repo = tree.repository.as_str();
    let (account, branch) = readers.read(gh, repo, cancel, |account| {
        let kept = tree.known.as_ref().filter(|k| k.account == account).map(|k| &k.branch);
        read_kept(gh, account, &PullRead::OfBranch { repo, branch: &tree.branch }, kept, cancel, |answer| {
            let Some(first) = pulls_of_branch(&answer.json, repo, &tree.branch, now())?.into_iter().next() else { return Ok(None) };
            let item = answer.json.as_array().into_iter().flatten().find(|item| item["number"].as_u64() == Some(first.number)).ok_or("gone")?;
            Ok(Some((parse_pull(item, repo, first.number, Checks::default(), now())?, opened_at(item))))
        })
    })?;
    let kept = tree.known.as_ref().filter(|k| k.account == account);
    let (mut checks, mut reviews) = (kept.and_then(|k| k.checks.clone()), kept.and_then(|k| k.reviews.clone()));
    if let Some((details, _)) = &branch.value {
        let number = details.pull.number;
        let same_pull = kept.and_then(|k| k.branch.value.as_ref()).is_some_and(|(d, _)| d.pull.number == number);
        // A finished one is read once in a run: nothing is waited for any more.
        if details.pull.state == PullState::Open || checks.is_none() || !same_pull {
            checks = Some(read_checks(gh, &account, repo, &details.pull.head_sha, checks.as_ref(), cancel)?);
            let old = reviews.filter(|_| same_pull);
            reviews = Some(read_kept(gh, &account, &PullRead::Reviews { repo, number }, old.as_ref(), cancel, |a| parse_pull_reviews(&a.json).map(Arc::new))?);
        }
    }
    Ok(Known { account, branch, checks, reviews })
}

/// Reads the pull requests of these worktrees. It never writes to GitHub. What changed is kept
/// in the session files; a session that is in use is left for the next read.
fn read_list(program: &Path, git: Option<&Git>, sessions: &mut SessionStore, trees: &[ReadTree], mut readers: Readers, cancel: &Cancel) -> ListRead {
    let gh = Gh::new(program.to_path_buf());
    let mut read = ListRead::default();
    let mut found = Vec::new();
    for tree in trees {
        match read_tree(&gh, &mut readers, tree, cancel) {
            Ok(known) => {
                match &known.branch.value {
                    Some((details, _)) => found.push((tree, details.pull.clone())),
                    // Not pushed yet: the work is only here.
                    None => drop(git.and_then(|git| git.head(&tree.path, cancel).ok().flatten()).map(|head| read.heads.insert(tree.key.clone(), head))),
                }
                read.known.push((tree.key.clone(), known));
            }
            Err(error) if stops(&error) => {
                read.error = Some(error);
                break;
            }
            Err(error) => drop(read.problems.insert(tree.key.clone(), github::error_text(&error))),
        }
    }
    read.accounts = readers.known;
    for (tree, pull) in found {
        let same_as = |old: &PullRef| old.number == pull.number && old.state == pull.state && old.draft == pull.draft && old.head_sha == pull.head_sha;
        if tree.pull.as_ref().is_some_and(same_as) {
            continue;
        }
        let Ok(_claim) = sessions.claim(&tree.ticket) else { continue };
        if sessions.load().is_err() {
            continue;
        }
        // Something that was written after this was asked is newer.
        let here = sessions.get(&tree.key.0).ok().and_then(|s| s.worktrees.into_iter().find(|t| t.repository_id == tree.key.1));
        let newer = here.as_ref().is_none_or(|t| t.pull.as_ref().is_some_and(|p| p.checked_at > pull.checked_at));
        if !newer && record(sessions, &tree.key.0, &tree.key.1, &pull).is_ok() {
            read.changed.insert(tree.ticket.clone());
        }
    }
    read
}

/// What was read for the pull request on the page, with the ETags for the next read.
#[derive(Clone, Debug)]
struct KeptView {
    account: String,
    repository: String,
    /// The pull request, when it was opened, and its text.
    one: Kept<(PullDetails, Option<i64>, String)>,
    files: Kept<Arc<Diff>>,
    reviews: Kept<Arc<Vec<PullReview>>>,
    checks: KeptChecks,
}

impl KeptView {
    fn view(&self) -> PullView {
        let (details, opened_at, body) = self.one.value.clone();
        PullView { details: PullDetails { checks: self.checks.checks(), ..details }, body, opened_at, diff: self.files.value.clone(), reviews: self.reviews.value.clone(), read_at: now() }
    }
}

fn read_view(program: &Path, repo: &str, number: u64, kept: Option<&KeptView>, readers: &mut Readers, cancel: &Cancel) -> Result<KeptView, GhError> {
    let gh = Gh::new(program.to_path_buf());
    let kept = kept.filter(|k| same(&k.repository, repo) && k.one.value.0.pull.number == number);
    let (account, one) = readers.read(&gh, repo, cancel, |account| {
        let kept = kept.filter(|k| k.account == account).map(|k| &k.one);
        read_kept(&gh, account, &PullRead::One { repo, number }, kept, cancel, |a| {
            Ok((parse_pull(&a.json, repo, number, Checks::default(), now())?, opened_at(&a.json), shown_text(a.json["body"].as_str().unwrap_or_default())))
        })
    })?;
    let kept = kept.filter(|k| k.account == account);
    let checks = read_checks(&gh, &account, repo, &one.value.0.pull.head_sha, kept.map(|k| &k.checks), cancel)?;
    let files = read_kept(&gh, &account, &PullRead::Files { repo, number }, kept.map(|k| &k.files), cancel, |a| parse_files(&a.json, !a.truncated).map(Arc::new))?;
    let reviews = read_kept(&gh, &account, &PullRead::Reviews { repo, number }, kept.map(|k| &k.reviews), cancel, |a| parse_pull_reviews(&a.json).map(Arc::new))?;
    Ok(KeptView { account, repository: repo.to_string(), one, files, reviews, checks })
}

/// The committed changes of a worktree, as git says them.
fn read_changes(git: &Git, tree: &SessionTree, cancel: &Cancel) -> Result<LocalRead, GitError> {
    let work = tree_work(git, tree, cancel)?;
    let patch = git.patch(&tree.path, &work.changes(), cancel)?;
    let mut diff = parse_diff(patch.text.as_bytes());
    diff.cut |= patch.cut;
    Ok(LocalRead { head: work.head.clone(), diff: Arc::new(diff), uncommitted: work.status.changed.len() + work.status.untracked.len(), read_at: now() })
}

// ---------- workers: the review ----------

/// One run of a CLI that reviews. It may read `folder` and nothing else of the work.
pub struct ReviewJob {
    /// `claude` or `codex`.
    pub cli: &'static str,
    pub program: PathBuf,
    pub folder: PathBuf,
    pub timeout: Duration,
    pub output_max: usize,
}

/// Runs the CLI without a window and returns the text of its answer, or one sentence. When it
/// returns, the CLI and everything it started have ended. (Tests give another function.)
type RunReview<'a> = dyn Fn(&ReviewJob, &Cancel) -> Result<String, String> + 'a;

/// The runner of `commit-bird-term`. It has a cancel of its own, which follows ours.
fn run_headless(job: &ReviewJob, cancel: &Cancel) -> Result<String, String> {
    struct Ended<'a>(&'a AtomicBool);
    impl Drop for Ended<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let Some((_, kind)) = CLIS.iter().find(|(id, _)| *id == job.cli) else { return Err("This AI tool is not known.".into()) };
    let run = commit_bird_term::HeadlessRun { cli: job.program.clone(), kind: *kind, cwd: job.folder.clone(), timeout: job.timeout, output_limit: job.output_max };
    let (stop, ended) = (commit_bird_term::Cancel::new(), AtomicBool::new(false));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !ended.load(Ordering::SeqCst) {
                if cancel.is_cancelled() {
                    return stop.cancel();
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let _ended = Ended(&ended);
        run.run(&stop).map_err(|error| error.to_string())
    })
}

const CLIS: [(&str, commit_bird_term::Cli); 2] = [("claude", commit_bird_term::Cli::ClaudeCode), ("codex", commit_bird_term::Cli::Codex)];

/// The CLIs on this PC, by id. Only looks at files.
fn find_clis() -> Vec<(&'static str, PathBuf)> {
    CLIS.iter().filter_map(|(id, cli)| Some((*id, commit_bird_term::find_cli(*cli)?))).collect()
}

struct ReviewInputs {
    ticket: Ticket,
    trees: Vec<SessionTree>,
    reviewer: &'static str,
    author: Option<String>,
    cli: PathBuf,
    data: PathBuf,
}

#[derive(Debug)]
struct Reviewed {
    review: Review,
    /// Findings that were not about this change.
    dropped: usize,
    /// Repositories that got a new commit while the review ran.
    moved: Vec<String>,
}

/// The patch of files that GitHub gives, in the form of `git diff`.
fn patch_of_files(answer: &Response) -> Vec<u8> {
    let quoted = |side: &str, path: &str| {
        let plain = !path.chars().any(|c| c.is_control() || matches!(c, '"' | '\\'));
        if plain { format!("{side}{path}") } else { format!("\"{side}{}\"", path.replace('\\', "\\\\").replace('"', "\\\"").chars().map(|c| if c.is_control() { '?' } else { c }).collect::<String>()) }
    };
    let mut out = String::new();
    for file in answer.json.as_array().into_iter().flatten() {
        let Some(path) = file["filename"].as_str() else { continue };
        let old = file["previous_filename"].as_str().unwrap_or(path);
        let status = file["status"].as_str().unwrap_or("");
        let (a, b) = (quoted("a/", old), quoted("b/", path));
        out.push_str(&format!("diff --git {a} {b}\n"));
        match status {
            "added" => out.push_str("new file mode 100644\n"),
            "removed" => out.push_str("deleted file mode 100644\n"),
            "renamed" => out.push_str(&format!("rename from {}\nrename to {}\n", quoted("", old), quoted("", path))),
            _ => {}
        }
        match file["patch"].as_str() {
            Some(patch) => {
                let from = if status == "added" { "/dev/null".into() } else { a };
                let to = if status == "removed" { "/dev/null".into() } else { b };
                out.push_str(&format!("--- {from}\n+++ {to}\n{patch}\n"));
            }
            None if status != "renamed" => out.push_str(&format!("Binary files {a} and {b} differ\n")),
            None => {}
        }
    }
    out.into_bytes()
}

/// The commit that counts for a repository, and the branch it goes into: of its pull request
/// when it has one, else the last commit of the worktree.
fn head_now(gh: Option<&Gh>, readers: &mut Readers, git: &Git, tree: &SessionTree, cancel: &Cancel) -> Result<(String, String), String> {
    let Some(pull) = &tree.pull else {
        let head = git.head(&tree.path, cancel).map_err(|e| git_message(&e, tree))?;
        return Ok((head.ok_or("There is no commit.")?, tree.base_branch.clone()));
    };
    if pull.state != PullState::Open {
        return Ok((pull.head_sha.clone(), tree.base_branch.clone()));
    }
    let gh = gh.ok_or_else(|| github::error_text(&GhError::NotInstalled))?;
    let read = PullRead::One { repo: &pull.repository, number: pull.number };
    let (_, answer) = readers.read(gh, &pull.repository, cancel, |account| gh.read_pull(account, &read, None, cancel)).map_err(|e| github::error_text(&e))?;
    let details = parse_pull(&answer.json, &pull.repository, pull.number, Checks::default(), now())?;
    Ok((details.pull.head_sha, details.base))
}

/// The change of one repository for the reviewer. From git when it has the commit, and else, for
/// a branch that somebody else pushed to, from GitHub.
fn review_diff(gh: Option<&Gh>, readers: &mut Readers, git: &Git, tree: &SessionTree, name: &str, cancel: &Cancel) -> Result<ReviewDiff, String> {
    let (head, base) = head_now(gh, readers, git, tree, cancel)?;
    let of = |patch: Vec<u8>| ReviewDiff { repository: name.to_string(), head_sha: head.clone(), patch };
    // The commits are also in the original repository when the worktree is gone.
    let folder = if tree.is_on_disk() { &tree.path } else { &tree.original };
    let local = || -> Result<Vec<u8>, GitError> {
        let tip = git.origin_branch(folder, &base, cancel)?.unwrap_or_else(|| tree.base_commit.clone());
        let from = git.merge_base(folder, &tip, &head, cancel)?.unwrap_or_else(|| tree.base_commit.clone());
        Ok(git.patch(folder, &Changes::Between { from, to: head.clone() }, cancel)?.text.into_bytes())
    };
    let error = match local() {
        Ok(patch) => return Ok(of(patch)),
        Err(error) => error,
    };
    let (Some(pull), Some(gh)) = (&tree.pull, gh) else { return Err(git_message(&error, tree)) };
    let read = PullRead::Files { repo: &pull.repository, number: pull.number };
    let (_, answer) = readers.read(gh, &pull.repository, cancel, |account| gh.read_pull(account, &read, None, cancel)).map_err(|e| github::error_text(&e))?;
    if answer.truncated {
        return Err("The pull request has more files than can be read.".into());
    }
    Ok(of(patch_of_files(&answer)))
}

/// The whole run: the diffs into an own folder, the CLI, its answer, and whether the code moved
/// meanwhile. The folder is gone when this returns. `paused`: Meeting focus is on, so GitHub is
/// not asked again after the run; the next read finds out.
fn review(program: Option<&Path>, git: &Git, mut readers: Readers, input: &ReviewInputs, run: &RunReview, paused: &AtomicBool, cancel: &Cancel) -> Result<Reviewed, String> {
    let gh = program.map(|p| Gh::new(p.to_path_buf()));
    let names = tree_names(&input.trees);
    let mut diffs = Vec::new();
    for (tree, name) in input.trees.iter().zip(&names) {
        let diff = review_diff(gh.as_ref(), &mut readers, git, tree, name, cancel).map_err(|said| format!("The changes of {name} could not be read. {said}"))?;
        diffs.push(diff);
    }
    let files = review_files(&input.ticket, &diffs)?;
    drop(diffs);
    let answer = {
        let folder = ReviewFiles::new(&input.data, &files.files)
            .map_err(|_| "Could not prepare the private review folder. Check disk space and try again.")?;
        if cancel.is_cancelled() {
            return Err("The review was stopped.".into());
        }
        let job = ReviewJob { cli: input.reviewer, program: input.cli.clone(), folder: folder.path().to_owned(), timeout: REVIEW_TIMEOUT, output_max: REVIEW_OUTPUT_MAX };
        run(&job, cancel).map_err(|said| github::bounded(&without_paths(&said)))?
    };
    let parsed = parse_review(&answer, &files.scope).map_err(|said| github::bounded(&said))?;
    let dropped = parsed.dropped;
    let review = Review::new(&input.ticket.id, input.reviewer, input.author.as_deref(), &files.scope, parsed);
    let mut moved = Vec::new();
    for (tree, name) in input.trees.iter().zip(&names) {
        let on_github = tree.pull.as_ref().is_some_and(|p| p.state == PullState::Open);
        if on_github && paused.load(Ordering::SeqCst) {
            continue;
        }
        if head_now(gh.as_ref(), &mut readers, git, tree, cancel).is_ok_and(|(head, _)| review.head_of(name) != Some(head.as_str())) {
            moved.push(name.clone());
        }
    }
    Ok(Reviewed { review, dropped, moved })
}

// ---------- workers: the comment ----------

#[derive(Debug, PartialEq, Eq)]
enum Posted {
    Sent,
    /// An earlier press had arrived after all.
    WasThere,
}

/// The review belongs to a particular checkout and owner, even if
/// another signed-in account sees a repository with the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CommentTarget {
    owner: Workspace,
    session: String,
    ticket: String,
    repository_id: String,
    branch: String,
}

impl CommentTarget {
    fn new(owner: Workspace, session: &CodeSession, tree: &SessionTree) -> Self {
        Self {
            owner,
            session: session.id.clone(),
            ticket: session.ticket_id.clone(),
            repository_id: tree.repository_id.clone(),
            branch: tree.branch.clone(),
        }
    }

    fn verify(&self, job: &PostJob) -> Result<(), String> {
        verify_owner(&job.owners, Some(&self.owner), &job.account)?;
        let mut sessions = job.sessions.clone();
        sessions.load().map_err(|_| "Check the saved session before posting the review.")?;
        let all = sessions.list();
        let linked = session_of(&all, &self.ticket)
            .filter(|session| session.id == self.session && session.workspace == self.owner.id)
            .and_then(|session| session.worktrees.iter().find(|tree| tree.repository_id == self.repository_id))
            .is_some_and(|tree| {
                tree.branch == self.branch
                    && tree.github.as_deref().is_some_and(|repo| same(repo, &job.pull.repository))
                    && tree.pull.as_ref().is_some_and(|pull| pull.number == job.pull.number && same(&pull.repository, &job.pull.repository))
            });
        if linked { Ok(()) } else { Err("The session or pull request changed. Refresh the ticket and reopen the review.".into()) }
    }
}

struct PostJob {
    target: CommentTarget,
    owners: WorkspaceStore,
    sessions: SessionStore,
    pull: PullRef,
    commit: String,
    account: String,
    text: String,
    sent: Vec<String>,
}

/// Posts the comment. It looks first: at the commit the pull request has now, and whether an
/// earlier press without an answer arrived.
fn post_comment(program: &Path, job: &PostJob) -> Result<Posted, StepFail> {
    let gh = Gh::new(program.to_path_buf());
    let never = Cancel::new();
    let (repo, number) = (job.pull.repository.as_str(), job.pull.number);
    let retry = if job.sent.is_empty() { Retry::Again } else { Retry::ReadFirst };
    let unread = |said: String| StepFail { text: format!("Nothing was posted, because the pull request could not be read. {said}"), retry };
    let _claim = claim(&job.sessions, &job.target.ticket).map_err(StepFail::again)?;
    job.target.verify(job).map_err(StepFail::again)?;
    let answer = gh.read_pull(&job.account, &PullRead::Reviews { repo, number }, None, &never).map_err(|e| unread(github::error_text(&e)))?;
    // The page has a display limit. A retry must also find a matching
    // comment farther down the list, and only one by this account counts.
    let rows = answer.json.as_array().ok_or_else(|| unread("Refresh the pull request and try again.".into()))?;
    for batch in rows.chunks(commit_bird_core::workbench::pulls::REVIEWS_MAX) {
        let mut there = parse_pull_reviews(&Value::Array(batch.to_vec())).map_err(unread)?;
        there.retain(|review| same(&review.author, &job.account) && review.state == ReviewState::Commented);
        if job.sent.iter().chain([&job.text]).any(|text| already_posted(&there, &job.commit, text)) {
            return Ok(Posted::WasThere);
        }
    }
    if answer.truncated {
        return Err(unread("The list of existing reviews is incomplete. Check GitHub before posting.".into()));
    }
    let row = github::repository(program, &job.account, repo, &never).map_err(|e| unread(github::error_text(&e)))?;
    if row.role == RepositoryRole::None || !same(&row.full_name, repo) || row.public.is_none() {
        return Err(StepFail::again("Check access to the original repository before posting the review."));
    }
    let answer = gh.read_pull(&job.account, &PullRead::One { repo, number }, None, &never).map_err(|e| unread(github::error_text(&e)))?;
    let current = parse_pull(&answer.json, repo, number, Checks::default(), now()).map_err(unread)?;
    if current.pull.head_sha != job.commit {
        return Err(StepFail::again("The pull request has newer commits than the review. Nothing was posted. Review it again."));
    }
    if current.pull.state != PullState::Open || current.branch != job.target.branch
        || ["head", "base"].iter().any(|side| answer.json[*side]["repo"]["full_name"].as_str().is_none_or(|name| !same(name, repo)))
    {
        return Err(StepFail::again("The pull request closed or its target changed. Refresh it before posting."));
    }
    job.target.verify(job).map_err(StepFail::again)?;
    let request = WriteRequest::ReviewPullRequest { repo: repo.to_string(), number, commit: job.commit.clone(), body: job.text.clone() };
    match gh.write(&job.account, &request, &never) {
        Ok(_) => Ok(Posted::Sent),
        Err(error) if error.write_unknown() => Err(StepFail::read_first(format!("The comment got no answer, so it may be on the pull request. {} The next press looks there first.", github::unanswered_text(&error)))),
        Err(error) => Err(StepFail::again(format!("The comment was not posted. {}", github::error_text(&error)))),
    }
}

// ---------- the services ----------

/// The runner of this part, apart from the one of the Board, and what it remembers of GitHub.
#[derive(Default)]
pub(super) struct PullServices {
    /// What runs, with a number: an answer that a newer read replaced is dropped.
    lanes: BTreeMap<PullWork, (u64, Cancel)>,
    count: u64,
    /// The repositories that are still to be sent after the one that runs.
    queue: VecDeque<String>,
    known: HashMap<TreeKey, Known>,
    heads: BTreeMap<TreeKey, String>,
    problems: BTreeMap<TreeKey, String>,
    /// Lower-case `owner/name` to the login that can see it, in Personal.
    accounts: BTreeMap<String, String>,
    view: Option<Arc<KeptView>>,
    /// `None` until it was looked for.
    clis: Option<Vec<(&'static str, PathBuf)>>,
    /// Meeting focus is on: a review that runs does not ask GitHub again.
    paused: Arc<AtomicBool>,
    /// Moves of shared tickets that were pressed and wait for GitHub to be free.
    pending: BTreeMap<String, TicketStatus>,
    page_open: bool,
    polling: bool,
    last_read: u64,
    backoff_until: u64,
}

fn is_write(work: PullWork) -> bool {
    matches!(work, PullWork::Create | PullWork::Post)
}

impl Drop for PullServices {
    /// The app ends: what only reads, and a review, end with it.
    fn drop(&mut self) {
        self.stop(|work| !is_write(work));
    }
}

impl PullServices {
    fn begin(&mut self, work: PullWork) -> (u64, Cancel) {
        self.count += 1;
        let cancel = Cancel::new();
        if let Some((_, old)) = self.lanes.insert(work, (self.count, cancel.clone())) {
            old.cancel();
        }
        (self.count, cancel)
    }

    /// False when a newer one of the same kind runs.
    fn end(&mut self, work: PullWork, number: u64) -> bool {
        let current = self.lanes.get(&work).is_some_and(|(running, _)| *running == number);
        if current {
            self.lanes.remove(&work);
        }
        current
    }

    fn stop(&self, stops: impl Fn(PullWork) -> bool) {
        self.lanes.iter().filter(|(work, _)| stops(**work)).for_each(|(_, (_, cancel))| cancel.cancel());
    }
}

/// Git for this part. In an automated run it sees nothing of the person: the data folder is its
/// home.
fn git_here(data: &Path) -> Result<Git, String> {
    let program = Git::find().ok_or_else(|| GitError::NotInstalled.message())?;
    let git = Git::new(program);
    Ok(if std::env::var_os("COMMIT_BIRD_DATA_DIR").is_some() { git.isolated(data) } else { git })
}

fn poll_interval() -> u64 {
    let automation = std::env::var_os("COMMIT_BIRD_AUTOMATION").is_some();
    let wanted = automation.then(|| std::env::var("COMMIT_BIRD_PULLS_POLL_MS").ok()?.parse::<u64>().ok()).flatten();
    wanted.map_or(POLL_MS, |ms| ms.max(200))
}

/// The session a ticket is shown with: the open one, else the newest.
fn session_of<'a>(sessions: &'a [CodeSession], ticket: &str) -> Option<&'a CodeSession> {
    sessions.iter().filter(|s| s.ticket_id == ticket).max_by_key(|s| (!s.closed, s.created_at))
}

/// The Change repositories of a ticket for `ticket_progress`. One that has no worktree yet
/// counts as missing.
fn change_repositories(ticket: &Ticket, session: &CodeSession, name_of: impl Fn(&str) -> Option<String>) -> Vec<ChangeRepository> {
    let change = change_ids(ticket);
    let trees: Vec<&SessionTree> = session.worktrees.iter().filter(|t| counts(t, &change)).collect();
    let names = tree_names(trees.iter().copied());
    let mut all: Vec<ChangeRepository> = trees
        .iter()
        .zip(names)
        .map(|(t, repository)| ChangeRepository { repository, github: t.github.clone(), branch: t.branch.clone(), no_change: t.no_change, pull: t.pull.clone() })
        .collect();
    for id in change.iter().filter(|id| !session.worktrees.iter().any(|t| &t.repository_id == *id)) {
        all.push(ChangeRepository { repository: name_of(id).unwrap_or_else(|| "A repository of the ticket".into()), ..Default::default() });
    }
    all
}

/// The worktrees a review is about: every Change repository, also one without changes, except
/// one that is marked and has no pull request.
pub(super) fn review_trees(ticket: &Ticket, session: &CodeSession) -> Vec<SessionTree> {
    let change = change_ids(ticket);
    session.worktrees.iter().filter(|t| counts(t, &change) && !(t.no_change && t.pull.is_none())).cloned().collect()
}

/// The CLI for a review: the one from Settings when it did not write the code, else another.
fn choose_reviewer(author: Option<&str>, wanted: Option<&str>, installed: &[&str]) -> Result<&'static str, String> {
    let wanted = wanted.and_then(cli_id).filter(|id| installed.contains(id));
    wanted.and_then(|id| reviewer_for(author, &[id]).ok()).map_or_else(|| reviewer_for(author, installed), Ok)
}

impl WorkbenchServices {
    /// The state of this part from the stores and from what was read. Called by `publish`.
    pub(super) fn publish_pulls(&self, state: &mut WorkbenchState) {
        let p = &self.pulls;
        let sessions = state.code.sessions.clone();
        let tickets = state.all_tickets.clone();
        let active = state.active_workspace.clone();
        let installed: Option<Vec<&str>> = p.clis.as_ref().map(|found| found.iter().map(|(id, _)| *id).collect());
        let (mut by_ticket, mut reviewer, mut stale) = (BTreeMap::new(), BTreeMap::new(), BTreeSet::new());
        for ticket in tickets.iter() {
            let Some(session) = session_of(&sessions, &ticket.id) else { continue };
            let progress = ticket_progress(&change_repositories(ticket, session, |id| state.repository_name(id).map(one_line)));
            let offer = status_step(ticket.status, ticket.is_shared(), progress.progress).map(|step| match step {
                StatusStep::Move(to) | StatusStep::Offer(to) => to,
            });
            by_ticket.insert(ticket.id.clone(), TicketPulls { progress: progress.progress, notes: progress.notes, offer, moving: p.pending.contains_key(&ticket.id) });
            if let Some(installed) = &installed {
                reviewer.insert(ticket.id.clone(), choose_reviewer(session.author_cli.as_deref(), self.settings.review_cli.as_deref(), installed));
            }
            let trees = review_trees(ticket, session);
            let head = |tree: &SessionTree| tree.pull.as_ref().map(|pull| pull.head_sha.clone()).or_else(|| p.heads.get(&(session.id.clone(), tree.repository_id.clone())).cloned());
            let heads: Option<Vec<(String, String)>> = trees.iter().zip(tree_names(&trees)).map(|(tree, name)| Some((name, head(tree)?))).collect();
            // A head that was not read yet says nothing about a review.
            if let Some(heads) = heads {
                stale.extend(state.pulls.reviews.iter().filter(|r| r.ticket_id == ticket.id && r.out_of_date(&heads)).map(|r| r.id.clone()));
            }
        }
        let mut rows: Vec<PullRow> = Vec::new();
        for session in sessions.iter().filter(|s| s.workspace == active) {
            let title = tickets.iter().find(|t| t.id == session.ticket_id).map(|t| one_line(&t.title)).unwrap_or_default();
            for (tree, name) in session.worktrees.iter().zip(tree_names(&session.worktrees)) {
                let Some(pull) = &tree.pull else { continue };
                let key = (session.id.clone(), tree.repository_id.clone());
                let known = p.known.get(&key).filter(|k| k.branch.value.as_ref().is_some_and(|(d, _)| d.pull.number == pull.number));
                let read = known.and_then(|k| k.branch.value.as_ref());
                rows.push(PullRow {
                    ticket: session.ticket_id.clone(),
                    ticket_number: session.ticket_number,
                    ticket_title: title.clone(),
                    name,
                    title: read.map(|(d, _)| d.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| title.clone()),
                    branch: tree.branch.clone(),
                    checks: known.and_then(|k| k.checks.as_ref()).map(KeptChecks::checks),
                    review: known.and_then(|k| k.reviews.as_ref()).map(|r| review_line(&r.value)),
                    opened_at: read.and_then(|(_, at)| *at),
                    problem: p.problems.get(&key).cloned(),
                    pull: pull.clone(),
                });
            }
        }
        rows.sort_by(|a, b| b.ticket_number.cmp(&a.ticket_number).then_with(|| a.name.cmp(&b.name)));
        let s = &mut state.pulls;
        (s.tickets, s.reviewer, s.stale, s.list) = (by_ticket, reviewer, stale, Arc::new(rows));
        // What names a ticket or a review that is gone closes.
        if s.create.as_ref().is_some_and(|d| !d.running && !tickets.iter().any(|t| t.id == d.ticket)) {
            s.create = None;
        }
        if s.post.as_ref().is_some_and(|d| !d.sending && !s.reviews.iter().any(|r| r.id == d.review)) {
            s.post = None;
        }
    }

    /// Reads the session files again after a worker wrote one.
    fn reload_sessions(&mut self, state: &mut WorkbenchState) {
        if let Err(error) = self.sessions.load() {
            state.pulls.fail(PullSpot::List, format!("The code sessions could not be read. {error}"));
        }
        self.publish(state);
    }
}

// ---------- the store: what runs ----------

impl Store {
    fn pulls(&mut self) -> &mut PullsState {
        &mut self.state.workbench.pulls
    }

    fn pulls_changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(StoreEvent::WorkbenchChanged);
        cx.notify();
    }

    /// An error beside its place, and as a message.
    fn pull_failed(&mut self, spot: PullSpot, text: String, cx: &mut Context<Self>) {
        self.pulls().fail(spot, text.clone());
        self.workbench_message(Message::error(text), cx);
        self.pulls_changed(cx);
    }

    /// Runs `job` on the workbench runtime. Nothing starts during Meeting focus, and only one
    /// write at a time. A read replaces the same read that still runs. False when nothing
    /// started.
    fn pull_start<T: Send + 'static>(&mut self, work: PullWork, job: impl FnOnce(&Cancel) -> T + Send + 'static, done: impl FnOnce(&mut Store, T, &mut Context<Store>) + 'static, cx: &mut Context<Self>) -> bool {
        if self.state.work_locked() { return false; }
        if self.state.focus_active() {
            self.workbench_message(Message::info(FOCUS_WAITS), cx);
            return false;
        }
        let Some(w) = self.workbench.as_mut() else { return false };
        if is_write(work) && w.pulls.lanes.keys().any(|work| is_write(*work)) {
            self.workbench_message(Message::error(ONE_WRITE), cx);
            return false;
        }
        let (number, cancel) = w.pulls.begin(work);
        let running = w.runtime().spawn_blocking(move || job(&cancel));
        self.pulls().work.insert(work);
        self.pulls_changed(cx);
        cx.spawn(async move |this, cx| {
            let result = running.await;
            let _ = this.update(cx, |store, cx| {
                if !store.workbench.as_mut().is_some_and(|w| w.pulls.end(work, number)) {
                    return;
                }
                store.pulls().work.remove(&work);
                match result {
                    Ok(value) => done(store, value, cx),
                    Err(_) => store.pull_broke(work, cx),
                }
                store.pulls_changed(cx);
            });
        })
        .detach();
        true
    }

    /// A worker ended without an answer. Nothing stays "running".
    fn pull_broke(&mut self, work: PullWork, cx: &mut Context<Self>) {
        let text = "This stopped because of an error in the app. Try again.".to_string();
        let spot = match work {
            PullWork::Preview => {
                if let Some(preview) = self.pulls().create.as_mut().and_then(|d| d.preview.as_mut()) {
                    preview.read = Some(Err(text));
                }
                return;
            }
            PullWork::Check | PullWork::Create => {
                if let Some(w) = self.workbench.as_mut() {
                    w.pulls.queue.clear();
                }
                if let Some(dialog) = self.pulls().create.as_mut() {
                    (dialog.checking, dialog.running) = (false, false);
                    for part in dialog.parts.iter_mut().filter(|p| matches!(p.step, CreateStep::Pushing | CreateStep::Creating)) {
                        part.step = CreateStep::Failed { text: text.clone(), retry: Retry::ReadFirst };
                    }
                }
                PullSpot::Create
            }
            PullWork::List => PullSpot::List,
            PullWork::Details | PullWork::Changes => PullSpot::Details,
            PullWork::Review => {
                self.pulls().review_run = None;
                PullSpot::Review
            }
            PullWork::Post => {
                if let Some(dialog) = self.pulls().post.as_mut() {
                    dialog.sending = false;
                    dialog.sent.push(dialog.text.clone());
                }
                PullSpot::Post
            }
        };
        self.pull_failed(spot, text, cx);
    }

    /// The program of GitHub, or the error for `spot`.
    fn pull_program(&mut self, spot: PullSpot, cx: &mut Context<Self>) -> Option<PathBuf> {
        let program = self.workbench.as_ref().and_then(|w| w.gh_program.clone());
        if program.is_none() {
            self.pull_failed(spot, github::error_text(&GhError::NotInstalled), cx);
        }
        program
    }

    /// The account that reads in a workspace: its own, or in Personal the ones of the CLI.
    fn readers(&self, workspace: &str) -> Readers {
        let account = self.state.workbench.workspaces.iter().find(|w| w.id == workspace).and_then(|w| w.account.clone());
        Readers::new(account, self.workbench.as_ref().map(|w| w.pulls.accounts.clone()).unwrap_or_default())
    }

    fn pull_ticket(&self, id: &str) -> Option<Ticket> {
        self.state.workbench.all_tickets.iter().find(|t| t.id == id).cloned()
    }

    /// Called after every change of the store (see `sync_focus`). It notices that the page was
    /// opened, that Meeting focus started, and that GitHub is free for a move that waits.
    pub(super) fn sync_pulls(&mut self, cx: &mut Context<Self>) {
        let focus = self.state.focus_active();
        let on_page = self.state.page == Page::Pulls && !focus;
        let Some(w) = self.workbench.as_mut() else { return };
        let mut left = Vec::new();
        if w.pulls.paused.swap(focus, Ordering::SeqCst) != focus && focus {
            w.pulls.stop(PullWork::is_read);
            // A move that waits is a write that did not start. The end of Meeting focus is no
            // press, so it is not sent then: the step is offered again.
            left = std::mem::take(&mut w.pulls.pending).into_iter().collect();
        }
        let opened = on_page && !w.pulls.page_open;
        w.pulls.page_open = on_page;
        if opened {
            self.read_pulls(false, cx);
            self.ensure_pull_poll(cx);
        }
        for (ticket, to) in left {
            self.move_left(&ticket, to, cx);
        }
        self.drain_moves(cx);
    }

    /// Meeting focus came before the move of a shared ticket: it stays offered for a new press.
    fn move_left(&mut self, ticket: &str, to: TicketStatus, cx: &mut Context<Self>) {
        if let Some(t) = self.pulls().tickets.get_mut(ticket) {
            t.moving = false;
        }
        if let Some(ticket) = self.pull_ticket(ticket) {
            self.workbench_message(Message::info(format!("Ticket #{} was not moved to {} because Meeting focus started. Move it there when it ends.", ticket.number, to.label())), cx);
        }
        self.pulls_changed(cx);
    }

    /// Writes the moves that were pressed, one at a time, as soon as no other call of the Board
    /// runs. It only starts what is still the right step.
    fn drain_moves(&mut self, cx: &mut Context<Self>) {
        if self.state.focus_active() || self.state.workbench.github.work.is_some() {
            return;
        }
        let Some((id, status)) = self.workbench.as_mut().and_then(|w| w.pulls.pending.pop_first()) else { return };
        let right = self.pulls().tickets.get_mut(&id).is_some_and(|t| {
            t.moving = false;
            t.offer == Some(status)
        });
        if right {
            self.workbench_action(WorkbenchAction::MoveTicket { id, status }, cx);
        }
    }
}

// ---------- the store: creating ----------

impl Store {
    pub(super) fn pull_action(&mut self, action: PullAction, cx: &mut Context<Self>) {
        if self.pulls().create.as_ref().is_some_and(|d| d.preview.is_some())
            && !matches!(action, PullAction::ClosePreview | PullAction::CloseCreate) {
            return;
        }
        match action {
            PullAction::PreviewDraft(repository) => self.preview_draft(&repository, cx),
            PullAction::ClosePreview => {
                self.stop_pulls(|work| work == PullWork::Preview);
                if let Some(dialog) = self.pulls().create.as_mut() {
                    dialog.preview = None;
                }
                self.pulls_changed(cx);
            }
            PullAction::OpenCreate(ticket) => self.open_create(&ticket, cx),
            PullAction::SetOption { option, on } => self.edit_create(cx, |d, ticket| d.set_option(ticket, option, on)),
            PullAction::SetTitle(text) => self.edit_create(cx, |d, _| d.title = one_line(&text).chars().take(PULL_TITLE_MAX).collect()),
            PullAction::SetBody { repository, text } => self.edit_create(cx, |d, ticket| d.set_body(ticket, &repository, &text)),
            PullAction::SetBase { repository, base } => self.set_base(&repository, &base, cx),
            PullAction::SetAccount(account) => self.set_account(account, cx),
            PullAction::Understood { repository, on } => self.edit_create(cx, |d, _| d.acknowledge(&repository, on)),
            PullAction::ConfirmCreate => self.confirm_create(cx),
            PullAction::RetryCreate(repository) => self.retry_create(&repository, cx),
            PullAction::CloseCreate => {
                if self.pulls().create.as_ref().is_some_and(|d| d.running) {
                    return self.workbench_message(Message::info(ONE_WRITE), cx);
                }
                self.stop_pulls(|work| matches!(work, PullWork::Check | PullWork::Preview));
                self.pulls().create = None;
                self.pulls().errors.remove(&PullSpot::Create);
                self.pulls_changed(cx);
            }
            PullAction::Refresh => {
                self.read_pulls(true, cx);
                self.ensure_pull_poll(cx);
            }
            PullAction::SetFilter(filter) => {
                self.pulls().filter = filter;
                self.pulls_changed(cx);
            }
            PullAction::Open { repository, number } => self.open_pull(&repository, number, cx),
            PullAction::OpenChanges { ticket, repository } => self.open_changes(&ticket, &repository, cx),
            PullAction::CloseOpen => {
                self.stop_pulls(|work| matches!(work, PullWork::Details | PullWork::Changes));
                let s = self.pulls();
                (s.open, s.details, s.changes) = (None, None, None);
                s.errors.remove(&PullSpot::Details);
                self.pulls_changed(cx);
            }
            PullAction::StartReview(ticket) => self.start_review(ticket, cx),
            PullAction::ReadReview(ticket) => self.read_review(&ticket, cx),
            PullAction::CancelReview => {
                self.stop_pulls(|work| work == PullWork::Review);
                if let Some(run) = self.pulls().review_run.as_mut() {
                    run.cancelling = true;
                }
                self.pulls_changed(cx);
            }
            PullAction::OpenPost { review, repository } => self.open_post(&review, &repository, cx),
            PullAction::SetPostText(text) => {
                if let Some(dialog) = self.pulls().post.as_mut().filter(|d| !d.sending) {
                    dialog.text = typed(&text);
                }
                self.pulls_changed(cx);
            }
            PullAction::ConfirmPost => self.confirm_post(cx),
            PullAction::ClosePost => {
                if self.pulls().post.as_ref().is_some_and(|d| d.sending) {
                    return self.workbench_message(Message::info(ONE_WRITE), cx);
                }
                self.pulls().post = None;
                self.pulls().errors.remove(&PullSpot::Post);
                self.pulls_changed(cx);
            }
            PullAction::DeleteReview(id) => {
                let ticket = self.pulls().reviews.iter().find(|r| r.id == id).map(|r| r.ticket_id.clone());
                let Some(w) = self.workbench.as_mut() else { return };
                let deleted = w.reviews.delete(&id);
                w.publish(&mut self.state.workbench);
                match deleted {
                    Ok(()) => self.workbench_message(Message::info("Review deleted here. A comment that was posted stays on GitHub."), cx),
                    Err(error) => {
                        self.pulls().review_failed = ticket;
                        self.pull_failed(PullSpot::Review, error, cx)
                    }
                }
                self.pulls_changed(cx);
            }
            PullAction::AcceptDone(ticket) => {
                let shared = self.pull_ticket(&ticket).is_some_and(|t| t.is_shared());
                match self.pulls().tickets.get(&ticket).and_then(|t| t.offer) {
                    Some(_) if shared && self.state.focus_active() => self.workbench_message(Message::info(FOCUS_WAITS), cx),
                    Some(to) => self.take_step(&ticket, to, cx),
                    None => self.workbench_message(Message::error("The pull requests of this ticket do not finish a step now. Refresh first."), cx),
                }
            }
            PullAction::CopyLink { repository, number } => match self.pulls().row(&repository, number).map(|row| row.pull.url()) {
                Some(link) => {
                    crate::clipboard::copy(link.clone(), cx);
                    self.pulls().copied = Some(link);
                    self.workbench_message(Message::info("Link copied. Paste it in your browser."), cx);
                }
                None => self.workbench_message(Message::error(NOT_LISTED), cx),
            },
        }
    }

    fn stop_pulls(&self, stops: impl Fn(PullWork) -> bool) {
        if let Some(w) = self.workbench.as_ref() {
            w.pulls.stop(stops);
        }
    }

    /// A preview has its own cancellable read. Closing it preserves the draft
    /// fields and cannot start a push or replace the diff on the Pulls page.
    fn preview_draft(&mut self, repository: &str, cx: &mut Context<Self>) {
        let Some(dialog) = self.pulls().create.as_ref().filter(|d| !d.running && !d.checking) else { return };
        let Some(preview) = dialog.part(repository).filter(|p| p.can_preview()).map(CreatePart::preview) else { return };
        let Some((_, data, mut sessions, job)) = self.part_job(repository, false) else { return };
        if self.pull_start(
            PullWork::Preview,
            move |cancel| {
                let result = git_here(&data).and_then(|git| draft_diff(&git, &mut sessions, &job, cancel));
                (result, cancel.is_cancelled())
            },
            move |store, (result, stopped), _| {
                if let Some(preview) = store.pulls().create.as_mut().and_then(|d| d.preview.as_mut()) {
                    preview.read = Some(if stopped { Err("Preview stopped. Return to the draft and try again.".into()) } else { result });
                }
            },
            cx,
        ) && let Some(dialog) = self.pulls().create.as_mut() {
            dialog.preview = Some(preview);
        }
    }

    fn open_create(&mut self, ticket: &str, cx: &mut Context<Self>) {
        if self.pulls().create.as_ref().is_some_and(|d| d.running) {
            return self.workbench_message(Message::error(ONE_WRITE), cx);
        }
        self.pulls().errors.remove(&PullSpot::Create);
        let Some(ticket) = self.pull_ticket(ticket) else { return };
        let Some(session) = self.workbench.as_ref().and_then(|w| w.sessions.for_ticket(&ticket.id)) else {
            let text = format!("Ticket #{} has no code session yet. Start the work in Code first.", ticket.number);
            return self.pull_failed(PullSpot::Create, text, cx);
        };
        let owner = self.workbench.as_ref().and_then(|w| w.workspaces.get(&session.workspace).ok());
        if session.workspace != ticket.workspace || owner.is_none() {
            return self.pull_failed(PullSpot::Create, "Reconnect the original project account before creating a pull request.".into(), cx);
        }
        let dialog = CreateDialog { ticket: ticket.id, number: ticket.number, session: session.id.clone(), owner, ..Default::default() };
        let before = self.pulls().create.replace(dialog);
        if !self.check_dialog(None, cx) {
            self.pulls().create = before;
            self.pulls_changed(cx);
        }
    }

    /// Reads git and GitHub for the dialog that is open. What was typed stays.
    fn check_dialog(&mut self, wanted: Option<String>, cx: &mut Context<Self>) -> bool {
        let Some(program) = self.pull_program(PullSpot::Create, cx) else { return false };
        let Some(dialog) = self.pulls().create.clone() else { return false };
        let (Some(ticket), Some(w)) = (self.pull_ticket(&dialog.ticket), self.workbench.as_ref()) else { return false };
        let Ok(session) = w.sessions.get(&dialog.session) else { return false };
        let data = w.dir.clone();
        let job = CheckJob {
            bases: dialog.parts.iter().map(|p| (p.repository_id.clone(), p.base.clone())).collect(),
            change: change_ids(&ticket),
            board: ticket.remote.as_ref().map(|r| r.repository.clone()),
            workspace: dialog.owner.as_ref().and_then(|owner| owner.account.clone()),
            wanted: wanted.or(Some(dialog.account).filter(|a| !a.is_empty())),
            session,
        };
        let id = dialog.ticket;
        let started = self.pull_start(
            PullWork::Check,
            move |cancel| {
                let checked = match git_here(&data) {
                    Ok(git) => check_create(&program, &git, &job, cancel),
                    Err(problem) => Checked { problem: Some(problem), ..Default::default() },
                };
                (checked, cancel.is_cancelled())
            },
            move |store, (checked, stopped), _| {
                let Some(ticket) = store.pull_ticket(&id) else { return };
                let Some(dialog) = store.pulls().create.as_mut().filter(|d| d.ticket == id) else { return };
                if stopped {
                    (dialog.checking, dialog.problem) = (false, Some("Reading was stopped. Open the dialog again.".into()));
                } else {
                    dialog.apply(&ticket, checked);
                }
            },
            cx,
        );
        if started && let Some(dialog) = self.pulls().create.as_mut() {
            dialog.checking = true;
        }
        started
    }

    /// A change of the dialog while nothing is being sent.
    fn edit_create(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut CreateDialog, &Ticket)) {
        let ticket = self.pulls().create.as_ref().map(|d| d.ticket.clone()).and_then(|id| self.pull_ticket(&id));
        if let (Some(ticket), Some(dialog)) = (ticket, self.pulls().create.as_mut().filter(|d| !d.running)) {
            change(dialog, &ticket);
        }
        self.pulls_changed(cx);
    }

    fn set_base(&mut self, repository: &str, base: &str, cx: &mut Context<Self>) {
        let base = base.trim().to_string();
        let Some(part) = self.pulls().create.as_mut().filter(|d| !d.running).and_then(|d| d.part_mut(repository)) else { return };
        if base.is_empty() || base == part.branch || plain_line(&base, 250) != base || base.contains(char::is_whitespace) {
            return self.pull_failed(PullSpot::Create, format!("{repository}: that is not a branch the work can go into."), cx);
        }
        if part.base == base {
            return;
        }
        let before = part.change_base(base);
        self.pulls().errors.remove(&PullSpot::Create);
        // The commits depend on it.
        if !self.check_dialog(None, cx)
            && let Some(part) = self.pulls().create.as_mut().and_then(|d| d.part_mut(repository))
        {
            part.base = before;
        }
        self.pulls_changed(cx);
    }

    fn set_account(&mut self, account: String, cx: &mut Context<Self>) {
        let Some(dialog) = self.pulls().create.as_ref().filter(|d| !d.running) else { return };
        if !dialog.accounts.contains(&account) {
            return self.pull_failed(PullSpot::Create, "Choose one of the accounts of the GitHub CLI.".into(), cx);
        }
        if dialog.account != account {
            self.check_dialog(Some(account), cx);
        }
    }

    fn confirm_create(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.pulls().create.as_ref().filter(|d| !d.running) else { return };
        match dialog.ready() {
            Ok(repositories) => self.send(repositories, cx),
            Err(text) => self.pull_failed(PullSpot::Create, text, cx),
        }
    }

    fn retry_create(&mut self, repository: &str, cx: &mut Context<Self>) {
        let Some(dialog) = self.pulls().create.as_ref() else { return };
        let Some(part) = dialog.part(repository).filter(|p| matches!(p.step, CreateStep::Failed { .. })) else { return };
        if !part.checked {
            // It never got as far as a push: read it again.
            if !dialog.running && !dialog.checking {
                self.check_dialog(None, cx);
            }
            return;
        }
        match dialog.can_send(part) {
            Ok(()) => self.send(vec![repository.to_string()], cx),
            Err(text) => self.pull_failed(PullSpot::Create, text, cx),
        }
    }

    /// Sends these repositories, one after the other, or puts them behind the ones that run.
    fn send(&mut self, repositories: Vec<String>, cx: &mut Context<Self>) {
        if self.state.focus_active() {
            return self.workbench_message(Message::info(FOCUS_WAITS), cx);
        }
        let running = self.pulls().create.as_ref().is_some_and(|d| d.running);
        if !running && self.pulls().work.contains(&PullWork::Post) {
            return self.workbench_message(Message::error(ONE_WRITE), cx);
        }
        if self.pull_program(PullSpot::Create, cx).is_none() {
            return;
        }
        self.pulls().errors.remove(&PullSpot::Create);
        let Some(w) = self.workbench.as_mut() else { return };
        for repository in repositories {
            if !w.pulls.queue.contains(&repository) {
                w.pulls.queue.push_back(repository);
            }
        }
        if !running {
            if let Some(dialog) = self.pulls().create.as_mut() {
                dialog.running = true;
            }
            self.send_next(cx);
        }
    }

    /// What a worker needs to send one repository: the program of GitHub, the data folder, a
    /// clone of the sessions and the part.
    fn part_job(&self, repository: &str, read_first: bool) -> Option<(PathBuf, PathBuf, SessionStore, PartJob)> {
        let w = self.workbench.as_ref()?;
        let dialog = self.state.workbench.pulls.create.as_ref()?;
        let part = dialog.part(repository)?;
        let job = PartJob::new(dialog, part, &w.workspaces, read_first);
        Some((w.gh_program.clone()?, w.dir.clone(), w.sessions.clone(), job))
    }

    fn set_step(&mut self, repository: &str, step: CreateStep) {
        if let Some(part) = self.pulls().create.as_mut().and_then(|d| d.part_mut(repository)) {
            part.step = step;
        }
    }

    /// The next repository: the push, unless it arrived already, and then the pull request.
    fn send_next(&mut self, cx: &mut Context<Self>) {
        let Some(repository) = self.workbench.as_mut().and_then(|w| w.pulls.queue.pop_front()) else { return self.sending_done(cx) };
        if self.state.focus_active() {
            // Nothing starts now. What was not sent stays as it was, for a new press.
            if let Some(w) = self.workbench.as_mut() {
                w.pulls.queue.clear();
            }
            self.pulls().fail(PullSpot::Create, "Meeting focus started, so the rest was not sent. Press Create again when it ends.");
            return self.sending_done(cx);
        }
        let Some(part) = self.pulls().create.as_ref().and_then(|d| d.part(&repository)).cloned() else { return self.send_next(cx) };
        let read_first = matches!(part.step, CreateStep::Failed { retry: Retry::ReadFirst, .. });
        if part.pushed.is_some() {
            return self.send_pull(repository, read_first, cx);
        }
        let Some((program, data, mut sessions, job)) = self.part_job(&repository, read_first) else { return self.sending_done(cx) };
        self.set_step(&repository, CreateStep::Pushing);
        self.pull_start(
            PullWork::Create,
            move |_| git_here(&data).map_err(StepFail::again).and_then(|git| push_part(&program, &git, &mut sessions, &job)),
            move |store, result, cx| match result {
                Ok(commit) => {
                    if let Some(part) = store.pulls().create.as_mut().and_then(|d| d.part_mut(&repository)) {
                        part.pushed = Some(commit);
                    }
                    if store.state.focus_active() {
                        let text = "The branch was pushed. Meeting focus started, so the pull request was not created yet. Try again when it ends.".into();
                        store.set_step(&repository, CreateStep::Failed { text, retry: Retry::Again });
                        store.send_next(cx);
                    } else {
                        store.send_pull(repository, false, cx);
                    }
                }
                Err(StepFail { text, retry }) => {
                    store.set_step(&repository, CreateStep::Failed { text, retry });
                    store.send_next(cx);
                }
            },
            cx,
        );
    }

    fn send_pull(&mut self, repository: String, read_first: bool, cx: &mut Context<Self>) {
        let Some((program, _, mut sessions, job)) = self.part_job(&repository, read_first) else { return self.sending_done(cx) };
        let account = job.account.clone();
        self.set_step(&repository, CreateStep::Creating);
        self.pull_start(
            PullWork::Create,
            move |_| create_part(&program, &mut sessions, &job),
            move |store, result, cx| {
                match result {
                    Ok(made) => {
                        if let Some(w) = store.workbench.as_mut() {
                            w.pulls.accounts.insert(made.pull.repository.to_lowercase(), account);
                            w.reload_sessions(&mut store.state.workbench);
                        }
                        if made.unrecorded {
                            store.pulls().fail(PullSpot::Create, format!("{repository}: the pull request is on GitHub, but it could not be kept here. Refresh finds it again."));
                        }
                        if let Some(part) = store.pulls().create.as_mut().and_then(|d| d.part_mut(&repository)) {
                            if made.found {
                                part.notes = vec![format!("Pull request #{} was there already.", made.pull.number)];
                            }
                            part.warnings.clear();
                            part.pull = Some(made.pull.clone());
                            part.step = CreateStep::Done(made.pull);
                        }
                    }
                    Err(StepFail { text, retry }) => store.set_step(&repository, CreateStep::Failed { text, retry }),
                }
                store.send_next(cx);
            },
            cx,
        );
    }

    /// Nothing more to send: says how it went, and takes the step of the ticket. The press on
    /// Create was the action for it, also for a shared ticket.
    fn sending_done(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.pulls().create.as_mut() else { return };
        dialog.running = false;
        let ticket = dialog.ticket.clone();
        if let Some(message) = sent_message(dialog) {
            self.workbench_message(message, cx);
        }
        let step = self.pulls().tickets.get(&ticket).and_then(|t| t.offer);
        // A merge is not what was pressed here: for a shared ticket only REVIEW follows.
        let shared = self.pull_ticket(&ticket).is_some_and(|t| t.is_shared());
        if let Some(to) = step.filter(|to| !shared || *to == TicketStatus::Review) {
            self.take_step(&ticket, to, cx);
        }
        self.pulls_changed(cx);
    }

    /// Moves a ticket because of its pull requests. A local one moves here; the move of a shared
    /// one is a write, so it waits until the Board's own call is done.
    fn take_step(&mut self, ticket: &str, to: TicketStatus, cx: &mut Context<Self>) {
        let Some(ticket) = self.pull_ticket(ticket) else { return };
        if !ticket.is_shared() {
            self.run_change(WorkbenchAction::MoveTicket { id: ticket.id.clone(), status: to }, cx);
            if self.pull_ticket(&ticket.id).is_some_and(|t| t.status == to) {
                let why = if to == TicketStatus::Done { "every pull request is merged" } else { "every repository has its pull request" };
                self.workbench_message(Message::info(format!("Ticket #{} moved to {}: {why}.", ticket.number, to.label())), cx);
            }
            return;
        }
        if self.state.focus_active() {
            return self.move_left(&ticket.id, to, cx);
        }
        if let Some(w) = self.workbench.as_mut() {
            w.pulls.pending.insert(ticket.id.clone(), to);
        }
        if let Some(t) = self.pulls().tickets.get_mut(&ticket.id) {
            t.moving = true;
        }
        self.drain_moves(cx);
        self.pulls_changed(cx);
    }
}

/// How a press on Create went, for the message.
fn sent_message(dialog: &CreateDialog) -> Option<Message> {
    let done = dialog.parts.iter().filter(|p| p.pushed.is_some() && matches!(p.step, CreateStep::Done(_))).count();
    let failed: Vec<&str> = dialog.parts.iter().filter(|p| matches!(p.step, CreateStep::Failed { .. })).map(|p| p.repository.as_str()).collect();
    let sent = format!("Ticket #{}: {}", dialog.number, plural(done, "pull request is on GitHub.", "pull requests are on GitHub."));
    match (done, failed.is_empty()) {
        (0, true) => None,
        (_, true) => Some(Message::info(sent)),
        (0, false) => Some(Message::error(format!("Ticket #{}: no pull request was created. {} failed. The dialog says why.", dialog.number, failed.join(", ")))),
        (_, false) => Some(Message::error(format!("{sent} {} failed. The dialog says why.", failed.join(", ")))),
    }
}

// ---------- the store: reading ----------

impl Store {
    /// Reads the list, and the pull request that is open. `pressed`: the person asked, so a
    /// reason not to read is said.
    fn read_pulls(&mut self, pressed: bool, cx: &mut Context<Self>) {
        if self.state.focus_active() {
            if pressed {
                self.workbench_message(Message::info(FOCUS_WAITS), cx);
            }
            return;
        }
        self.look_for_clis(cx);
        let Some(program) = self.workbench.as_ref().and_then(|w| w.gh_program.clone()) else {
            let text = github::error_text(&GhError::NotInstalled);
            return if pressed { self.pull_failed(PullSpot::List, text, cx) } else { self.pulls().fail(PullSpot::List, text) };
        };
        let active = self.state.workbench.active().id;
        let readers = self.readers(&active);
        let tickets = self.state.workbench.all_tickets.clone();
        let Some(w) = self.workbench.as_mut() else { return };
        w.pulls.last_read = now_ms();
        let mut trees = Vec::new();
        for session in w.sessions.list().into_iter().rev().filter(|s| s.workspace == active) {
            let change = tickets.iter().find(|t| t.id == session.ticket_id).map(change_ids).unwrap_or_default();
            for tree in session.worktrees.iter().filter(|t| counts(t, &change)) {
                let key = (session.id.clone(), tree.repository_id.clone());
                let known = w.pulls.known.get(&key).cloned();
                let merged = tree.pull.as_ref().is_some_and(|p| p.state == PullState::Merged) && known.is_some();
                // Nothing to ask: merged and read, or the work ended without a pull request.
                if merged || (tree.pull.is_none() && (session.closed || tree.no_change)) {
                    continue;
                }
                let Some(repository) = tree.github.clone() else { continue };
                trees.push(ReadTree { key, ticket: session.ticket_id.clone(), repository, branch: tree.branch.clone(), path: tree.path.clone(), known, pull: tree.pull.clone() });
            }
        }
        let more = trees.len() > TREES_MAX;
        trees.truncate(TREES_MAX);
        let (data, mut sessions) = (w.dir.clone(), w.sessions.clone());
        self.pulls().more = more;
        self.pull_start(
            PullWork::List,
            move |cancel| read_list(&program, git_here(&data).ok().as_ref(), &mut sessions, &trees, readers, cancel),
            move |store, read, cx| store.list_read(&active, read, pressed, cx),
            cx,
        );
        if let Some((repository, number)) = self.pulls().open.clone() {
            self.read_open(repository, number, false, cx);
        }
    }

    fn list_read(&mut self, workspace: &str, read: ListRead, pressed: bool, cx: &mut Context<Self>) {
        let Some(w) = self.workbench.as_mut() else { return };
        for (key, _) in &read.known {
            w.pulls.problems.remove(key);
            w.pulls.heads.remove(key);
        }
        w.pulls.known.extend(read.known);
        w.pulls.problems.extend(read.problems);
        w.pulls.heads.extend(read.heads);
        w.pulls.accounts.extend(read.accounts);
        if let Some(GhError::RateLimited { seconds }) = &read.error {
            w.pulls.backoff_until = now_ms() + seconds * 1000;
        }
        w.reload_sessions(&mut self.state.workbench);
        match read.error {
            // Meeting focus stopped it.
            Some(GhError::Cancelled) => {}
            Some(error) => {
                let text = github::error_text(&error);
                if pressed { self.pull_failed(PullSpot::List, text, cx) } else { self.pulls().fail(PullSpot::List, text) }
            }
            None => {
                if self.state.workbench.active().id == workspace {
                    self.pulls().read_at = Some(now_ms());
                }
                self.pulls().errors.remove(&PullSpot::List);
            }
        }
        // What this read changed moves a local ticket. For a shared one it is only offered.
        for ticket in read.changed {
            let local = self.pull_ticket(&ticket).is_some_and(|t| !t.is_shared());
            if let Some(to) = self.pulls().tickets.get(&ticket).and_then(|t| t.offer).filter(|_| local) {
                self.take_step(&ticket, to, cx);
            }
        }
    }

    fn open_pull(&mut self, repository: &str, number: u64, cx: &mut Context<Self>) {
        let Some(open) = self.pulls().row(repository, number).map(|row| (row.pull.repository.clone(), row.pull.number)) else {
            return self.workbench_message(Message::error(NOT_LISTED), cx);
        };
        let s = self.pulls();
        if s.open.as_ref() != Some(&open) {
            s.details = None;
        }
        s.changes = None;
        s.open = Some(open.clone());
        s.errors.remove(&PullSpot::Details);
        self.read_open(open.0, open.1, true, cx);
        self.pulls_changed(cx);
    }

    fn read_open(&mut self, repository: String, number: u64, pressed: bool, cx: &mut Context<Self>) {
        let Some(program) = self.pull_program(PullSpot::Details, cx) else { return };
        let mut readers = self.readers(&self.state.workbench.active_workspace);
        let kept = self.workbench.as_ref().and_then(|w| w.pulls.view.clone());
        let open = (repository.clone(), number);
        self.pull_start(
            PullWork::Details,
            move |cancel| read_view(&program, &repository, number, kept.as_deref(), &mut readers, cancel),
            move |store, result, cx| {
                if store.pulls().open.as_ref() != Some(&open) {
                    return;
                }
                match result {
                    Ok(kept) => {
                        store.pulls().details = Some(Arc::new(kept.view()));
                        store.pulls().errors.remove(&PullSpot::Details);
                        if let Some(w) = store.workbench.as_mut() {
                            w.pulls.view = Some(Arc::new(kept));
                        }
                    }
                    Err(GhError::Cancelled) => {}
                    Err(error) if pressed => store.pull_failed(PullSpot::Details, github::error_text(&error), cx),
                    Err(error) => store.pulls().fail(PullSpot::Details, github::error_text(&error)),
                }
            },
            cx,
        );
    }

    /// The trees a review of the ticket is about, with their names.
    fn trees_of(&self, ticket: &Ticket) -> Vec<(String, SessionTree)> {
        let Some(session) = session_of(&self.state.workbench.code.sessions, &ticket.id) else { return Vec::new() };
        let trees = review_trees(ticket, session);
        tree_names(&trees).into_iter().zip(trees).collect()
    }

    fn open_changes(&mut self, ticket: &str, repository: &str, cx: &mut Context<Self>) {
        let Some(ticket) = self.pull_ticket(ticket) else { return };
        let Some((name, tree)) = self.trees_of(&ticket).into_iter().find(|(name, _)| name == repository) else {
            return self.pull_failed(PullSpot::Details, "This ticket has no code session with that repository.".into(), cx);
        };
        let Some(w) = self.workbench.as_ref() else { return };
        let data = w.dir.clone();
        let changes = LocalChanges { ticket: ticket.id, repository: name, branch: tree.branch.clone(), read: None };
        let wanted = changes.clone();
        let started = self.pull_start(
            PullWork::Changes,
            move |cancel| git_here(&data).and_then(|git| read_changes(&git, &tree, cancel).map_err(|e| git_message(&e, &tree))).map_err(|said| (said, cancel.is_cancelled())),
            move |store, result, cx| {
                // Something else may be open by now.
                if store.pulls().changes.as_ref() != Some(&wanted) {
                    return;
                }
                match result {
                    Ok(read) => store.pulls().changes = Some(LocalChanges { read: Some(read), ..wanted }),
                    Err((said, stopped)) => {
                        store.pulls().changes = None;
                        if !stopped {
                            store.pull_failed(PullSpot::Details, format!("The changes could not be read. {said}"), cx);
                        }
                    }
                }
            },
            cx,
        );
        if started {
            let s = self.pulls();
            (s.open, s.details, s.changes) = (None, None, Some(changes));
            s.errors.remove(&PullSpot::Details);
        }
        self.pulls_changed(cx);
    }

    fn ensure_pull_poll(&mut self, cx: &mut Context<Self>) {
        let Some(w) = self.workbench.as_mut() else { return };
        if std::mem::replace(&mut w.pulls.polling, true) {
            return;
        }
        let every = poll_interval();
        let tick = (every / 4).clamp(100, 5_000);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(tick)).await;
                if this.update(cx, |store, cx| store.pull_poll(every, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// The periodic read: only while the page is open, the window is visible and Meeting focus
    /// is off.
    fn pull_poll(&mut self, every: u64, cx: &mut Context<Self>) {
        let visible = cx.try_global::<crate::windows::AppWindows>().and_then(|w| w.workspace.as_ref()).is_some_and(|(_, _, hwnd)| crate::win::visible(*hwnd));
        let reading = self.pulls().work.contains(&PullWork::List);
        let on_page = self.state.page == Page::Pulls && !self.state.focus_active();
        let Some(w) = self.workbench.as_ref() else { return };
        let now = now_ms();
        if visible && on_page && !reading && now >= w.pulls.last_read + every && now >= w.pulls.backoff_until {
            self.read_pulls(false, cx);
        }
    }
}

// ---------- the store: reviews ----------

impl Store {
    /// Looks for the CLIs on a worker, when the page is read the first time.
    pub(super) fn look_for_clis(&mut self, cx: &mut Context<Self>) {
        let Some(w) = self.workbench.as_ref().filter(|w| w.pulls.clis.is_none()) else { return };
        let running = w.runtime().spawn_blocking(find_clis);
        cx.spawn(async move |this, cx| {
            let found = running.await.unwrap_or_default();
            let _ = this.update(cx, |store, cx| {
                store.clis_found(found);
                store.pulls_changed(cx);
            });
        })
        .detach();
    }

    fn clis_found(&mut self, found: Vec<(&'static str, PathBuf)>) {
        if let Some(w) = self.workbench.as_mut() {
            w.pulls.clis = Some(found);
            w.publish(&mut self.state.workbench);
        }
    }

    /// The pull request of the first repository that the review is about, else its changes.
    fn read_review(&mut self, ticket: &str, cx: &mut Context<Self>) {
        let s = self.pulls();
        let Some(review) = s.reviews.iter().find(|r| r.ticket_id == ticket) else { return };
        let name = review.findings.first().map(|f| f.repository.clone()).or_else(|| review.heads.first().map(|(name, _)| name.clone())).unwrap_or_default();
        let pull = s.list.iter().find(|row| row.ticket == ticket && row.name == name).map(|row| (row.pull.repository.clone(), row.pull.number));
        s.read_review += 1;
        let open = match pull {
            Some((repository, number)) => PullAction::Open { repository, number },
            None => PullAction::OpenChanges { ticket: ticket.into(), repository: name },
        };
        self.pull_action(open, cx);
    }

    fn start_review(&mut self, ticket: String, cx: &mut Context<Self>) {
        if self.pulls().work.contains(&PullWork::Review) {
            return self.workbench_message(Message::error("A review runs already. Wait for it, or cancel it."), cx);
        }
        self.pulls().errors.remove(&PullSpot::Review);
        self.pulls().review_failed = Some(ticket.clone());
        // One could have been installed since the page was opened.
        self.pull_start(
            PullWork::Review,
            |cancel| (find_clis(), cancel.is_cancelled()),
            move |store, (found, stopped), cx| {
                store.clis_found(found);
                if stopped {
                    return store.workbench_message(Message::info(REVIEW_STOPPED), cx);
                }
                store.run_review(&ticket, cx);
            },
            cx,
        );
    }

    fn run_review(&mut self, ticket: &str, cx: &mut Context<Self>) {
        let Some(ticket) = self.pull_ticket(ticket) else { return };
        let number = ticket.number;
        let trees: Vec<SessionTree> = self.trees_of(&ticket).into_iter().map(|(_, tree)| tree).collect();
        if trees.is_empty() {
            return self.pull_failed(PullSpot::Review, format!("Ticket #{number} has no code to review yet. Start the work in Code first."), cx);
        }
        let reviewer = match self.pulls().reviewer.get(&ticket.id).cloned() {
            Some(Ok(reviewer)) => reviewer,
            Some(Err(reason)) => return self.pull_failed(PullSpot::Review, reason, cx),
            None => return,
        };
        let author = session_of(&self.state.workbench.code.sessions, &ticket.id).and_then(|s| s.author_cli.clone());
        let readers = self.readers(&ticket.workspace);
        let Some(w) = self.workbench.as_ref() else { return };
        let Some(cli) = w.pulls.clis.iter().flatten().find(|(id, _)| *id == reviewer).map(|(_, program)| program.clone()) else { return };
        let (program, paused) = (w.gh_program.clone(), w.pulls.paused.clone());
        let (id, data) = (ticket.id.clone(), w.dir.clone());
        let input = ReviewInputs { ticket, trees, reviewer, author, cli, data: data.clone() };
        let started = self.pull_start(
            PullWork::Review,
            move |cancel| {
                let result = git_here(&data).and_then(|git| review(program.as_deref(), &git, readers, &input, &run_headless, &paused, cancel));
                (result, cancel.is_cancelled())
            },
            move |store, (result, stopped), cx| store.review_done(number, result, stopped, cx),
            cx,
        );
        if started {
            self.pulls().review_run = Some(ReviewRun { ticket: id, reviewer, started_at: now_ms(), cancelling: false });
        }
    }

    fn review_done(&mut self, number: u64, result: Result<Reviewed, String>, stopped: bool, cx: &mut Context<Self>) {
        self.pulls().review_run = None;
        // The person does not want it any more, also when the answer came at the same moment.
        if stopped {
            return self.workbench_message(Message::info(REVIEW_STOPPED), cx);
        }
        let Reviewed { review, dropped, moved } = match result {
            Ok(reviewed) => reviewed,
            Err(said) => return self.pull_failed(PullSpot::Review, format!("Ticket #{number} was not reviewed. {said}"), cx),
        };
        let Some(w) = self.workbench.as_mut() else { return };
        let review = match w.reviews.add(review) {
            Ok(review) => review,
            Err(error) => return self.pull_failed(PullSpot::Review, format!("The review of ticket #{number} could not be kept. {error}"), cx),
        };
        // The heads of worktrees without a pull request are known now: the one that was
        // reviewed, or none that is equal to it when it moved.
        if let Some(session) = session_of(&self.state.workbench.code.sessions, &review.ticket_id) {
            for (tree, name) in session.worktrees.iter().zip(tree_names(&session.worktrees)).filter(|(tree, _)| tree.pull.is_none()) {
                if let Some(head) = review.head_of(&name) {
                    let head = if moved.contains(&name) { String::new() } else { head.to_string() };
                    w.pulls.heads.insert((session.id.clone(), tree.repository_id.clone()), head);
                }
            }
        }
        w.publish(&mut self.state.workbench);
        self.pulls().last_review = Some(review.id.clone());
        if !moved.is_empty() {
            self.pulls().stale.insert(review.id.clone());
        }
        self.workbench_message(Message::info(review_message(number, &review, dropped, &moved)), cx);
        // The list still has the old commit of a pull request that moved: it is read again, so
        // the review stays out of date.
        if !moved.is_empty() {
            self.read_pulls(false, cx);
        }
    }

    fn open_post(&mut self, id: &str, repository: &str, cx: &mut Context<Self>) {
        if self.pulls().post.as_ref().is_some_and(|d| d.sending) {
            return self.workbench_message(Message::error(ONE_WRITE), cx);
        }
        self.pulls().errors.remove(&PullSpot::Post);
        let Some(review) = self.pulls().reviews.iter().find(|r| r.id == id).cloned() else { return };
        let (Some(text), Some(commit)) = (review_comment(&review, repository), review.head_of(repository).map(String::from)) else {
            return self.pull_failed(PullSpot::Post, format!("This review is not about {repository}."), cx);
        };
        let Some(ticket) = self.pull_ticket(&review.ticket_id) else { return };
        let tree = self.trees_of(&ticket).into_iter().find(|(name, _)| name == repository).map(|(_, tree)| tree);
        let Some((tree, pull)) = tree.as_ref().and_then(|tree| Some((tree, tree.pull.clone()?))) else {
            return self.pull_failed(PullSpot::Post, format!("{repository} has no pull request yet. Create it first."), cx);
        };
        if pull.head_sha != commit {
            return self.pull_failed(PullSpot::Post, "The pull request has newer commits than the review. Review it again before you post.".into(), cx);
        }
        if review.posted.iter().any(|(repo, number)| same(repo, &pull.repository) && *number == pull.number) {
            return self.pull_failed(PullSpot::Post, format!("This review is on pull request #{} already.", pull.number), cx);
        }
        let session = session_of(&self.state.workbench.code.sessions, &ticket.id).filter(|session| session.workspace == ticket.workspace);
        let owner = self.workbench.as_ref().and_then(|w| w.workspaces.get(&ticket.workspace).ok());
        let (Some(session), Some(owner)) = (session, owner) else {
            return self.pull_failed(PullSpot::Post, "Reconnect the original project account before posting the review.".into(), cx);
        };
        let account = if owner.id == PERSONAL_WORKSPACE {
            self.readers(&ticket.workspace).known.get(&pull.repository.to_lowercase()).cloned()
        } else {
            owner.account.clone()
        };
        let target = CommentTarget::new(owner, session, tree);
        let Some(account) = account else {
            return self.pull_failed(PullSpot::Post, "It is not known yet which account can see this pull request. Refresh first.".into(), cx);
        };
        self.pulls().post = Some(PostDialog { target, review: review.id, repository: repository.to_string(), pull, commit, account, text, sending: false, sent: Vec::new() });
        self.pulls_changed(cx);
    }

    fn confirm_post(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.pulls().post.clone().filter(|d| !d.sending) else { return };
        if dialog.text.trim().is_empty() {
            return self.pull_failed(PullSpot::Post, "Write something first.".into(), cx);
        }
        if dialog.text.len() > PULL_BODY_MAX {
            return self.pull_failed(PullSpot::Post, "The text is too long. Shorten it.".into(), cx);
        }
        let Some(program) = self.pull_program(PullSpot::Post, cx) else { return };
        let Some(w) = self.workbench.as_ref() else { return };
        let job = PostJob {
            target: dialog.target.clone(), owners: w.workspaces.clone(), sessions: w.sessions.clone(),
            pull: dialog.pull.clone(), commit: dialog.commit.clone(), account: dialog.account.clone(), text: dialog.text.clone(), sent: dialog.sent.clone(),
        };
        let started = self.pull_start(PullWork::Post, move |_| post_comment(&program, &job), move |store, result, cx| store.post_done(&dialog, result, cx), cx);
        if started {
            self.pulls().errors.remove(&PullSpot::Post);
            if let Some(dialog) = self.pulls().post.as_mut() {
                dialog.sending = true;
            }
        }
    }

    fn post_done(&mut self, sent: &PostDialog, result: Result<Posted, StepFail>, cx: &mut Context<Self>) {
        let number = sent.pull.number;
        match result {
            Ok(posted) => {
                let Some(w) = self.workbench.as_mut() else { return };
                let kept = w.reviews.mark_posted(&sent.review, &sent.pull.repository, number);
                w.publish(&mut self.state.workbench);
                self.pulls().post = None;
                let text = match posted {
                    Posted::Sent => format!("The review is a comment on pull request #{number} now."),
                    Posted::WasThere => format!("The review was on pull request #{number} already. Nothing was posted again."),
                };
                match kept {
                    Ok(_) => self.workbench_message(Message::info(text), cx),
                    Err(error) => self.workbench_message(Message::error(format!("{text} It could not be marked here. {error}")), cx),
                }
            }
            Err(StepFail { text, retry }) => {
                if let Some(dialog) = self.pulls().post.as_mut() {
                    dialog.sending = false;
                    if retry == Retry::ReadFirst && !dialog.sent.contains(&sent.text) {
                        dialog.sent.push(sent.text.clone());
                    }
                }
                self.pull_failed(PullSpot::Post, text, cx);
            }
        }
    }
}

/// What a review found, for the message.
fn review_message(number: u64, review: &Review, dropped: usize, moved: &[String]) -> String {
    let count = review.findings.len();
    let mut text = format!("{} reviewed ticket #{number}: {}, {}.", cli_label(&review.reviewer), review.verdict.label().to_lowercase(), plural(count, "finding", "findings"));
    if dropped > 0 {
        text.push_str(&format!(" {} left out: not about this change.", plural(dropped, "finding was", "findings were")));
    }
    if !moved.is_empty() {
        text.push_str(&format!(" It is out of date already: {} got a new commit while it ran.", moved.join(", ")));
    }
    text
}

// ---------- automated runs ----------

/// The commands of this part (`COMMIT_BIRD_AUTOMATION`). `<n>` is the number of a ticket on this PC,
/// `<repo>` the name of a repository in its session.
///
/// ```text
/// pull-create <n>                     pulls-refresh
/// pull-option ticket-text|board-reference [off]
///                                     pulls-filter all|open|draft|merged|closed
/// pull-title <text>                   pull-open <owner/name> <number>
/// pull-body <repo>|<text>             pull-changes <n> <repo>
/// pull-base <repo>|<branch>           pull-close
/// pull-account <login>                pull-copy-link <owner/name> <number>
/// pull-understood <repo> [|off]       pull-accept <n>
/// pull-confirm                        review-start <n>
/// pull-retry <repo>                   review-cancel
/// pull-close-create                   review-delete [id]
/// review-post <repo>[|id]             post-text <text>, post-confirm, post-close
/// ```
/// Without an id a review command means the newest review. In a text `\n` is a new line.
pub fn pulls_command(cmd: &str, arg: &str, w: &WorkbenchState) -> Option<PullAction> {
    let ticket = |n: &str| w.all_tickets.iter().find(|t| Some(t.number) == n.trim().parse().ok()).map(|t| t.id.clone());
    let pull = || arg.trim().split_once(' ').and_then(|(repository, number)| Some((repository.to_string(), number.trim().parse::<u64>().ok()?)));
    let (first, rest) = arg.split_once('|').map_or((arg, None), |(a, b)| (a, Some(b)));
    let (repository, lines) = (first.trim().to_string(), |text: &str| text.replace("\\n", "\n"));
    let review = |id: Option<&str>| id.map(|id| id.trim().to_string()).filter(|id| !id.is_empty()).or_else(|| w.pulls.reviews.first().map(|r| r.id.clone()));
    Some(match cmd {
        "pull-create" => PullAction::OpenCreate(ticket(arg)?),
        "pull-option" => {
            let (name, off) = arg.trim().split_once(' ').map_or((arg.trim(), false), |(name, rest)| (name, rest.trim() == "off"));
            let option = match name {
                "ticket-text" => CreateOption::TicketText,
                "board-reference" => CreateOption::BoardReference,
                _ => return None,
            };
            PullAction::SetOption { option, on: !off }
        }
        "pull-title" => PullAction::SetTitle(arg.to_string()),
        "pull-body" => PullAction::SetBody { repository, text: lines(rest?) },
        "pull-base" => PullAction::SetBase { repository, base: rest?.to_string() },
        "pull-account" => PullAction::SetAccount(arg.trim().to_string()),
        "pull-understood" => PullAction::Understood { repository, on: rest != Some("off") },
        "pull-confirm" => PullAction::ConfirmCreate,
        "pull-retry" => PullAction::RetryCreate(repository),
        "pull-close-create" => PullAction::CloseCreate,
        "pulls-refresh" => PullAction::Refresh,
        "pulls-filter" => PullAction::SetFilter(PullFilter::ALL.into_iter().find(|f| f.label().eq_ignore_ascii_case(arg.trim()))?),
        "pull-open" => pull().map(|(repository, number)| PullAction::Open { repository, number })?,
        "pull-changes" => arg.trim().split_once(' ').and_then(|(n, name)| Some(PullAction::OpenChanges { ticket: ticket(n)?, repository: name.trim().to_string() }))?,
        "pull-close" => PullAction::CloseOpen,
        "pull-copy-link" => pull().map(|(repository, number)| PullAction::CopyLink { repository, number })?,
        "pull-accept" => PullAction::AcceptDone(ticket(arg)?),
        "review-start" => PullAction::StartReview(ticket(arg)?),
        "review-cancel" => PullAction::CancelReview,
        "review-delete" => PullAction::DeleteReview(review(Some(arg))?),
        "review-post" => PullAction::OpenPost { review: review(rest)?, repository },
        "post-text" => PullAction::SetPostText(lines(arg)),
        "post-confirm" => PullAction::ConfirmPost,
        "post-close" => PullAction::ClosePost,
        _ => return None,
    })
}

/// What `state.json` says of this part: names, numbers, states, notes and errors. Of a text that
/// is sent, and of a diff, only the size and a fingerprint.
pub fn pulls_json(w: &WorkbenchState) -> Value {
    let s = &w.pulls;
    let number = |id: &str| w.all_tickets.iter().find(|t| t.id == id).map(|t| t.number);
    let text = |text: &str| json!({"length": text.len(), "hash": text_hash(text)});
    let pull = |p: &PullRef| json!({"repository": p.repository, "number": p.number, "state": pull_label(p), "head": p.head_sha, "url": p.url()});
    let diff = |d: &Diff| json!({"files": d.files.len(), "cut": d.cut});
    let part = |p: &CreatePart| {
        let failed = match &p.step {
            CreateStep::Failed { text, retry } => json!({"text": text, "retry": format!("{retry:?}")}),
            _ => Value::Null,
        };
        json!({
            "repository": p.repository, "github": p.place.repository, "public": p.place.public, "base": p.base, "branch": p.branch,
            "commits": p.commits.len(), "uncommitted": uncommitted_text(p.uncommitted), "body": text(&p.body), "edited": p.edited,
            "warnings": p.warnings.iter().map(|warning| match warning {
                PullWarning::CommitCloses { .. } => "A commit message may close an issue.".to_string(),
                other => other.text(),
            }).collect::<Vec<_>>(), "understood": p.understood, "notes": p.notes,
            "pull": p.pull.as_ref().map(pull), "pushed": p.pushed, "step": p.step.name(), "failed": failed,
        })
    };
    json!({
        "create": s.create.as_ref().map(|d| json!({
            "ticket": d.number, "account": d.account, "accounts": d.accounts, "title": d.title,
            "preview": d.preview.as_ref().map(|p| json!({
                "reading": p.read.is_none(), "failed": p.read.as_ref().is_some_and(Result::is_err),
                "diff": p.read.as_ref().and_then(|r| r.as_ref().ok()).map(|d| diff(d)),
            })),
            "ticketText": d.options.include_ticket_text, "boardReference": d.options.include_board_reference,
            "checking": d.checking, "running": d.running, "problem": d.problem, "parts": d.parts.iter().map(part).collect::<Vec<_>>(),
        })),
        "list": s.list.iter().map(|r| json!({
            "ticket": r.ticket_number, "name": r.name, "title": r.title, "branch": r.branch, "pull": pull(&r.pull),
            "checks": r.checks.as_ref().map(Checks::text), "review": r.review, "openedAt": r.opened_at, "problem": r.problem,
        })).collect::<Vec<_>>(),
        "filter": s.filter.label(),
        "shown": s.shown().iter().map(|r| format!("{}#{}", r.pull.repository, r.pull.number)).collect::<Vec<_>>(),
        "counts": PullFilter::ALL.iter().map(|f| (f.label().to_string(), json!(s.count(*f)))).collect::<serde_json::Map<_, _>>(),
        "more": s.more,
        "readAt": s.read_at,
        "open": s.open.as_ref().map(|(repository, number)| format!("{repository}#{number}")),
        "details": s.details.as_ref().map(|v| json!({
            "pull": pull(&v.details.pull), "title": v.details.title, "author": v.details.author, "base": v.details.base, "body": text(&v.body),
            "checks": v.details.checks.text(), "diff": diff(&v.diff), "reviews": v.reviews.len(), "review": review_line(&v.reviews), "readAt": v.read_at,
        })),
        "changes": s.changes.as_ref().map(|c| json!({
            "ticket": number(&c.ticket), "repository": c.repository, "branch": c.branch,
            "read": c.read.as_ref().map(|r| json!({"head": r.head, "diff": diff(&r.diff), "uncommitted": r.uncommitted})),
        })),
        "tickets": s.tickets.iter().filter_map(|(id, t)| Some((number(id)?.to_string(), json!({
            "progress": format!("{:?}", t.progress), "notes": t.notes, "offer": t.offer.map(|o| o.label()), "moving": t.moving,
        })))).collect::<serde_json::Map<_, _>>(),
        "reviewer": s.reviewer.iter().filter_map(|(id, r)| Some((number(id)?.to_string(), match r {
            Ok(cli) => json!({"cli": cli, "label": cli_label(cli)}),
            Err(reason) => json!({"reason": reason}),
        }))).collect::<serde_json::Map<_, _>>(),
        "reviewRun": s.review_run.as_ref().map(|r| json!({"ticket": number(&r.ticket), "reviewer": r.reviewer, "cancelling": r.cancelling})),
        "reviews": s.reviews.iter().map(|r| json!({
            "id": r.id, "ticket": number(&r.ticket_id), "reviewer": r.reviewer, "author": r.author, "verdict": r.verdict.label(),
            "findings": r.findings.len(), "heads": r.heads, "stale": s.stale.contains(&r.id), "posted": r.posted,
        })).collect::<Vec<_>>(),
        "lastReview": s.last_review,
        "post": s.post.as_ref().map(|d| json!({"review": d.review, "repository": d.repository, "pull": pull(&d.pull), "account": d.account, "text": text(&d.text), "sending": d.sending})),
        "work": s.work.iter().map(|w| w.name()).collect::<Vec<_>>(),
        "errors": s.errors.iter().map(|(spot, text)| (spot.name().to_string(), json!(text))).collect::<serde_json::Map<_, _>>(),
        "copied": s.copied,
    })
}

#[cfg(test)]
mod tests {
    //! The workers against the two fakes: bare repositories and worktrees in a temp folder, git
    //! with the settings of that folder, `commit-bird-fake-gh` and `commit-bird-fake-cli`. Nothing here
    //! reaches the network or a real CLI.
    use commit_bird_core::capture_temp::REVIEW_RUNS_DIR;
    use commit_bird_core::workbench::new_id;
    use core::prelude::v1::test;
    use std::process::Command;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use super::*;

    const BRANCH: &str = "ticket-3-repair-the-login";
    const IDS: [(&str, &str); 2] = [("api", "11111111-1111-4111-8111-111111111111"), ("web", "22222222-2222-4222-8222-222222222222")];
    /// Texts of the meeting. None of them may leave this PC.
    const MARKERS: [&str; 3] = ["EXCERPT-MARKER", "MEETING-TITLE-MARKER", "QUESTION-MARKER"];

    /// The fake finds its state through the environment of this process, so one world at a time.
    /// A world is built before it takes the lock: only git runs then.
    static ONE: Mutex<()> = Mutex::new(());

    struct World {
        dir: PathBuf,
        gh: PathBuf,
        git: Git,
        sessions: SessionStore,
        ticket: Ticket,
        one: Option<MutexGuard<'static, ()>>,
    }

    impl Drop for World {
        fn drop(&mut self) {
            if self.one.is_some() {
                // SAFETY: only code that holds `ONE` reads or writes this variable.
                unsafe { std::env::remove_var("FAKE_GH_STATE") };
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// One of the fakes, as `cargo build -p commit-bird-mock` makes it.
    fn fake(name: &str) -> PathBuf {
        let exe = std::env::current_exe().unwrap();
        let directory = exe.parent().unwrap();
        // Cargo has used both <profile>/deps and <profile>/build/<package>/<hash>/out
        // for unit-test executables. Resolve only these layouts, never search PATH.
        let profile = match directory.file_name().and_then(|name| name.to_str()) {
            Some("deps") => directory.parent(),
            Some("out") => directory.parent().and_then(Path::parent).and_then(|package| {
                let build = package.parent()?;
                if package.file_name()?.to_str()? == env!("CARGO_PKG_NAME") && build.file_name()?.to_str()? == "build" {
                    build.parent()
                } else {
                    None
                }
            }),
            _ => None,
        }.expect("expected a Cargo unit-test executable in the build profile");
        let built = profile.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        assert!(built.is_file(), "build it first: cargo build -p commit-bird-mock ({})", built.display());
        built
    }

    fn ticket(shared: bool) -> Ticket {
        let mut ticket = json!({
            "id": new_id(), "number": 3, "title": "Repair the login", "description": "Users cannot sign in.", "acceptance": ["Sign in works"],
            "questions": ["QUESTION-MARKER"], "excerpt": "EXCERPT-MARKER", "status": "inProgress", "workspace": "personal", "meetingTitle": "MEETING-TITLE-MARKER",
            "createdAt": 1, "updatedAt": 1, "revision": 1,
            "repositories": IDS.map(|(_, id)| json!({"repositoryId": id, "purpose": "change"})),
        });
        if shared {
            ticket["remote"] = json!({"repository": "acme/board", "number": 12, "syncedRevision": 1});
        }
        serde_json::from_value(ticket).unwrap()
    }

    impl World {
        fn new(shared: bool) -> Self {
            Self::build(shared, false)
        }

        /// Both repositories with one commit.
        fn with_work(shared: bool) -> Self {
            Self::build(shared, true)
        }

        fn build(shared: bool, work: bool) -> Self {
            let dir = std::env::temp_dir().join(format!("commit-bird-pulls-PATH-MARKER-{}", new_id()));
            for folder in ["gh", "data", "session"] {
                std::fs::create_dir_all(dir.join(folder)).unwrap();
            }
            let gh = dir.join("gh").join(format!("gh{}", std::env::consts::EXE_SUFFIX));
            std::fs::copy(fake("commit-bird-fake-gh"), &gh).unwrap();
            let scenario = json!({"version": "2.80.0", "auth": {"mode": "json", "accounts": [{"login": "alice", "active": true, "state": "success"}, {"login": "bob", "active": false, "state": "success"}]},
                "tokens": {"alice": "gho_TOKENMARKERalice0000000000000000000", "bob": "gho_TOKENMARKERbob000000000000000000000"}, "routes": []});
            std::fs::write(dir.join("gh/fake-gh-scenario.json"), scenario.to_string()).unwrap();
            std::fs::write(dir.join("gitconfig"), "[user]\n\tname = Test\n\temail = test@example.invalid\n[commit]\n\tgpgsign = false\n").unwrap();
            let git = Git::new(Git::find().expect("git")).isolated(&dir);
            let ticket = ticket(shared);
            let mut world = Self { sessions: SessionStore::new(dir.join("data")), git, gh, ticket, dir, one: None };
            let mut repos = json!({"acme/board": {"private": true, "permissions": {"alice": "write", "bob": "write"}, "issues": [], "labels": [], "next_number": 13, "seq": 0}});
            let mut trees = Vec::new();
            for (name, id) in IDS {
                let (original, bare, path) = (world.dir.join(name), world.dir.join(format!("{name}.git")), world.dir.join("session").join(name));
                std::fs::create_dir(&original).unwrap();
                world.run(&world.dir, &["init", "--quiet", "--bare", "-b", "main", bare.to_str().unwrap()]);
                world.run(&original, &["init", "--quiet", "-b", "main"]);
                std::fs::write(original.join("README.md"), "x\n").unwrap();
                world.run(&original, &["add", "."]);
                world.run(&original, &["commit", "--quiet", "-m", "first"]);
                world.run(&original, &["remote", "add", "origin", bare.to_str().unwrap()]);
                world.run(&original, &["push", "--quiet", "-u", "origin", "main"]);
                world.run(&original, &["worktree", "add", "--quiet", "-b", BRANCH, path.to_str().unwrap()]);
                let base_commit = world.run(&original, &["rev-parse", "HEAD"]);
                repos[format!("acme/{name}")] = json!({"private": name == "api", "permissions": {"alice": "write", "bob": "read"}, "issues": [], "labels": [], "next_number": 4, "seq": 0, "git": bare.to_string_lossy()});
                trees.push(SessionTree { repository_id: id.into(), name: name.into(), github: Some(format!("acme/{name}")), original, path, branch: BRANCH.into(), base_branch: "main".into(), base_commit, no_change: false, pull: None });
            }
            let session = CodeSession {
                id: new_id(), ticket_id: world.ticket.id.clone(), ticket_number: 3, workspace: "personal".into(), folder: world.dir.join("session"), created_at: 1, updated_at: 1,
                worktrees: trees, display_name: None, author_cli: Some("claude".into()), shell: None, closed: false, ticket_file_hash: None, pair_sent: Vec::new(), findings_hash: None,
            };
            world.sessions.save(session).unwrap();
            std::fs::write(world.dir.join("state.json"), json!({"clock": 0, "faults": [], "hooks": [], "repos": repos}).to_string()).unwrap();
            for (name, _) in IDS.iter().filter(|_| work) {
                world.commit(name, "login.txt", "fixed\n", "Repair the sign-in form");
            }
            world.one = Some(ONE.lock().unwrap_or_else(PoisonError::into_inner));
            // SAFETY: only code that holds `ONE` reads or writes this variable.
            unsafe { std::env::set_var("FAKE_GH_STATE", world.dir.join("state.json")) };
            world
        }

        fn run(&self, folder: &Path, args: &[&str]) -> String {
            let out = Command::new("git")
                .args(args)
                .current_dir(folder)
                .env("HOME", &self.dir)
                .env("USERPROFILE", &self.dir)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", self.dir.join("gitconfig"))
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        }

        fn folder(&self, name: &str) -> PathBuf {
            self.dir.join("session").join(name)
        }

        fn commit(&self, name: &str, file: &str, text: &str, message: &str) -> String {
            std::fs::write(self.folder(name).join(file), text).unwrap();
            self.run(&self.folder(name), &["add", "."]);
            self.run(&self.folder(name), &["commit", "--quiet", "-m", message]);
            self.run(&self.folder(name), &["rev-parse", "HEAD"])
        }

        /// A pre-push hook in the repository of `name`; returns where it is.
        fn pre_push(&self, name: &str, script: &str) -> PathBuf {
            let hooks = self.dir.join(name).join(".git").join("hooks");
            std::fs::create_dir_all(&hooks).unwrap();
            let hook = hooks.join("pre-push");
            std::fs::write(&hook, format!("#!/bin/sh\n{script}\n")).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o700)).unwrap();
            }
            hook
        }

        /// What GitHub has, changed as somebody else would.
        fn github(&self, change: impl FnOnce(&mut Value)) {
            let file = self.dir.join("state.json");
            let mut state: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
            change(&mut state);
            std::fs::write(file, state.to_string()).unwrap();
        }

        fn fault(&self, method: &str, path: &str, phase: &str, kind: &str) {
            self.github(|s| s["faults"].as_array_mut().unwrap().push(json!({"method": method, "path": path, "phase": phase, "kind": kind, "times": 1})));
        }

        fn merge(&self, name: &str) {
            self.github(|s| {
                let pull = &mut s["repos"][format!("acme/{name}")]["pulls"][0];
                (pull["state"], pull["merged_at"]) = (json!("closed"), json!("2026-01-02T00:00:00Z"));
            });
        }

        fn log_text(&self) -> String {
            std::fs::read_to_string(self.dir.join("gh/fake-gh-log.jsonl")).unwrap_or_default()
        }

        /// The calls, with the body of a write as JSON.
        fn log(&self) -> Vec<Value> {
            let read = |line: &str| {
                let mut call: Value = serde_json::from_str(line).unwrap();
                if let Some(body) = call["body"].as_str().and_then(|body| serde_json::from_str(body).ok()) {
                    call["body"] = body;
                }
                call
            };
            self.log_text().lines().map(read).collect()
        }

        /// Method and path of everything that was not a read.
        fn writes(&self) -> Vec<String> {
            self.log().iter().filter(|c| c["args"][0] == "api" && c["method"] != "GET").map(|c| format!("{} {}", c["method"].as_str().unwrap_or("?"), c["path"].as_str().unwrap_or("?"))).collect()
        }

        fn pulls(&self, name: &str) -> usize {
            let state: Value = serde_json::from_str(&std::fs::read_to_string(self.dir.join("state.json")).unwrap()).unwrap();
            state["repos"][format!("acme/{name}")]["pulls"].as_array().map_or(0, Vec::len)
        }

        /// The session as the file has it.
        fn session(&self) -> CodeSession {
            let mut store = SessionStore::new(self.dir.join("data"));
            store.load().unwrap();
            store.for_ticket(&self.ticket.id).or_else(|| store.list().pop()).unwrap()
        }

        fn change(&mut self, change: impl FnOnce(&mut CodeSession)) {
            let id = self.session().id;
            self.sessions.load().unwrap();
            self.sessions.update(&id, change).unwrap();
        }

        fn check_job(&self) -> CheckJob {
            CheckJob { session: self.session(), change: change_ids(&self.ticket), board: self.ticket.remote.as_ref().map(|r| r.repository.clone()), workspace: None, wanted: None, bases: BTreeMap::new() }
        }

        fn check(&self) -> Checked {
            check_create(&self.gh, &self.git, &self.check_job(), &Cancel::new())
        }

        /// The dialog as the person sees it after it was read.
        fn dialog(&self) -> CreateDialog {
            let mut dialog = CreateDialog { ticket: self.ticket.id.clone(), session: self.session().id, owner: Some(Workspace::personal()), number: 3, ..Default::default() };
            dialog.apply(&self.ticket, self.check());
            dialog
        }

        fn job(&self, dialog: &CreateDialog, name: &str, read_first: bool) -> PartJob {
            let part = dialog.part(name).unwrap();
            PartJob::new(dialog, part, &WorkspaceStore::new(self.dir.join("data")), read_first)
        }

        fn push(&mut self, job: &PartJob) -> Result<String, StepFail> {
            push_part(&self.gh, &self.git, &mut self.sessions, job)
        }

        fn create(&mut self, job: &PartJob) -> Result<Made, StepFail> {
            create_part(&self.gh, &mut self.sessions, job)
        }

        /// Both pull requests, as one press makes them.
        fn create_all(&mut self) -> CreateDialog {
            let dialog = self.dialog();
            for (name, _) in IDS {
                let job = self.job(&dialog, name, false);
                self.push(&job).unwrap();
                self.create(&job).unwrap();
            }
            dialog
        }

        fn comment_job(&self, text: &str) -> PostJob {
            let session = self.session();
            let tree = &session.worktrees[0];
            let pull = tree.pull.clone().unwrap();
            PostJob {
                target: CommentTarget::new(Workspace::personal(), &session, tree),
                owners: WorkspaceStore::new(self.dir.join("data")), sessions: self.sessions.clone(),
                commit: pull.head_sha.clone(), pull, account: "alice".into(), text: text.into(), sent: Vec::new(),
            }
        }

        fn progress(&self) -> Progress {
            ticket_progress(&change_repositories(&self.ticket, &self.session(), |_| None)).progress
        }

        fn trees(&self, known: &HashMap<TreeKey, Known>) -> Vec<ReadTree> {
            let session = self.session();
            let of = |t: &SessionTree| {
                let key = (session.id.clone(), t.repository_id.clone());
                ReadTree { known: known.get(&key).cloned(), key, ticket: session.ticket_id.clone(), repository: t.github.clone().unwrap(), branch: t.branch.clone(), path: t.path.clone(), pull: t.pull.clone() }
            };
            session.worktrees.iter().map(of).collect()
        }

        fn read(&mut self, known: &mut HashMap<TreeKey, Known>) -> ListRead {
            let trees = self.trees(known);
            let read = read_list(&self.gh, Some(&self.git), &mut self.sessions, &trees, Readers::new(None, BTreeMap::new()), &Cancel::new());
            known.extend(read.known.iter().cloned());
            read
        }

        fn review_inputs(&self, cli: PathBuf) -> ReviewInputs {
            ReviewInputs { ticket: self.ticket.clone(), trees: review_trees(&self.ticket, &self.session()), reviewer: "codex", author: Some("claude".into()), cli, data: self.dir.join("data") }
        }

        fn review(&self, input: &ReviewInputs, run: &RunReview, cancel: &Cancel) -> Result<Reviewed, String> {
            review(Some(&self.gh), &self.git, Readers::new(None, BTreeMap::new()), input, run, &AtomicBool::new(false), cancel)
        }

        /// The fake CLI as `codex`, with these steps.
        fn codex(&self, steps: Value) -> PathBuf {
            let folder = self.dir.join("codex");
            std::fs::create_dir_all(&folder).unwrap();
            let program = folder.join(format!("codex{}", std::env::consts::EXE_SUFFIX));
            std::fs::copy(fake("commit-bird-fake-cli"), &program).unwrap();
            std::fs::write(folder.join("fake-cli-scenario.json"), json!({"steps": steps}).to_string()).unwrap();
            program
        }

        fn run_folders(&self) -> usize {
            std::fs::read_dir(self.dir.join("data").join(REVIEW_RUNS_DIR)).map_or(0, |entries| entries.count())
        }

        /// No meeting text, no folder of this PC and no token in `text`.
        fn assert_clean(&self, what: &str, text: &str) {
            for marker in MARKERS.iter().chain(&["PATH-MARKER", "TOKENMARKER", "Users cannot sign in"]) {
                assert!(!text.contains(marker), "{marker} is in {what}: {text}");
            }
        }
    }

    const ANSWER: &str = r#"{"verdict": "needs_changes", "summary": "One case is missing.", "findings": [{"repository": "api", "path": "login.txt", "line": 1, "severity": "high", "title": "An empty name is accepted", "detail": "Nothing checks it."}]}"#;

    // ---------- creating ----------

    #[test]
    fn one_press_creates_one_draft_for_each_change_repository() {
        let mut world = World::with_work(true);
        let dialog = world.dialog();
        assert_eq!((dialog.account.as_str(), &dialog.accounts[..]), ("alice", &["alice".to_string(), "bob".to_string()][..]));
        assert_eq!(world.progress(), Progress::Working);
        // `web` is public: its warnings have to be ticked, and the private board is not named.
        assert!(dialog.ready().unwrap_err().contains("web: read the warnings"));
        assert!(dialog.part("api").unwrap().body.contains("Refs acme/board#12") && !dialog.part("web").unwrap().body.contains("acme/board"));
        let mut dialog = dialog;
        dialog.part_mut("web").unwrap().understood = true;
        assert_eq!(dialog.ready().unwrap(), ["api", "web"]);
        for (name, _) in IDS {
            let job = world.job(&dialog, name, false);
            let commit = world.push(&job).unwrap();
            let made = world.create(&job).unwrap();
            assert_eq!((made.pull.head_sha.as_str(), made.pull.draft, made.found, made.unrecorded), (commit.as_str(), true, false, false));
            // It is in the session file at once, so nothing is lost when the next one fails.
            assert_eq!(world.session().worktrees.iter().find(|t| t.name == name).unwrap().pull, Some(made.pull));
            assert_eq!(world.progress(), if name == "api" { Progress::Working } else { Progress::Review });
        }
        assert_eq!(world.writes(), ["POST repos/acme/api/pulls", "POST repos/acme/web/pulls"]);
        let log = world.log();
        let bodies: Vec<&Value> = log.iter().filter(|c| c["method"] == "POST").map(|c| &c["body"]).collect();
        assert!(bodies.iter().all(|b| b["draft"] == true && b["head"] == BRANCH && b["base"] == "main" && b["title"] == "Repair the login"));
        assert_eq!(bodies[0]["body"], json!(dialog.part("api").unwrap().body), "what the dialog showed is what was sent");
        // Opening it again: nothing is left to press.
        let again = world.dialog();
        assert!(again.parts.iter().all(|p| matches!(p.step, CreateStep::Done(_))) && again.ready().is_err());
    }

    #[test]
    fn a_failed_second_repository_leaves_the_first_done_and_trying_again_only_creates() {
        let mut world = World::with_work(false);
        let dialog = world.dialog();
        let (api, web) = (world.job(&dialog, "api", false), world.job(&dialog, "web", false));
        world.push(&api).unwrap();
        world.create(&api).unwrap();
        world.push(&web).unwrap();
        world.fault("POST", "repos/acme/web/pulls", "before", "http422");
        let failed = world.create(&web).unwrap_err();
        assert!(failed.text.starts_with("The branch was pushed, but the pull request was not created.") && failed.retry == Retry::Again, "{failed:?}");
        assert!(world.session().worktrees[0].pull.is_some() && world.session().worktrees[1].pull.is_none());
        assert_eq!(world.progress(), Progress::Working);
        // Where the branch was pushed to is gone: a second push could not work.
        world.run(&world.folder("web"), &["remote", "set-url", "origin", world.dir.join("nowhere").to_str().unwrap()]);
        assert!(!world.create(&web).unwrap().found);
        assert_eq!((world.pulls("api"), world.pulls("web"), world.progress()), (1, 1, Progress::Review));
    }

    #[test]
    fn after_no_answer_the_next_press_reads_before_it_writes() {
        let mut world = World::with_work(false);
        let dialog = world.dialog();
        // It arrived, but the answer did not.
        let job = world.job(&dialog, "api", false);
        world.push(&job).unwrap();
        world.fault("POST", "repos/acme/api/pulls", "after", "unreachable");
        let failed = world.create(&job).unwrap_err();
        assert!(failed.retry == Retry::ReadFirst && failed.text.contains("it may be on GitHub"), "{failed:?}");
        let made = world.create(&world.job(&dialog, "api", true)).unwrap();
        assert!(made.found && world.pulls("api") == 1);
        // It did not arrive.
        let job = world.job(&dialog, "web", false);
        world.push(&job).unwrap();
        world.fault("POST", "repos/acme/web/pulls", "before", "unreachable");
        assert_eq!(world.create(&job).unwrap_err().retry, Retry::ReadFirst);
        // Still no answer: still nothing is written.
        world.fault("GET", "repos/acme/web/pulls", "before", "unreachable");
        let before = world.writes().len();
        let job = world.job(&dialog, "web", true);
        let failed = world.create(&job).unwrap_err();
        assert_eq!((failed.retry, world.writes().len()), (Retry::ReadFirst, before), "{failed:?}");
        assert!(!world.create(&job).unwrap().found);
        assert_eq!((world.pulls("web"), world.writes().len()), (1, 3));
    }

    #[test]
    fn a_push_without_an_answer_is_looked_for_before_it_is_sent_again() {
        let mut world = World::with_work(false);
        let dialog = world.dialog();
        // It is not there yet: it is sent.
        let job = world.job(&dialog, "api", true);
        let commit = world.push(&job).unwrap();
        assert_eq!(world.run(&world.dir.join("api.git"), &["rev-parse", BRANCH]), commit);
        // It is there: a push would run this hook and fail.
        world.pre_push("api", "echo stopped >&2\nexit 1");
        assert_eq!(world.push(&job).unwrap(), commit);
        // Another commit needs a fresh preview before even the hook runs.
        world.commit("api", "more.txt", "more\n", "More");
        let failed = world.push(&job).unwrap_err();
        assert!(failed.text.starts_with("The branch was not pushed.") && failed.text.contains("commits changed"), "{failed:?}");
        let reviewed = world.job(&world.dialog(), "api", true);
        assert!(!world.push(&reviewed).unwrap_err().text.contains("commits changed"));
        // The remote cannot be asked: nothing is said about it, and nothing is sent.
        world.run(&world.folder("web"), &["remote", "set-url", "origin", world.dir.join("nowhere").to_str().unwrap()]);
        let failed = world.push(&world.job(&dialog, "web", true)).unwrap_err();
        assert_eq!(failed.retry, Retry::ReadFirst);
        assert!(world.writes().is_empty());
    }

    #[test]
    fn a_pull_request_that_is_there_is_taken_and_a_closed_one_is_only_replaced_when_it_was_shown() {
        let mut world = World::with_work(false);
        let dialog = world.create_all();
        world.github(|s| s["repos"]["acme/api"]["pulls"][0]["state"] = json!("closed"));
        // Closed after the dialog was read: the person does not know, so no second one is made.
        let made = world.create(&world.job(&dialog, "api", false)).unwrap();
        assert_eq!((made.found, made.pull.state, world.pulls("api")), (true, PullState::Closed, 1));
        // The dialog says it, and then a press makes a new one.
        let dialog = world.dialog();
        let part = dialog.part("api").unwrap();
        assert!(part.step == CreateStep::Ready && part.updating().is_none() && part.notes.iter().any(|n| n.contains("was closed without a merge")), "{part:?}");
        let made = world.create(&world.job(&dialog, "api", false)).unwrap();
        assert_eq!((made.found, made.pull.state, world.pulls("api")), (false, PullState::Open, 2));
        // New commits after the draft: the press pushes them and finds the same pull request.
        world.commit("web", "more.txt", "more\n", "More");
        let dialog = world.dialog();
        let part = dialog.part("web").unwrap();
        assert_eq!((&part.step, &part.commits[..]), (&CreateStep::Ready, &["More".to_string()][..]));
        let job = world.job(&dialog, "web", false);
        let commit = world.push(&job).unwrap();
        let made = world.create(&job).unwrap();
        assert!(made.found && made.pull.head_sha == commit && world.pulls("web") == 1);
        assert_eq!(part.updating(), Some(made.pull.number));
        // An update must never turn into a new draft with an unseen body.
        world.github(|s| s["repos"]["acme/web"]["pulls"] = json!([]));
        let before = world.writes().len();
        assert!(world.push(&job).unwrap_err().text.contains("before pushing"));
        assert!(world.create(&job).unwrap_err().text.contains("another draft"));
        assert_eq!(world.writes().len(), before);
    }

    #[test]
    fn a_repository_that_cannot_be_sent_says_why_and_nothing_is_written() {
        let mut world = World::new(false);
        let step = |world: &World, name: &str| world.dialog().part(name).unwrap().clone();
        assert_eq!(step(&world, "api").step, CreateStep::NoCommits);
        assert!(world.dialog().ready().unwrap_err().contains("nothing to create"));
        world.change(|s| s.worktrees[0].no_change = true);
        assert_eq!(step(&world, "api").step, CreateStep::NotNeeded);
        // Files that are not committed are counted, also new ones.
        world.commit("web", "login.txt", "fixed\n", "Repair");
        std::fs::write(world.folder("web").join("login.txt"), "again\n").unwrap();
        std::fs::write(world.folder("web").join("new.txt"), "new\n").unwrap();
        assert_eq!(uncommitted_text(step(&world, "web").uncommitted).unwrap(), "2 files are not committed and will not be in it.");
        world.run(&world.folder("web"), &["checkout", "--quiet", "-b", "other"]);
        let part = step(&world, "web");
        assert!(matches!(&part.step, CreateStep::Failed { text, retry: Retry::Again } if text.contains("Another branch is checked out")) && !part.checked, "{part:?}");
        world.change(|s| s.worktrees[1].github = None);
        assert!(matches!(step(&world, "web").step, CreateStep::Failed { text, .. } if text.contains("no GitHub address")));
        std::fs::remove_dir_all(world.folder("api")).unwrap();
        world.change(|s| s.worktrees[0].no_change = false);
        assert!(matches!(step(&world, "api").step, CreateStep::Failed { text, .. } if text.contains("not there any more")));
        // A session that was closed meanwhile.
        let job = PartJob { closed: Vec::new(), ..world.job(&world.dialog(), "api", false) };
        world.change(|s| s.closed = true);
        assert!(world.push(&job).unwrap_err().text.contains("is closed") && world.create(&job).unwrap_err().text.contains("is closed"));
        assert!(world.writes().is_empty());
    }

    #[test]
    fn draft_commit_body_requires_acknowledgement_without_copying_the_message() {
        let world = World::with_work(false);
        world.commit("api", "further.txt", "more\n", "Address feedback\n\nBODY-MARKER\n\nResolves: private-board/backlog#1234.");
        let mut dialog = world.dialog();
        let part = dialog.part("api").unwrap();
        assert_eq!(part.commits, ["Repair the sign-in form", "Address feedback"]);
        assert_eq!(part.warnings, [PullWarning::CommitCloses { words: "Resolves private-board/backlog#1234".into() }]);
        assert!(dialog.can_send(part).unwrap_err().contains("read the warnings"));
        assert!(!format!("{part:?}").contains("BODY-MARKER"));
        assert!(!part.body.contains("private-board"));
        dialog.set_body(&world.ticket, "api", "Reviewed text");
        dialog.set_option(&world.ticket, CreateOption::TicketText, true);
        let part = dialog.part("api").unwrap();
        assert!(!part.understood && !part.warnings.is_empty());
        dialog.acknowledge("api", true);
        assert!(dialog.can_send(dialog.part("api").unwrap()).is_ok());
        let mut state = WorkbenchState { all_tickets: Arc::new(vec![world.ticket.clone()]), ..Default::default() };
        state.pulls.create = Some(dialog);
        let shown = pulls_json(&state).to_string();
        assert!(shown.contains("may close an issue") && !shown.contains("BODY-MARKER") && !shown.contains("private-board"));
        assert!(world.writes().is_empty());
    }

    #[test]
    fn draft_preview_reads_only_committed_changes_and_keeps_the_patch_local() {
        let world = World::with_work(false);
        let folder = world.folder("api");
        world.commit("api", "draft-secret.txt", "DIFF-MARKER\n", "Second change");
        std::fs::write(folder.join("draft-secret.txt"), "STAGED-MARKER\n").unwrap();
        world.run(&folder, &["add", "draft-secret.txt"]);
        std::fs::write(folder.join("login.txt"), "LOCAL-MARKER\n").unwrap();
        std::fs::write(folder.join("untracked.txt"), "NEW-MARKER\n").unwrap();
        let mut dialog = world.dialog();
        let part = dialog.parts.iter_mut().find(|p| p.repository == "api").unwrap();
        assert!(part.can_preview());
        part.edited = true;
        part.body = "A custom draft".into();
        let mut preview = part.preview();
        let job = world.job(&dialog, "api", false);
        let before = world.log().len();
        let diff = draft_diff(&world.git, &mut world.sessions.clone(), &job, &Cancel::new()).unwrap();
        assert_eq!(world.log().len(), before);
        assert_eq!(diff.paths(), ["draft-secret.txt", "login.txt"]);
        let lines = format!("{diff:?}");
        assert!(lines.contains("DIFF-MARKER") && !lines.contains("STAGED-MARKER") && !lines.contains("LOCAL-MARKER"));
        preview.read = Some(Ok(diff));
        dialog.preview = Some(preview);
        assert!(dialog.ready().unwrap_err().contains("Return to the draft"));
        let mut state = WorkbenchState { all_tickets: Arc::new(vec![world.ticket.clone()]), ..Default::default() };
        state.pulls.create = Some(dialog);
        let json = pulls_json(&state);
        assert_eq!(json["create"]["preview"]["diff"], json!({"files": 2, "cut": false}));
        for private in ["draft-secret.txt", "DIFF-MARKER", "A custom draft"] {
            assert!(!json.to_string().contains(private));
        }
        let mut dialog = state.pulls.create.take().unwrap();
        dialog.preview = None;
        assert_eq!(dialog.part("api").unwrap().body, "A custom draft");
        world.commit("api", "login.txt", "new head\n", "Later");
        assert!(draft_diff(&world.git, &mut world.sessions.clone(), &job, &Cancel::new()).unwrap_err().contains("commit changed"));
        assert!(world.writes().is_empty());
    }

    #[test]
    fn draft_preview_honors_the_selected_base_and_never_substitutes_a_missing_branch() {
        let mut world = World::with_work(false);
        let folder = world.folder("api");
        world.run(&folder, &["update-ref", "refs/remotes/origin/develop", "HEAD"]);
        world.commit("api", "second.txt", "next\n", "Second change");
        let mut dialog = world.dialog();
        let id = dialog.part("api").unwrap().repository_id.clone();
        let mut check = world.check_job();
        check.bases.insert(id.clone(), "develop".into());
        dialog.apply(&world.ticket, check_create(&world.gh, &world.git, &check, &Cancel::new()));
        let job = world.job(&dialog, "api", false);
        assert!(dialog.part("api").unwrap().can_preview());
        let diff = draft_diff(&world.git, &mut world.sessions.clone(), &job, &Cancel::new()).unwrap();
        assert_eq!(diff.paths(), ["second.txt"]);
        world.run(&folder, &["update-ref", "refs/remotes/origin/develop", "HEAD"]);
        assert!(draft_diff(&world.git, &mut world.sessions.clone(), &job, &Cancel::new()).unwrap_err().contains("base changed"));
        assert!(world.push(&job).unwrap_err().text.contains("base changed"));
        assert!(world.run(&world.dir.join("api.git"), &["branch", "--list", BRANCH]).is_empty());
        check.bases.insert(id, "not-fetched".into());
        dialog.apply(&world.ticket, check_create(&world.gh, &world.git, &check, &Cancel::new()));
        let part = dialog.part("api").unwrap();
        assert!(!part.can_preview());
        assert!(matches!(&part.step, CreateStep::Failed { text, .. } if text.contains("Fetch the selected base")));
        assert!(world.writes().is_empty());
    }

    #[test]
    fn draft_preview_for_an_update_starts_at_the_published_head() {
        let mut world = World::with_work(false);
        world.create_all();
        world.commit("web", "later.txt", "new work\n", "Follow up");
        let dialog = world.dialog();
        let part = dialog.part("web").unwrap();
        assert!(part.can_preview() && part.updating().is_some());
        let job = world.job(&dialog, "web", false);
        let before = world.log().len();
        let diff = draft_diff(&world.git, &mut world.sessions.clone(), &job, &Cancel::new()).unwrap();
        assert_eq!(diff.paths(), ["later.txt"]);
        assert_eq!(world.log().len(), before);
        // An external push invalidates the preview. A lost answer may still
        // recover when the published and reviewed commits are identical.
        world.run(&world.folder("web"), &["push", "--quiet", "origin", BRANCH]);
        assert!(world.push(&job).unwrap_err().text.contains("before pushing"));
        assert_eq!(world.push(&world.job(&dialog, "web", true)).unwrap(), job.head);
        world.change(|s| s.closed = true);
        assert!(draft_diff(&world.git, &mut world.sessions.clone(), &job, &Cancel::new()).unwrap_err().contains("closed"));
    }

    #[test]
    fn changed_or_multiple_git_destinations_never_get_the_branch() {
        let mut world = World::with_work(false);
        let dialog = world.dialog();
        let job = world.job(&dialog, "api", false);
        let path = world.folder("api");
        let first = world.dir.join("api.git");
        let other = world.dir.join("web.git");
        world.run(&path, &["remote", "set-url", "--push", "origin", other.to_str().unwrap()]);
        assert!(world.push(&job).unwrap_err().text.contains("URLs for origin"));
        world.run(&path, &["remote", "set-url", "--push", "origin", first.to_str().unwrap()]);
        world.run(&path, &["remote", "set-url", "--add", "--push", "origin", other.to_str().unwrap()]);
        assert!(world.push(&job).unwrap_err().text.contains("URLs for origin"));
        assert!(!world.dialog().part("api").unwrap().checked);
        world.run(&path, &["config", "--unset-all", "remote.origin.pushurl"]);
        world.run(&path, &["remote", "set-url", "origin", other.to_str().unwrap()]);
        assert_eq!(world.push(&world.job(&dialog, "api", true)).unwrap_err().retry, Retry::ReadFirst);
        for bare in [first, other] {
            assert!(world.run(&bare, &["branch", "--list", BRANCH]).is_empty());
        }
        assert!(world.writes().is_empty());
    }

    #[test]
    fn preview_is_bound_to_the_original_session_account_and_push_target() {
        let mut world = World::with_work(true);
        let mut dialog = world.dialog();
        let job = world.job(&dialog, "api", false);
        world.change(|session| session.worktrees[0].github = Some("acme/web".into()));
        assert!(world.push(&job).unwrap_err().text.contains("repository or branch changed"));
        world.change(|session| session.worktrees[0].github = Some("acme/api".into()));
        world.github(|s| s["repos"]["acme/api"]["permissions"]["alice"] = json!("read"));
        assert!(world.push(&job).unwrap_err().text.contains("write access"));
        world.github(|s| {
            s["repos"]["acme/api"]["permissions"]["alice"] = json!("write");
            s["repos"]["acme/api"]["private"] = json!(false);
        });
        assert!(world.push(&job).unwrap_err().text.contains("visibility changed"));
        world.github(|s| s["repos"]["acme/api"]["private"] = json!(true));
        let mut owners = WorkspaceStore::new(world.dir.join("data"));
        owners.load().unwrap();
        let owner = owners.add(Workspace::new(commit_bird_core::workbench::WorkspaceKind::Organization, "Acme", "alice", "acme")).unwrap();
        world.change(|session| session.workspace = owner.id.clone());
        assert!(world.push(&job).is_err());
        dialog.owner = Some(owner);
        let job = PartJob::new(&dialog, dialog.part("api").unwrap(), &owners, false);
        std::fs::remove_file(owners.file()).unwrap();
        let before = world.log().len();
        assert!(world.push(&job).unwrap_err().text.contains("original GitHub account"));
        assert_eq!(world.log().len(), before);
        assert!(world.run(&world.dir.join("api.git"), &["branch", "--list", BRANCH]).is_empty());
        assert!(world.writes().is_empty());
    }

    #[test]
    fn retrying_a_draft_checks_access_visibility_and_the_remote_commit_without_pushing() {
        let mut world = World::with_work(true);
        let dialog = world.dialog();
        let job = world.job(&dialog, "api", false);
        assert_eq!(world.push(&job).unwrap(), job.head);
        world.github(|s| s["repos"]["acme/api"]["permissions"]["alice"] = json!("read"));
        assert!(world.create(&job).unwrap_err().text.contains("write access"));
        world.github(|s| {
            s["repos"]["acme/api"]["permissions"]["alice"] = json!("write");
            s["repos"]["acme/board"]["private"] = json!(false);
        });
        assert!(world.create(&job).unwrap_err().text.contains("linked board"));
        world.github(|s| s["repos"]["acme/board"]["private"] = json!(true));
        world.commit("api", "new.txt", "later
", "A newer change");
        world.run(&world.folder("api"), &["push", "--quiet", "origin", BRANCH]);
        let failed = world.create(&world.job(&dialog, "api", true)).unwrap_err();
        assert!(failed.text.contains("changed after the push") && failed.retry == Retry::ReadFirst, "{failed:?}");
        assert!(world.writes().is_empty());
        let fresh = world.dialog();
        let latest = world.job(&fresh, "api", false);
        assert_eq!(world.create(&latest).unwrap().pull.head_sha, latest.head);
        assert_eq!(world.writes(), ["POST repos/acme/api/pulls"]);
    }

    #[test]
    fn the_right_account_is_used_and_the_active_one_never_changes() {
        let mut world = World::with_work(false);
        // In Personal the first account that can push to every repository.
        world.github(|s| s["repos"]["acme/web"]["permissions"] = json!({"alice": "read", "bob": "write"}));
        world.github(|s| s["repos"]["acme/api"]["permissions"] = json!({"alice": "write", "bob": "write"}));
        let dialog = world.create_all();
        assert_eq!(dialog.account, "bob");
        let log = world.log();
        let posts: Vec<&Value> = log.iter().filter(|c| c["method"] == "POST").collect();
        assert!(posts.len() == 2 && posts.iter().all(|c| c["account"] == "bob"));
        assert!(log.iter().all(|c| c["args"][1] != "switch" && c["refused"] != true), "{log:?}");
        // The person may choose another one; then it says what that one cannot do.
        let chosen = check_create(&world.gh, &world.git, &CheckJob { wanted: Some("alice".into()), ..world.check_job() }, &Cancel::new());
        assert_eq!(chosen.account, "alice");
        assert!(chosen.parts[1].notes.iter().any(|n| n.contains("can only read acme/web")), "{:?}", chosen.parts[1].notes);
        // A failed refresh must not substitute a usable account or let Retry use old access.
        let lost = check_create(&world.gh, &world.git, &CheckJob { wanted: Some("vanished".into()), ..world.check_job() }, &Cancel::new());
        assert!(lost.account.is_empty() && lost.problem.is_some());
        let mut stale = dialog;
        stale.apply(&world.ticket, lost);
        assert_eq!(stale.account, "bob");
        let problem = stale.problem.clone().unwrap();
        assert_eq!(stale.ready(), Err(problem.clone()));
        assert_eq!(stale.can_send(stale.part("api").unwrap()), Err(problem));
        // In a workspace its own account, and no other is tried.
        let before = world.log().len();
        let fixed = check_create(&world.gh, &world.git, &CheckJob { workspace: Some("alice".into()), wanted: Some("bob".into()), ..world.check_job() }, &Cancel::new());
        assert_eq!((fixed.account.as_str(), &fixed.accounts[..]), ("alice", &["alice".to_string()][..]));
        assert!(world.log()[before..].iter().all(|c| c["args"][0] != "api" || c["account"] == "alice"));
        let mut readers = Readers::new(Some("bob".into()), BTreeMap::new());
        world.github(|s| s["repos"]["acme/api"]["permissions"] = json!({"alice": "write"}));
        let before = world.log().len();
        let refused = read_view(&world.gh, "acme/api", 4, None, &mut readers, &Cancel::new()).unwrap_err();
        assert!(matches!(refused, GhError::NoAccess) && world.log()[before..].iter().all(|c| c["account"] != "alice"));
        // Personal finds the one that can see it, and remembers it.
        let mut readers = Readers::new(None, BTreeMap::from([("acme/api".to_string(), "bob".to_string())]));
        read_view(&world.gh, "acme/api", 4, None, &mut readers, &Cancel::new()).unwrap();
        assert_eq!(readers.known["acme/api"], "alice");
    }

    #[test]
    fn nothing_of_the_meeting_no_folder_and_no_token_gets_into_a_text() {
        let mut world = World::with_work(true);
        // A hook that names a folder, and a remote in one.
        let hook = world.pre_push("api", "echo \"look at $(pwd)/secret plan.txt\" >&2\nexit 1");
        world.run(&world.folder("web"), &["remote", "set-url", "origin", world.dir.join("nowhere").to_str().unwrap()]);
        let mut dialog = world.dialog();
        for (name, _) in IDS {
            let failed = world.push(&world.job(&dialog, name, false)).unwrap_err();
            world.assert_clean("the error of the push", &failed.text);
            dialog.part_mut(name).unwrap().step = CreateStep::Failed { text: failed.text, retry: failed.retry };
        }
        std::fs::remove_file(hook).unwrap();
        let job = world.job(&dialog, "api", false);
        world.push(&job).unwrap();
        world.create(&job).unwrap();
        world.assert_clean("a body", &dialog.parts.iter().map(|p| p.body.clone()).collect::<String>());
        let log: String = world.log().iter().map(|c| format!("{}\n{}\n", c["path"], c["body"])).collect();
        world.assert_clean("the log of the fake", &log);
        assert!(!world.log_text().contains("TOKENMARKER"));
        // state.json, with a body the person wrote.
        dialog.set_body(&world.ticket, "api", "BODY-MARKER");
        let mut state = WorkbenchState { all_tickets: Arc::new(vec![world.ticket.clone()]), ..Default::default() };
        state.pulls.create = Some(dialog);
        let json = pulls_json(&state).to_string();
        world.assert_clean("state.json", &json);
        assert!(!json.contains("BODY-MARKER") && json.contains(&text_hash("BODY-MARKER")));
        // The ticket text is only in it when the person ticks it. Never the rest.
        let mut dialog = world.dialog();
        dialog.set_option(&world.ticket, CreateOption::TicketText, true);
        let web = dialog.part("web").unwrap();
        assert!(web.body.contains("Users cannot sign in") && !MARKERS.iter().any(|m| web.body.contains(m)));
        assert!(web.warnings.contains(&PullWarning::MeetingText) && !web.understood);
        assert!(!web.checked && !dialog.can_acknowledge(web) && dialog.can_send(web).is_err());
        dialog.acknowledge("web", true);
        assert!(!dialog.part("web").unwrap().understood);

        // Repairing the origin must leave the warning visible and require a fresh press.
        world.run(&world.folder("web"), &["remote", "set-url", "origin", world.dir.join("web.git").to_str().unwrap()]);
        dialog.apply(&world.ticket, world.check());
        let web = dialog.part("web").unwrap();
        assert!(dialog.can_acknowledge(web) && web.warnings.contains(&PullWarning::MeetingText));
        assert!(!web.understood && dialog.can_send(web).is_err());
        dialog.acknowledge("web", true);
        assert!(dialog.can_send(dialog.part("web").unwrap()).is_ok());

        let before = dialog.part_mut("web").unwrap().change_base("develop".into());
        assert_eq!(before, "main");
        let mut read = world.check();
        read.parts.iter_mut().find(|p| p.repository == "web").unwrap().base = "develop".into();
        dialog.apply(&world.ticket, read);
        assert!(!dialog.part("web").unwrap().understood);
        dialog.acknowledge("web", true);
        let mut replacement = world.check();
        let target = replacement.parts.iter_mut().find(|p| p.repository == "web").unwrap();
        target.base = "develop".into();
        target.closed.push(7);
        dialog.apply(&world.ticket, replacement);
        assert!(!dialog.part("web").unwrap().understood);
    }

    #[test]
    fn the_dialog_keeps_what_the_person_typed_and_asks_again_for_new_warnings() {
        let world = World::with_work(true);
        let mut dialog = world.dialog();
        dialog.part_mut("web").unwrap().understood = true;
        dialog.set_body(&world.ticket, "api", "My own words.\r\nTwo lines.\u{7}");
        dialog.title = "My title".into();
        dialog.set_option(&world.ticket, CreateOption::TicketText, true);
        let (api, web) = (dialog.part("api").unwrap(), dialog.part("web").unwrap());
        assert_eq!((api.body.as_str(), api.edited, web.understood), ("My own words.\nTwo lines.", true, false));
        dialog.apply(&world.ticket, world.check());
        assert_eq!((dialog.title.as_str(), dialog.part("api").unwrap().body.as_str()), ("My title", "My own words.\nTwo lines."));
        assert!(dialog.part("web").unwrap().options.include_ticket_text);
        dialog.title = " ".into();
        assert!(dialog.ready().unwrap_err().contains("title"));
        dialog.title = "x".into();
        dialog.set_body(&world.ticket, "api", &"x".repeat(PULL_BODY_MAX + 1));
        assert!(dialog.ready().unwrap_err().contains("too long"));
        // Without an answer of GitHub it shows what git knows, and a press says the reason.
        std::fs::remove_file(&world.gh).unwrap();
        let offline = world.dialog();
        assert!(offline.problem.is_some() && offline.parts.len() == 2 && offline.part("api").unwrap().commits.len() == 1);
        assert_eq!(offline.ready().unwrap_err(), offline.problem.unwrap());
    }

    // ---------- reading ----------

    #[test]
    fn reads_find_every_merge_use_etags_and_never_write() {
        let mut world = World::with_work(false);
        let mut known = HashMap::new();
        // Before there is one, the last commits are known for the reviews.
        assert_eq!(world.read(&mut known).heads.len(), 2);
        world.create_all();
        let writes = world.writes().len();
        let read = world.read(&mut known);
        assert!(read.error.is_none() && read.problems.is_empty() && read.changed.is_empty(), "{read:?}");
        let file = std::fs::read_dir(world.dir.join("data/sessions")).unwrap().flatten().find(|f| f.path().extension().is_some_and(|e| e == "json")).unwrap().path();
        let before = std::fs::read(&file).unwrap();
        // Nothing changed: every question carries the ETag of the last answer.
        let calls = world.log().len();
        world.read(&mut known);
        let asked: Vec<Value> = world.log()[calls..].iter().filter(|c| c["args"][0] == "api").cloned().collect();
        assert!(asked.len() == 8 && asked.iter().all(|c| c["args"].to_string().contains("If-None-Match")), "{asked:?}");
        assert_eq!(std::fs::read(&file).unwrap(), before, "the session file is written only for a change");
        world.merge("api");
        assert_eq!(world.read(&mut known).changed, BTreeSet::from([world.ticket.id.clone()]));
        assert_eq!(world.progress(), Progress::Review, "one merge does not finish the ticket");
        world.merge("web");
        world.read(&mut known);
        assert_eq!(world.progress(), Progress::Done);
        assert_eq!(world.writes().len(), writes);
        // A pull request that GitHub does not list any more stays in the session.
        world.github(|s| s["repos"]["acme/web"]["pulls"] = json!([]));
        world.read(&mut known);
        assert!(world.session().worktrees.iter().all(|t| t.pull.is_some()));
    }

    #[test]
    fn a_read_stops_at_once_and_keeps_newer_things() {
        let mut world = World::with_work(false);
        world.create_all();
        world.merge("api");
        // Written after this read asked.
        world.change(|s| s.worktrees[0].pull.as_mut().unwrap().checked_at = i64::MAX);
        let mut known = HashMap::new();
        assert!(world.read(&mut known).changed.is_empty());
        world.fault("GET", "repos/acme/api/pulls", "before", "rate_limit");
        let calls = world.log().len();
        let read = world.read(&mut known);
        assert!(matches!(read.error, Some(GhError::RateLimited { .. })), "{:?}", read.error);
        assert!(world.log()[calls..].iter().filter(|c| c["args"][0] == "api").count() == 1, "the rest is not asked");
        let cancel = Cancel::new();
        cancel.cancel();
        let trees = world.trees(&known);
        let read = read_list(&world.gh, None, &mut world.sessions, &trees, Readers::new(None, BTreeMap::new()), &cancel);
        assert_eq!(read.error, Some(GhError::Cancelled));
        // One repository that cannot be read does not stop the other.
        world.github(|s| s["repos"]["acme/api"]["permissions"] = json!({}));
        let read = world.read(&mut known);
        assert!(read.error.is_none() && read.problems.len() == 1 && read.known.len() == 1, "{read:?}");
    }

    #[test]
    fn the_page_gets_the_diff_the_checks_and_the_reviews() {
        let mut world = World::with_work(false);
        world.create_all();
        let head = world.session().worktrees[0].pull.clone().unwrap().head_sha;
        world.github(|s| {
            s["repos"]["acme/api"]["files"] = json!({BRANCH: [{"filename": "login.txt", "status": "added", "additions": 1, "deletions": 0, "patch": "@@ -0,0 +1 @@\n+fixed"}]});
            s["repos"]["acme/api"]["checks"] = json!({&head: {"check_runs": [{"name": "build", "status": "completed", "conclusion": "failure"}], "statuses": []}});
        });
        let mut readers = Readers::new(None, BTreeMap::new());
        let kept = read_view(&world.gh, "acme/api", 4, None, &mut readers, &Cancel::new()).unwrap();
        let view = kept.view();
        assert_eq!((view.details.checks.text().as_str(), view.diff.paths(), view.details.pull.number), ("1 failed", vec!["login.txt".to_string()], 4));
        assert!(view.opened_at.is_some());
        // The text as it was sent, and outside text cannot hide or reorder anything.
        let mut sent = String::new();
        world.github(|s| sent = s["repos"]["acme/api"]["pulls"][0]["body"].as_str().unwrap().to_string());
        assert_eq!(view.body, shown_text(&sent));
        assert!(view.body.contains("Repair the sign-in form"), "{}", view.body);
        assert_eq!(shown_text("One\r\nt\u{202e}wo\u{7}\n\n"), "One\nt\u{fffd}wo\u{fffd}");
        assert!(shown_text(&"long line\n".repeat(20_000)).len() <= PULL_BODY_MAX + '…'.len_utf8());
        let calls = world.log().len();
        assert_eq!(read_view(&world.gh, "acme/api", 4, Some(&kept), &mut readers, &Cancel::new()).unwrap().view().diff, view.diff);
        let asked = world.log()[calls..].iter().filter(|c| c["args"][0] == "api").all(|c| c["args"].to_string().contains("If-None-Match"));
        assert!(asked);
        // The same from git, before there is a pull request.
        let tree = world.session().worktrees[1].clone();
        std::fs::write(tree.path.join("new.txt"), "new\n").unwrap();
        let changes = read_changes(&world.git, &tree, &Cancel::new()).unwrap();
        assert_eq!((changes.diff.paths(), changes.uncommitted), (vec!["login.txt".to_string()], 1));
    }

    #[test]
    fn a_ticket_moves_only_when_every_repository_is_ready_and_a_shared_one_is_only_offered() {
        for shared in [false, true] {
            let mut world = World::with_work(shared);
            let mut w = WorkbenchServices::new(world.dir.join("data"));
            let mut state = WorkbenchState::default();
            let mut offer = |world: &World, status: TicketStatus| {
                w.sessions.load().unwrap();
                state.code.sessions = Arc::new(w.sessions.list());
                state.all_tickets = Arc::new(vec![Ticket { status, ..world.ticket.clone() }]);
                w.publish_pulls(&mut state);
                state.pulls.tickets[&world.ticket.id].clone()
            };
            let at_first = offer(&world, TicketStatus::InProgress);
            assert_eq!((at_first.offer, at_first.notes.len()), (None, 2));
            let dialog = world.dialog();
            let job = world.job(&dialog, "api", false);
            world.push(&job).unwrap();
            world.create(&job).unwrap();
            assert_eq!(offer(&world, TicketStatus::InProgress).offer, None);
            // The other one is marked: that counts too.
            world.change(|s| s.worktrees[1].no_change = true);
            assert_eq!(offer(&world, TicketStatus::InProgress).offer, Some(TicketStatus::Review));
            world.change(|s| s.worktrees[1].no_change = false);
            let job = world.job(&dialog, "web", false);
            world.push(&job).unwrap();
            world.create(&job).unwrap();
            assert_eq!(offer(&world, TicketStatus::InProgress).offer, Some(TicketStatus::Review));
            assert_eq!(offer(&world, TicketStatus::Review).offer, None);
            let mut known = HashMap::new();
            world.merge("api");
            world.read(&mut known);
            assert_eq!(offer(&world, TicketStatus::Review).offer, None);
            world.merge("web");
            world.read(&mut known);
            assert_eq!(offer(&world, TicketStatus::Review).offer, Some(TicketStatus::Done));
            // A Change repository that has no worktree keeps the ticket back.
            world.change(|s| drop(s.worktrees.pop()));
            assert_eq!(offer(&world, TicketStatus::Review).offer, None);
        }
    }

    // ---------- reviews ----------

    #[test]
    fn the_reviewer_is_never_the_author() {
        let both = ["claude", "codex"];
        assert_eq!(choose_reviewer(Some("claude"), None, &both), Ok("codex"));
        assert_eq!(choose_reviewer(Some("codex"), None, &both), Ok("claude"));
        // The one from Settings, unless it wrote the code or is not there.
        assert_eq!(choose_reviewer(None, Some("codex"), &both), Ok("codex"));
        assert_eq!(choose_reviewer(Some("claude"), Some("claude"), &both), Ok("codex"));
        assert_eq!(choose_reviewer(None, Some("codex"), &["claude"]), Ok("claude"));
        // With one CLI there is a sentence, and so no run.
        for author in ["claude", "Claude Code"] {
            let reason = choose_reviewer(Some(author), Some("claude"), &["claude"]).unwrap_err();
            assert!(reason.contains("Codex"), "{reason}");
        }
        assert!(choose_reviewer(None, None, &[]).is_err());
    }

    #[test]
    fn a_review_gets_only_its_files_and_is_out_of_date_when_the_branch_moves() {
        let mut world = World::with_work(false);
        let input = world.review_inputs(PathBuf::new());
        let seen = Mutex::new(Vec::new());
        let run = |job: &ReviewJob, _: &Cancel| {
            let mut files = vec![std::fs::read_to_string(job.folder.join("REVIEW.md")).unwrap()];
            files.extend(std::fs::read_dir(job.folder.join("diffs")).unwrap().flatten().map(|f| std::fs::read_to_string(f.path()).unwrap()));
            assert_eq!((std::fs::read_dir(&job.folder).unwrap().count(), files.len(), job.timeout), (2, 3, REVIEW_TIMEOUT));
            *seen.lock().unwrap() = files;
            Ok(ANSWER.to_string())
        };
        let first = world.review(&input, &run, &Cancel::new()).unwrap();
        assert!(first.moved.is_empty() && first.review.findings.len() == 1 && first.review.author.as_deref() == Some("claude"));
        let files = seen.lock().unwrap().concat();
        assert!(files.contains("Repair the login") && files.contains("+fixed"));
        for hidden in ["EXCERPT-MARKER", "MEETING-TITLE-MARKER", "PATH-MARKER"] {
            assert!(!files.contains(hidden), "{hidden}");
        }
        let heads = |world: &World| IDS.map(|(name, _)| (name.to_string(), world.run(&world.folder(name), &["rev-parse", "HEAD"]))).to_vec();
        assert!(!first.review.out_of_date(&heads(&world)));
        // A commit while it runs.
        let during = |_: &ReviewJob, _: &Cancel| {
            world.commit("web", "more.txt", "more\n", "More");
            Ok(ANSWER.to_string())
        };
        let moved = world.review(&input, &during, &Cancel::new()).unwrap();
        assert_eq!(moved.moved, ["web"]);
        assert!(moved.review.out_of_date(&heads(&world)) && first.review.out_of_date(&heads(&world)));
        // The same with pull requests: their commit on GitHub counts, also one from elsewhere.
        world.create_all();
        let input = world.review_inputs(PathBuf::new());
        let elsewhere = |_: &ReviewJob, _: &Cancel| {
            let other = world.dir.join("elsewhere");
            world.run(&world.dir, &["clone", "--quiet", "-b", BRANCH, world.dir.join("api.git").to_str().unwrap(), other.to_str().unwrap()]);
            std::fs::write(other.join("theirs.txt"), "theirs\n").unwrap();
            world.run(&other, &["add", "."]);
            world.run(&other, &["commit", "--quiet", "-m", "Theirs"]);
            world.run(&other, &["push", "--quiet"]);
            Ok(ANSWER.to_string())
        };
        assert_eq!(world.review(&input, &elsewhere, &Cancel::new()).unwrap().moved, ["api"]);
        assert_eq!(world.writes().len(), 2, "a review writes nothing to GitHub");
        assert_eq!(world.run_folders(), 0);
    }

    #[test]
    fn an_answer_that_is_not_the_agreed_json_is_an_error_and_the_folder_is_always_removed() {
        let world = World::with_work(false);
        let input = world.review_inputs(PathBuf::new());
        for answer in ["Looks good to me!", "{}", r#"{"verdict": "approve", "summary": "", "findings": []}"#, ""] {
            let said = world.review(&input, &|_, _| Ok(answer.to_string()), &Cancel::new()).unwrap_err();
            assert!(!said.is_empty() && world.run_folders() == 0, "{answer}");
        }
        let said = world.review(&input, &|job, _| Err(format!("The review failed: cannot read {}", job.folder.display())), &Cancel::new()).unwrap_err();
        world.assert_clean("the error of the review", &said);
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| world.review(&input, &|_, _| panic!("in a test"), &Cancel::new())));
        assert!(panicked.is_err() && world.run_folders() == 0);
        // Another live review and unmarked data must survive this run.
        let active = ReviewFiles::new(&input.data, &[("REVIEW.md".into(), "private".into())]).unwrap();
        let saved = input.data.join(REVIEW_RUNS_DIR).join("old/diffs");
        std::fs::create_dir_all(&saved).unwrap();
        std::fs::write(saved.join("keep.patch"), b"saved").unwrap();
        world.review(&input, &|_, _| Ok(ANSWER.into()), &Cancel::new()).unwrap();
        assert_eq!(std::fs::read(active.path().join("REVIEW.md")).unwrap(), b"private");
        drop(active);
        assert_eq!(world.run_folders(), 1);
        assert_eq!(std::fs::read(saved.join("keep.patch")).unwrap(), b"saved");
    }

    #[test]
    fn the_real_runner_reviews_with_the_fake_cli_and_a_cancel_ends_everything() {
        let world = World::with_work(false);
        let answer = json!([{"review": serde_json::from_str::<Value>(ANSWER).unwrap()}]);
        let done = world.review(&world.review_inputs(world.codex(answer)), &run_headless, &Cancel::new()).unwrap();
        assert_eq!((done.review.reviewer.as_str(), done.review.findings.len()), ("codex", 1));
        // It starts a child and waits. The child keeps writing in the folder of the run, so the
        // folder can only be gone for good when the child is gone too.
        let input = world.review_inputs(world.codex(json!([{"child": "beat.txt"}, {"wait_ms": 60_000}])));
        let (cancel, runs) = (Cancel::new(), world.dir.join("data").join(REVIEW_RUNS_DIR));
        let beats = || std::fs::read_dir(&runs).into_iter().flatten().flatten().any(|run| run.path().join("beat.txt").is_file());
        let begin = std::time::Instant::now();
        let said = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !beats() && begin.elapsed() < Duration::from_secs(30) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                cancel.cancel();
            });
            world.review(&input, &run_headless, &cancel).unwrap_err()
        });
        assert!(said.contains("stopped") && begin.elapsed() < Duration::from_secs(25), "{said}");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(world.run_folders(), 0);
        // A run that takes too long ends by itself.
        let folder = world.dir.join("slow");
        std::fs::create_dir(&folder).unwrap();
        let job = ReviewJob { cli: "codex", program: input.cli.clone(), folder: folder.clone(), timeout: Duration::from_millis(700), output_max: 1024 };
        assert!(run_headless(&job, &Cancel::new()).unwrap_err().contains("too long"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    // ---------- the comment ----------

    #[test]
    fn a_retry_matches_only_this_accounts_comment_and_checks_every_available_page() {
        let mut world = World::with_work(false);
        world.create_all();
        let mut job = world.comment_job("One more case.");
        let other = json!({"user":{"login":"bob"}, "state":"COMMENTED", "commit_id":job.commit, "body":job.text});
        let approval = json!({"user":{"login":"alice"}, "state":"APPROVED", "commit_id":job.commit, "body":job.text});
        world.github(|s| {
            let mut list = vec![other.clone(); 300];
            list.push(approval);
            s["repos"]["acme/api"]["pulls"][0]["reviews"] = json!(list);
        });
        let before = world.writes().len();
        world.fault("POST", "repos/acme/api/pulls/4/reviews", "after", "unreachable");
        assert_eq!(post_comment(&world.gh, &job).unwrap_err().retry, Retry::ReadFirst);
        job.sent.push(job.text.clone());
        job.text = "An edit after the lost answer.".into();
        assert_eq!(post_comment(&world.gh, &job), Ok(Posted::WasThere));
        assert_eq!(world.writes().len(), before + 1);
        world.github(|s| s["repos"]["acme/api"]["pulls"][0]["reviews"] = json!(vec![other; 1001]));
        let failure = post_comment(&world.gh, &job).unwrap_err();
        assert!(failure.retry == Retry::ReadFirst && failure.text.contains("incomplete"), "{failure:?}");
        assert_eq!(world.writes().len(), before + 1);
    }

    #[test]
    fn a_comment_is_bound_to_the_saved_session_and_the_original_pull() {
        let mut world = World::with_work(false);
        world.create_all();
        let mut job = world.comment_job("One more case.");
        let before = world.writes().len();
        let reads = world.log().len();
        job.target.owner = Workspace::new(commit_bird_core::workbench::WorkspaceKind::Organization, "Acme", "alice", "acme");
        assert!(post_comment(&world.gh, &job).unwrap_err().text.contains("original GitHub account"));
        job.target.owner = Workspace::personal();
        world.change(|session| session.worktrees[0].pull = None);
        assert!(post_comment(&world.gh, &job).unwrap_err().text.contains("session or pull request changed"));
        assert_eq!(world.log().len(), reads);
        world.change(|session| session.worktrees[0].pull = Some(job.pull.clone()));
        world.github(|s| s["repos"]["acme/api"]["pulls"][0]["state"] = json!("closed"));
        assert!(post_comment(&world.gh, &job).unwrap_err().text.contains("closed"));
        assert_eq!(world.writes().len(), before);
    }

    #[test]
    fn the_comment_is_exactly_the_text_once_and_never_an_approval() {
        let mut world = World::with_work(false);
        world.create_all();
        let review = world.review(&world.review_inputs(PathBuf::new()), &|_, _| Ok(ANSWER.into()), &Cancel::new()).unwrap().review;
        let pull = world.session().worktrees[0].pull.clone().unwrap();
        let text = format!("{}\n\nOne more line from me.", review_comment(&review, "api").unwrap());
        world.assert_clean("the comment", &text);
        let mut job = world.comment_job(&text);
        assert_eq!(job.pull, pull);
        assert_eq!(job.commit, review.head_of("api").unwrap());
        let reviews = |world: &World| world.log().iter().filter(|c| c["method"] == "POST" && c["path"].as_str().unwrap().ends_with("/reviews")).cloned().collect::<Vec<_>>();
        // It arrived, but the answer did not: the next press finds it, also after an edit.
        world.fault("POST", "repos/acme/api/pulls/4/reviews", "after", "unreachable");
        let failed = post_comment(&world.gh, &job).unwrap_err();
        assert!(failed.retry == Retry::ReadFirst && failed.text.contains("may be on the pull request"), "{failed:?}");
        job.sent.push(text.clone());
        job.text = "Something else.".into();
        assert_eq!(post_comment(&world.gh, &job), Ok(Posted::WasThere));
        let sent = reviews(&world);
        assert_eq!(sent.len(), 1);
        assert_eq!((&sent[0]["body"]["body"], &sent[0]["body"]["event"], &sent[0]["body"]["commit_id"], &sent[0]["account"]), (&json!(text), &json!("COMMENT"), &json!(job.commit), &json!("alice")));
        // Another text is another comment.
        job.sent.clear();
        assert_eq!(post_comment(&world.gh, &job), Ok(Posted::Sent));
        // The branch moved: a comment about the old commit would mislead.
        world.commit("api", "more.txt", "more\n", "More");
        let dialog = world.dialog();
        world.push(&world.job(&dialog, "api", false)).unwrap();
        job.text = "A third one.".into();
        let failed = post_comment(&world.gh, &job).unwrap_err();
        assert!(failed.text.contains("newer commits") && reviews(&world).len() == 2, "{failed:?}");
    }

    // ---------- without a world ----------

    #[test]
    fn a_newer_read_replaces_the_older_and_the_end_of_the_app_stops_no_write() {
        let mut p = PullServices::default();
        let (old, stopped) = p.begin(PullWork::List);
        let (new, _) = p.begin(PullWork::List);
        assert!(stopped.is_cancelled() && !p.end(PullWork::List, old) && p.end(PullWork::List, new));
        let (_, list) = p.begin(PullWork::List);
        let (_, review) = p.begin(PullWork::Review);
        let (_, create) = p.begin(PullWork::Create);
        p.stop(PullWork::is_read);
        assert!(list.is_cancelled() && !review.is_cancelled(), "a review goes on during Meeting focus");
        drop(p);
        assert!(review.is_cancelled() && !create.is_cancelled());
    }

    #[test]
    fn folders_are_left_out_of_a_message() {
        for (text, clean) in [
            (r"cannot open C:\Users\x\a.txt now", "cannot open (a folder) now"),
            ("cannot open 'D:/My work/a b.txt'", "cannot open '(a folder)'"),
            (r"\\server\share\x failed", "(a folder) failed"),
            ("see /home/x/y, or ~/z", "see (a folder) or (a folder)"),
            ("ratio 1:2 and a/b stay", "ratio 1:2 and a/b stay"),
            ("https://github.com/acme/api stays", "https://github.com/acme/api stays"),
        ] {
            assert_eq!(without_paths(text), clean);
        }
    }

    #[test]
    fn the_files_of_a_pull_request_become_the_same_diff_as_from_git() {
        let files = json!([
            {"filename": "new.txt", "status": "added", "additions": 1, "deletions": 0, "patch": "@@ -0,0 +1 @@\n+a"},
            {"filename": "old.txt", "status": "removed", "additions": 0, "deletions": 1, "patch": "@@ -1 +0,0 @@\n-a"},
            {"filename": "b c.txt", "previous_filename": "a.txt", "status": "renamed", "additions": 1, "deletions": 1, "patch": "@@ -1 +1 @@\n-a\n+b"},
            {"filename": "logo.png", "status": "modified", "additions": 0, "deletions": 0},
        ]);
        let answer = Response { status: 200, etag: None, json: files.clone(), pages: 1, truncated: false };
        let diff = parse_diff(&patch_of_files(&answer));
        assert_eq!(diff.paths(), parse_files(&files, true).unwrap().paths());
        assert_eq!(diff.files.len(), 4);
    }

    #[test]
    fn the_source_names_nothing_of_the_assistant_and_has_plain_texts() {
        let source = include_str!("pulls.rs");
        let code = source.split("#[cfg(test)]\nmod tests").next().unwrap().split("#[cfg(test)]\r\nmod tests").next().unwrap();
        for needle in ["busy", "send_state", "overlay", "Overlay", "Status::Err", "svc()", "services.runtime", "s.runtime", "chat_cancel", "reset_provider", "dispose", "services.provider"] {
            assert!(!code.contains(needle), "{needle}");
        }
        assert!(!code.contains(['\u{2014}', '\u{2013}']) && !code.to_lowercase().contains("please"));
        assert!(!code.contains("auth switch") && !code.contains("open_url"));
    }

    #[test]
    fn a_review_error_is_shown_at_its_own_ticket() {
        let mut state = PullsState::default();
        state.fail(PullSpot::Review, "Ticket #3 was not reviewed.");
        assert_eq!(state.review_error("t3"), None, "no ticket is known");
        state.review_failed = Some("t3".into());
        assert_eq!(state.review_error("t3").map(String::as_str), Some("Ticket #3 was not reviewed."));
        assert_eq!(state.review_error("t4"), None);
        state.leave_workspace();
        assert_eq!(state.review_error("t3"), None);
    }

    /// The shape of a session file as the off-screen script writes it (`e2e/hidden_desktop_pulls.py`).
    #[test]
    fn a_session_file_of_the_script_is_read() {
        let dir = std::env::temp_dir().join(format!("commit-bird-pulls-session-{}", new_id()));
        std::fs::create_dir_all(dir.join("sessions")).unwrap();
        let (id, folder) = (new_id(), dir.join("work"));
        let tree = json!({
            "repositoryId": IDS[0].1, "name": "api", "github": "acme/api", "original": dir.join("api"), "path": folder.join("api"),
            "branch": BRANCH, "baseBranch": "main", "baseCommit": "0123456789abcdef0123456789abcdef01234567",
        });
        let file = json!({"version": 1, "id": id, "ticketId": new_id(), "ticketNumber": 3, "workspace": "personal", "folder": folder, "createdAt": 1, "updatedAt": 1, "worktrees": [tree], "authorCli": "claude"});
        std::fs::write(dir.join("sessions").join(format!("{id}.json")), file.to_string()).unwrap();
        let mut store = SessionStore::new(dir.clone());
        let report = store.load().unwrap();
        let sessions = store.list();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(report.skipped.is_empty() && sessions.len() == 1 && sessions[0].worktrees[0].pull.is_none());
    }
}
