//! Pull requests and their reviews (`docs/PULL_REQUESTS.md`, "The app side").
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

use copilot_core::workbench::pulls::{
    Checks, Diff, PULL_BODY_MAX, PULL_TITLE_MAX, PullDetails, PullReview, PullText, PullWarning, ReviewState, StatusStep, already_posted, parse_checks, parse_diff, parse_files, parse_pull, parse_pull_reviews, plain_line, pull_text, pulls_of_branch,
    status_step, warnings,
};
use copilot_core::workbench::reviews::{self, ReviewDiff, cli_id, cli_label, parse_review, review_comment, review_files, reviewer_for};
use copilot_core::workbench::sessions::{Claim, CodeSession, SessionTree};
use copilot_core::workbench::{ChangeRepository, Progress, PullOptions, PullPlace, PullRef, PullState, RepoPurpose, Review, RepositoryRole, allowed, new_id, ticket_progress};
use copilot_platform::gh::{Gh, GhError, PullRead, Response, WriteRequest};
use copilot_platform::git::{Changes, Git, GitError, GitHubAccess, push_tree, tree_work};
use serde_json::{Value, json};

use super::*;

/// Interval of the periodic read while the page is open.
pub const POLL_MS: u64 = 300_000;
/// Time a review may take.
pub const REVIEW_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// Output a review may give.
pub const REVIEW_OUTPUT_MAX: usize = 8 * 1024 * 1024;
/// The folder for the files of a running review, in the data folder.
const REVIEW_RUNS_DIR: &str = "review-runs";
/// Worktrees whose pull request is read in one go, newest session first.
const TREES_MAX: usize = 60;
/// How long a step waits for a short write to the same session.
const CLAIM_WAIT: Duration = Duration::from_secs(3);
const FOCUS_WAITS: &str = "Meeting focus is on. Pull requests wait until it ends.";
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

/// Text a person typed: line breaks and tabs stay, other control characters do not.
fn typed(text: &str) -> String {
    text.replace("\r\n", "\n").chars().map(|c| if c == '\r' { '\n' } else { c }).filter(|c| matches!(c, '\n' | '\t') || !c.is_control()).collect()
}

/// The names of the worktrees for the page and for a review: each one once.
fn tree_names<'a>(trees: impl IntoIterator<Item = &'a SessionTree>) -> Vec<String> {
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
    /// Closed pull requests of this branch that the person was told about.
    closed: Vec<u64>,
    /// Git and the repository were read. Without it, trying again reads them.
    checked: bool,
}

/// The dialog "Create pull request" of one ticket.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreateDialog {
    /// The id of the ticket.
    pub ticket: String,
    /// The number of the ticket on this PC.
    pub number: u64,
    pub session: String,
    pub workspace: String,
    /// The login the pull requests are made with. Empty until it was read.
    pub account: String,
    /// The accounts to choose from; only the one of the workspace outside Personal.
    pub accounts: Vec<String>,
    pub options: PullOptions,
    /// One title for every repository.
    pub title: String,
    pub parts: Vec<CreatePart>,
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
    /// Writes the body again unless the person changed it, and the warnings.
    fn refresh(&mut self, ticket: &Ticket) {
        if !self.edited {
            self.body = pull_text(ticket, &self.commits, &self.options).body;
        }
        let warnings = if matches!(self.step, CreateStep::Ready | CreateStep::Failed { .. }) && self.checked { warnings(ticket, &self.commits, &self.place, &self.options) } else { Vec::new() };
        if warnings != self.warnings {
            self.understood = false;
            self.warnings = warnings;
        }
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
        self.problem = read.problem;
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
                (part.understood, part.pushed) = (before.understood, before.pushed.clone());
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

    /// The repositories a press on Create sends, or why it cannot.
    fn ready(&self) -> Result<Vec<String>, String> {
        if self.checking {
            return Err("Wait until the repositories have been read.".into());
        }
        if self.account.is_empty() {
            return Err(self.problem.clone().unwrap_or_else(|| "Choose a GitHub account first.".into()));
        }
        let ready: Vec<&CreatePart> = self.parts.iter().filter(|p| p.step == CreateStep::Ready).collect();
        if ready.is_empty() {
            return Err("There is nothing to create. Commit the work first, or try again where it failed.".into());
        }
        ready.iter().try_for_each(|part| self.can_send(part))?;
        Ok(ready.iter().map(|p| p.repository.clone()).collect())
    }

    fn can_send(&self, part: &CreatePart) -> Result<(), String> {
        let name = &part.repository;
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
        matches!(self, Self::Check | Self::List | Self::Details | Self::Changes)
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
    /// The address `CopyLink` put on the clipboard.
    pub copied: Option<String>,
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
    if let Some(wanted) = job.wanted.as_ref().filter(|w| usable.contains(w)) {
        return Ok((wanted.clone(), usable.clone(), rows_of(program, wanted, repositories, cancel)?));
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
            place: PullPlace { repository: tree.github.clone().unwrap_or_default(), public: None, board_public },
            base: job.bases.get(&tree.repository_id).unwrap_or(&tree.base_branch).clone(),
            branch: tree.branch.clone(),
            commits: Vec::new(),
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
    let based = SessionTree { base_branch: part.base.clone(), ..tree.clone() };
    let work = tree_work(git, &based, cancel).map_err(|e| format!("{name} could not be read. {}", git_message(&e, tree)))?;
    part.uncommitted = work.status.changed.len() + work.status.untracked.len();
    if work.status.branch.as_deref() != Some(tree.branch.as_str()) {
        return Err(format!("Another branch is checked out in the folder of {name}. Switch it back to {}.", tree.branch));
    }
    part.commits = work.commits.iter().rev().map(|c| c.subject.clone()).collect();
    if let Some(pull) = part.pull.clone() {
        match pull.state {
            PullState::Closed => part.notes.push(format!("Pull request #{} was closed without a merge. A new one is created.", pull.number)),
            _ => {
                // Only what is not in it yet. Without its commit here that cannot be said.
                let new = if pull.head_sha == work.head { Vec::new() } else { git.log(&tree.path, &pull.head_sha, &work.head, cancel).unwrap_or_default() };
                part.commits = new.iter().rev().map(|c| c.subject.clone()).collect();
                if !new.is_empty() {
                    part.notes.push(format!("Pull request #{} is there. The new commits are pushed to it.", pull.number));
                }
            }
        }
    }
    part.checked = true;
    Ok(())
}

// ---------- workers: push and create ----------

/// What is needed to send one repository.
#[derive(Clone, Debug)]
struct PartJob {
    ticket: String,
    session: String,
    repository_id: String,
    account: String,
    title: String,
    body: String,
    base: String,
    closed: Vec<u64>,
    read_first: bool,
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
    let session = sessions.get(&job.session).ok().filter(|s| !s.closed);
    let tree = session.and_then(|s| s.worktrees.into_iter().find(|t| t.repository_id == job.repository_id));
    tree.filter(|t| t.github.is_some()).ok_or_else(|| StepFail::again("The code session of this ticket is closed. Nothing was sent."))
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
    let token = gh.token(&job.account, &never).map_err(|e| StepFail { text: format!("The branch was not pushed. {}", github::error_text(&e)), retry })?;
    let access = GitHubAccess { gh: gh.program().to_path_buf(), token };
    if job.read_first {
        match git.fetch(&tree.path, &tree.branch, Some(&access), &never) {
            Ok(()) => {
                let (there, here) = (git.origin_branch(&tree.path, &tree.branch, &never), git.local_branch(&tree.path, &tree.branch, &never));
                if let (Ok(Some(there)), Ok(Some(here))) = (there, here)
                    && there == here
                {
                    return Ok(here);
                }
            }
            Err(GitError::NoSuchBranch) => {}
            Err(error) => return Err(StepFail::read_first(format!("It is still not known whether the branch is on GitHub. {}", git_message(&error, &tree)))),
        }
    }
    push_tree(git, &tree, Some(&access), &never).map_err(|error| {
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
    let there = found.into_iter().find(|p| p.state != PullState::Closed || !job.closed.contains(&p.number));
    let (pull, found) = match there {
        Some(pull) => (pull, true),
        None => {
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
    let unrecorded = record(sessions, &job.session, &job.repository_id, &pull).is_err();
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
/// in the session files; a session that is busy is left for the next read.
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
    one: Kept<(PullDetails, Option<i64>)>,
    files: Kept<Arc<Diff>>,
    reviews: Kept<Arc<Vec<PullReview>>>,
    checks: KeptChecks,
}

impl KeptView {
    fn view(&self) -> PullView {
        let (details, opened_at) = self.one.value.clone();
        PullView { details: PullDetails { checks: self.checks.checks(), ..details }, opened_at, diff: self.files.value.clone(), reviews: self.reviews.value.clone(), read_at: now() }
    }
}

fn read_view(program: &Path, repo: &str, number: u64, kept: Option<&KeptView>, readers: &mut Readers, cancel: &Cancel) -> Result<KeptView, GhError> {
    let gh = Gh::new(program.to_path_buf());
    let kept = kept.filter(|k| same(&k.repository, repo) && k.one.value.0.pull.number == number);
    let (account, one) = readers.read(&gh, repo, cancel, |account| {
        let kept = kept.filter(|k| k.account == account).map(|k| &k.one);
        read_kept(&gh, account, &PullRead::One { repo, number }, kept, cancel, |a| Ok((parse_pull(&a.json, repo, number, Checks::default(), now())?, opened_at(&a.json))))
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
/// returns, the CLI and everything it started have ended.
pub type RunReview = Arc<dyn Fn(&ReviewJob, &Cancel) -> Result<String, String> + Send + Sync>;
/// The CLIs on this PC, by id. Only looks at files.
pub type FindClis = Arc<dyn Fn() -> Vec<(&'static str, PathBuf)> + Send + Sync>;

/// The folder of one run. It is removed with everything in it when the run ends, however it ends.
struct RunFolder(PathBuf);

impl RunFolder {
    /// Folders that an app which was stopped left behind go first: only one review runs.
    fn new(data: &Path) -> Result<Self, String> {
        let root = data.join(REVIEW_RUNS_DIR);
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join(new_id());
        std::fs::create_dir_all(&folder).map_err(|_| "The folder for the review could not be made.".to_string())?;
        Ok(Self(folder))
    }

    fn write(&self, files: &[(String, String)]) -> Result<(), String> {
        for (name, text) in files {
            let file = name.split('/').fold(self.0.clone(), |path, part| path.join(part));
            let made = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, text));
            made.map_err(|_| "The files for the review could not be written.".to_string())?;
        }
        Ok(())
    }
}

impl Drop for RunFolder {
    fn drop(&mut self) {
        // Windows keeps a folder for a moment after the program in it has ended.
        for _ in 0..40 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.0.parent().map(std::fs::remove_dir);
    }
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
        let folder = RunFolder::new(&input.data)?;
        folder.write(&files.files)?;
        if cancel.is_cancelled() {
            return Err("The review was stopped.".into());
        }
        let job = ReviewJob { cli: input.reviewer, program: input.cli.clone(), folder: folder.0.clone(), timeout: REVIEW_TIMEOUT, output_max: REVIEW_OUTPUT_MAX };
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

struct PostJob {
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
    let answer = gh.read_pull(&job.account, &PullRead::Reviews { repo, number }, None, &never).map_err(|e| unread(github::error_text(&e)))?;
    let there = parse_pull_reviews(&answer.json).map_err(unread)?;
    if job.sent.iter().chain([&job.text]).any(|text| already_posted(&there, &job.commit, text)) {
        return Ok(Posted::WasThere);
    }
    let answer = gh.read_pull(&job.account, &PullRead::One { repo, number }, None, &never).map_err(|e| unread(github::error_text(&e)))?;
    let current = parse_pull(&answer.json, repo, number, Checks::default(), now()).map_err(unread)?;
    if current.pull.head_sha != job.commit {
        return Err(StepFail::again("The pull request has newer commits than the review. Nothing was posted. Review it again."));
    }
    let request = WriteRequest::ReviewPullRequest { repo: repo.to_string(), number, commit: job.commit.clone(), body: job.text.clone() };
    match gh.write(&job.account, &request, &never) {
        Ok(_) => Ok(Posted::Sent),
        Err(error) if error.write_unknown() => Err(StepFail::read_first(format!("The comment got no answer, so it may be on the pull request. {} The next press looks there first.", github::unanswered_text(&error)))),
        Err(error) => Err(StepFail::again(format!("The comment was not posted. {}", github::error_text(&error)))),
    }
}
