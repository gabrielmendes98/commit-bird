//! Reading GitHub through the user's own GitHub CLI (`gh`), and the few writes a person asks
//! for in the app.
//!
//! Rules (see `docs/WORKBENCH.md`, "GitHub accounts", "Shared boards" and "People and invitations", and
//! `docs/PULL_REQUESTS.md`):
//! - `proc::run` is the only code that starts a process, and it takes a [`proc::Command`]:
//!   `--version`, `auth status`, `auth token --user <login>`, `api --method GET` and nine
//!   writes ([`Write`]: create an issue, update an issue, create a label, send and cancel an
//!   invitation to an organization or a repository, open a pull request, review one), each of
//!   validated values, the JSON body on stdin. There is no way to pass another verb, so nothing
//!   here can switch, refresh, log in, log out, remove a person, or change the role or the teams
//!   of one.
//! - A pull request is always opened as a draft, and a review is always a comment: the two
//!   words are constants in `WriteRequest::build`, and no field of a request can change them.
//!   Nothing can merge, approve, close, edit, mark as ready or delete a pull request. (GitHub
//!   counts a pull request as an issue, so `UpdateIssue` must only get the number of an issue
//!   that was read as one: `sharing::from_issue` refuses a pull request.)
//! - Every call is an argument vector (no shell), has no console window, no stdin, a timeout
//!   that ends the process and its children, an output limit and can be cancelled.
//! - A token lives in a [`Token`], reaches only the child's environment, is never printed
//!   and is wiped when dropped. No error, log or `Debug` output holds one.

mod error;
mod parse;
mod proc;
mod reads;
mod validate;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

pub use error::{GhError, redact};
pub use proc::{CREATE_NO_WINDOW, Cancel};
pub use proc::Write;
pub use reads::PullRead;
pub use validate::{ApiPath, BaseBranch, Email, Etag, Login, Org, Repo, Sha, TicketBranch};

use proc::{Command, Limits, RunError};

/// Default time one call may take.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);
/// Default most output of one call.
pub const DEFAULT_MAX_OUTPUT: usize = 4 * 1024 * 1024;
/// Default most pages followed by [`Gh::get`].
pub const DEFAULT_MAX_PAGES: usize = 10;

/// A signed-in account of github.com. `usable` is false when the CLI reports its sign-in
/// as failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub login: String,
    pub active: bool,
    pub usable: bool,
}

/// A token. It has no `Display`, its `Debug` hides the value, and it is overwritten when
/// dropped.
pub struct Token(String);

impl Token {
    fn new(value: &str) -> Result<Self, GhError> {
        let value = value.trim();
        if value.is_empty() || value.len() > 1024 || value.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(GhError::Unreadable);
        }
        Ok(Self(value.to_string()))
    }

    /// The value, for the child's environment.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }

    fn wipe(&mut self) {
        // SAFETY: only zero bytes are written, which is valid UTF-8.
        zero_bytes(unsafe { self.0.as_bytes_mut() });
        self.0.clear();
    }
}

fn zero_bytes(bytes: &mut [u8]) {
    for byte in bytes {
        // SAFETY: a volatile write to a byte we hold a mutable reference to; the compiler
        // may not drop it as a dead store.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
}

impl Drop for Token {
    fn drop(&mut self) {
        self.wipe();
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(***)")
    }
}

/// What [`Gh::get`] returns: the status of the first page, its ETag and the JSON. When the
/// answer is a list, the lists of all followed pages are joined.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    pub status: u16,
    pub etag: Option<String>,
    pub json: Value,
    pub pages: usize,
    /// More pages existed than `max_pages` allowed.
    pub truncated: bool,
}

#[derive(Clone, Debug)]
pub struct Gh {
    program: PathBuf,
    timeout: Duration,
    max_output: usize,
    max_pages: usize,
}

fn program_names() -> &'static [&'static str] {
    if cfg!(windows) { &["gh.exe"] } else { &["gh"] }
}

/// The program in the first of `dirs` (absolute folders only) that has one.
fn find_program(dirs: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    dirs.into_iter()
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| program_names().iter().map(move |name| dir.join(name)))
        .find(|candidate| candidate.is_file())
}

fn default_dirs() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    return commit_bird_core::paths::macos_command_folders(None, std::env::var_os("HOME"));
    #[cfg(not(target_os = "macos"))]
    {
    let mut dirs = Vec::new();
    if cfg!(windows) {
        for (variable, sub) in [
            ("ProgramFiles", "GitHub CLI"),
            ("ProgramFiles(x86)", "GitHub CLI"),
            ("LOCALAPPDATA", "Programs\\GitHub CLI"),
        ] {
            if let Some(base) = std::env::var_os(variable) {
                dirs.push(PathBuf::from(base).join(sub));
            }
        }
    } else {
        dirs.extend(["/usr/local/bin", "/usr/bin", "/opt/homebrew/bin"].map(PathBuf::from));
    }
    dirs
    }
}

impl Gh {
    pub fn new(program: PathBuf) -> Self {
        Self {
            program,
            timeout: DEFAULT_TIMEOUT,
            max_output: DEFAULT_MAX_OUTPUT,
            max_pages: DEFAULT_MAX_PAGES,
        }
    }

    /// The installed program: the first in `PATH`, else the default install folder. Nothing
    /// is started.
    pub fn find() -> Option<PathBuf> {
        Self::find_in(std::env::var_os("PATH"), default_dirs())
    }

    /// [`Gh::find`] with the folders given.
    pub fn find_in(path: Option<OsString>, defaults: Vec<PathBuf>) -> Option<PathBuf> {
        let from_path = path.map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
        find_program(from_path.into_iter().chain(defaults))
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_max_output(mut self, bytes: usize) -> Self {
        self.max_output = bytes;
        self
    }

    pub fn with_max_pages(mut self, pages: usize) -> Self {
        self.max_pages = pages.max(1);
        self
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    fn call(&self, command: &Command, token: Option<&Token>, cancel: &Cancel) -> Result<proc::Output, GhError> {
        let limits = Limits { timeout: self.timeout, max_output: self.max_output };
        proc::run(&self.program, command, token, &limits, cancel).map_err(|error| match error {
            RunError::NotInstalled => GhError::NotInstalled,
            RunError::TimedOut => GhError::TimedOut,
            RunError::Cancelled => GhError::Cancelled,
            RunError::TooLarge => GhError::Unreadable,
        })
    }

    /// The first line of `gh --version`.
    pub fn version(&self, cancel: &Cancel) -> Result<String, GhError> {
        let output = self.call(&Command::Version, None, cancel)?;
        let text = String::from_utf8_lossy(&output.stdout);
        let line = text.lines().next().unwrap_or("").trim();
        if output.success && line.starts_with("gh version") {
            Ok(redact(line, &[]))
        } else {
            Err(GhError::Unreadable)
        }
    }

    /// The accounts signed in to github.com, from `gh auth status --json hosts`; a CLI that
    /// does not know the flag is asked for the plain text instead. `NotSignedIn` when there
    /// is none.
    pub fn accounts(&self, cancel: &Cancel) -> Result<Vec<Account>, GhError> {
        let output = self.call(&Command::AuthStatus { json: true }, None, cancel)?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let accounts = if output.success && stdout.trim_start().starts_with('{') {
            parse::accounts_from_json(&stdout)?
        } else if stdout.trim_start().starts_with('{') {
            // Signed out: the JSON form lists no host and exits with an error.
            parse::accounts_from_json(&stdout).unwrap_or_default()
        } else {
            let output = self.call(&Command::AuthStatus { json: false }, None, cancel)?;
            let text = format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            parse::accounts_from_text(&text)
        };
        if accounts.is_empty() { Err(GhError::NotSignedIn) } else { Ok(accounts) }
    }

    /// The token of one account of github.com, from `gh auth token --hostname github.com
    /// --user <login>`.
    pub fn token(&self, account: &str, cancel: &Cancel) -> Result<Token, GhError> {
        let login = Login::new(account)?;
        let output = self.call(&Command::AuthToken { login }, None, cancel)?;
        if !output.success {
            return Err(GhError::NotSignedIn);
        }
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        let token = Token::new(&text).map_err(|_| GhError::NotSignedIn);
        // Drop the plain copy of the token from memory as far as we can.
        let mut bytes = text.into_bytes();
        zero_bytes(&mut bytes);
        token
    }

    /// `GET` of a GitHub REST path as `account`, with `query` pairs. The account's token is
    /// given to the CLI through its environment only. A list answer is followed through its
    /// pages up to the limit and returned as one list.
    pub fn get(&self, account: &str, path: &str, query: &[(&str, &str)], cancel: &Cancel) -> Result<Response, GhError> {
        self.get_if(account, path, query, None, cancel)
    }

    /// [`get`](Self::get) that sends `If-None-Match: <etag>` with the first page; a `304`
    /// answer is returned as a `Response` with status 304 and no JSON (`Null`).
    pub fn get_if(&self, account: &str, path: &str, query: &[(&str, &str)], etag: Option<&str>, cancel: &Cancel) -> Result<Response, GhError> {
        let etag = etag.and_then(Etag::new);
        let mut next = ApiPath::new(path, query)?;
        let base: Vec<(&str, &str)> = query.iter().copied().filter(|(key, _)| *key != "page").collect();
        let token = self.token(account, cancel)?;
        let mut response: Option<Response> = None;
        loop {
            let first = response.is_none();
            let command = Command::Api { path: next.clone(), etag: if first { etag.clone() } else { None } };
            let output = self.call(&command, Some(&token), cancel)?;
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            let Some(http) = parse::parse_http(&stdout) else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(if output.success { GhError::Unreadable } else { parse::error_from_stderr(&stderr) });
            };
            if http.status == 304 && first && etag.is_some() {
                let sent = etag.as_ref().map(|e| e.as_str().to_string());
                return Ok(Response { status: 304, etag: http.header("etag").map(str::to_string).or(sent), json: Value::Null, pages: 1, truncated: false });
            }
            if let Some(error) = parse::error_for(&http, token.expose()) {
                return Err(error);
            }
            // A read is only empty on 204; an empty list is `[]`, never nothing.
            let json = body_of(&http, http.status == 204)?;
            // A next link that cannot be followed ends the list as incomplete, never as complete.
            let link = http.header("link").and_then(parse::next_link).map(ApiPath::next_page);
            match response.as_mut() {
                None => {
                    response = Some(Response {
                        status: http.status,
                        etag: http.header("etag").map(str::to_string),
                        json,
                        pages: 1,
                        truncated: false,
                    });
                }
                Some(done) => {
                    match (&mut done.json, json) {
                        (Value::Array(all), Value::Array(more)) => all.extend(more),
                        _ => return Err(GhError::Unreadable),
                    }
                    done.pages += 1;
                }
            }
            let done = response.as_mut().expect("set above");
            match link {
                Some(page) if done.json.is_array() => match page {
                    Some(number) if done.pages < self.max_pages => {
                        let number = number.to_string();
                        let mut with_page = base.clone();
                        with_page.push(("page", number.as_str()));
                        next = ApiPath::new(path, &with_page)?;
                    }
                    _ => {
                        done.truncated = true;
                        break;
                    }
                },
                _ => break,
            }
        }
        response.ok_or(GhError::Unreadable)
    }
    /// One of the writes, as `account`. The body is built here from typed fields and
    /// goes to the CLI on stdin. An error that is not an answer of GitHub (`TimedOut`,
    /// `Unreachable`, `Unreadable`, `Cancelled`) means the write may or may not have happened:
    /// see [`GhError::write_unknown`]. Nothing here retries.
    pub fn write(&self, account: &str, request: &WriteRequest, cancel: &Cancel) -> Result<Response, GhError> {
        let (write, body) = request.build()?;
        let token = self.token(account, cancel)?;
        let output = self.call(&Command::Write { write, body }, Some(&token), cancel)?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let Some(http) = parse::parse_http(&stdout) else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(if output.success { GhError::Unreadable } else { parse::error_from_stderr(&stderr) });
        };
        if let Some(error) = parse::error_for(&http, token.expose()) {
            return Err(error);
        }
        let json = body_of(&http, true)?;
        Ok(Response { status: http.status, etag: http.header("etag").map(str::to_string), json, pages: 1, truncated: false })
    }
}

/// The JSON of a success. Where it `may_be_empty` (a write, or a read answered with 204) a
/// success without a body is `Null`, not an answer that could not be read.
fn body_of(http: &parse::Http, may_be_empty: bool) -> Result<Value, GhError> {
    match http.body.trim() {
        "" if may_be_empty => Ok(Value::Null),
        text => serde_json::from_str(text).map_err(|_| GhError::Unreadable),
    }
}

/// Open or closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueState {
    Open,
    Closed,
}

/// The only fields of an issue a write can carry. `None` leaves a field out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IssueFields {
    pub title: Option<String>,
    pub body: Option<String>,
    pub state: Option<IssueState>,
    pub labels: Option<Vec<String>>,
    /// Logins.
    pub assignees: Option<Vec<String>>,
}

/// The fields of a new label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelFields {
    pub name: String,
    /// Six hex digits.
    pub color: String,
    pub description: String,
}

/// Who an organization invitation is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invitee {
    /// The id GitHub gave for a login.
    Id(u64),
    Email(String),
}

/// What an invited collaborator may do. Nothing above Write can be given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Read,
    Triage,
    Write,
}

/// The role of every organization invitation. There is no way to send another one.
const INVITED_AS: &str = "direct_member";

/// What every review does. There is no way to send another word.
const REVIEW_EVENT: &str = "COMMENT";
/// GitHub's limit for the title of a pull request (characters).
const PULL_TITLE_MAX: usize = 256;
/// Most text in the body of a pull request or a review (bytes).
const PULL_TEXT_MAX: usize = 64_000;

/// A write, with the repository as `owner/name` (checked when it is built).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteRequest {
    CreateIssue { repo: String, fields: IssueFields },
    UpdateIssue { repo: String, number: u64, fields: IssueFields },
    CreateLabel { repo: String, label: LabelFields },
    /// Invites a person to an organization as a member, with at most one team.
    InviteToOrganization { org: String, invitee: Invitee, team: Option<u64> },
    CancelOrganizationInvitation { org: String, id: u64 },
    /// Invites a login to a repository. On someone who already has access this would change
    /// their permission: the caller checks that first.
    InviteToRepository { repo: String, login: String, permission: Permission },
    CancelRepositoryInvitation { repo: String, id: u64 },
    /// Opens a pull request, always as a draft, from a branch that the app made (`ticket-12-..`)
    /// in the same repository. Where GitHub has no drafts it refuses, and so does the app.
    CreatePullRequest { repo: String, title: String, body: String, head: String, base: String },
    /// Leaves one review on a pull request, always as a comment, about the commit that was
    /// reviewed.
    ReviewPullRequest { repo: String, number: u64, commit: String, body: String },
}

fn id(number: u64) -> Result<std::num::NonZeroU64, GhError> {
    std::num::NonZeroU64::new(number).ok_or(GhError::NoAccess)
}

impl IssueFields {
    fn json(&self) -> Result<Value, GhError> {
        let mut map = serde_json::Map::new();
        if let Some(title) = &self.title {
            map.insert("title".into(), Value::String(title.clone()));
        }
        if let Some(body) = &self.body {
            map.insert("body".into(), Value::String(body.clone()));
        }
        if let Some(state) = self.state {
            map.insert("state".into(), Value::String(if state == IssueState::Open { "open" } else { "closed" }.into()));
        }
        if let Some(labels) = &self.labels {
            map.insert("labels".into(), Value::Array(labels.iter().map(|l| Value::String(l.clone())).collect()));
        }
        if let Some(assignees) = &self.assignees {
            for login in assignees {
                Login::new(login)?;
            }
            map.insert("assignees".into(), Value::Array(assignees.iter().map(|l| Value::String(l.clone())).collect()));
        }
        Ok(Value::Object(map))
    }
}

impl WriteRequest {
    /// The checked write and its JSON body.
    fn build(&self) -> Result<(Write, Vec<u8>), GhError> {
        let (write, json) = match self {
            Self::CreateIssue { repo, fields } => (Write::CreateIssue { repo: Repo::new(repo)? }, fields.json()?),
            Self::UpdateIssue { repo, number, fields } => {
                if *number == 0 {
                    return Err(GhError::NoAccess);
                }
                (Write::UpdateIssue { repo: Repo::new(repo)?, number: *number }, fields.json()?)
            }
            Self::CreateLabel { repo, label } => {
                let ok = label.color.len() == 6 && label.color.bytes().all(|b| b.is_ascii_hexdigit()) && !label.name.is_empty();
                if !ok {
                    return Err(GhError::Unreadable);
                }
                (Write::CreateLabel { repo: Repo::new(repo)? }, serde_json::json!({"name": label.name, "color": label.color, "description": label.description}))
            }
            Self::InviteToOrganization { org, invitee, team } => {
                let mut json = match invitee {
                    Invitee::Id(number) => serde_json::json!({"invitee_id": id(*number)?.get()}),
                    Invitee::Email(text) => serde_json::json!({"email": Email::new(text)?.as_str()}),
                };
                let teams = team.map(|t| id(t).map(|t| t.get())).transpose()?;
                json["role"] = Value::from(INVITED_AS);
                json["team_ids"] = Value::from(teams.into_iter().collect::<Vec<u64>>());
                (Write::InviteToOrg { org: Org::new(org)? }, json)
            }
            Self::CancelOrganizationInvitation { org, id: number } => (Write::CancelOrgInvitation { org: Org::new(org)?, id: id(*number)? }, Value::Null),
            Self::InviteToRepository { repo, login, permission } => {
                let login = Login::new(login).map_err(|_| GhError::NoAccess)?;
                let word = match permission {
                    Permission::Read => "pull",
                    Permission::Triage => "triage",
                    Permission::Write => "push",
                };
                (Write::InviteToRepo { repo: Repo::new(repo)?, login }, serde_json::json!({"permission": word}))
            }
            Self::CancelRepositoryInvitation { repo, id: number } => (Write::CancelRepoInvitation { repo: Repo::new(repo)?, id: id(*number)? }, Value::Null),
            Self::CreatePullRequest { repo, title, body, head, base } => {
                let (head, base) = (TicketBranch::new(head)?, BaseBranch::new(base)?);
                let title_ok = !title.trim().is_empty() && title.chars().count() <= PULL_TITLE_MAX && !title.chars().any(char::is_control);
                if !title_ok || body.len() > PULL_TEXT_MAX || head.as_str() == base.as_str() {
                    return Err(GhError::NoAccess);
                }
                let json = serde_json::json!({"title": title, "body": body, "head": head.as_str(), "base": base.as_str(), "draft": true});
                (Write::CreatePull { repo: Repo::new(repo)? }, json)
            }
            Self::ReviewPullRequest { repo, number, commit, body } => {
                // Without a text GitHub would refuse it; without the event it would stay pending.
                if body.trim().is_empty() || body.len() > PULL_TEXT_MAX {
                    return Err(GhError::NoAccess);
                }
                let json = serde_json::json!({"commit_id": Sha::new(commit)?.as_str(), "body": body, "event": REVIEW_EVENT});
                (Write::ReviewPull { repo: Repo::new(repo)?, number: id(*number)? }, json)
            }
        };
        // Only a write that has a body sends one.
        let body = match &json {
            Value::Null => Vec::new(),
            json => serde_json::to_vec(json).map_err(|_| GhError::Unreadable)?,
        };
        if body.len() > proc::BODY_MAX {
            return Err(GhError::Unreadable);
        }
        Ok((write, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_never_shows_itself() {
        let token = Token::new("ghp_Secret123\n").unwrap();
        assert_eq!(token.expose(), "ghp_Secret123");
        assert_eq!(format!("{token:?}"), "Token(***)");
        assert_eq!(format!("{:#?}", Some(&token)), "Some(\n    Token(***),\n)");
        for bad in ["", "  ", "a b", "a\nb", &"x".repeat(2000)] {
            assert!(Token::new(bad).is_err());
        }
    }

    #[test]
    fn a_token_is_overwritten() {
        let mut bytes = b"ghp_Secret123".to_vec();
        zero_bytes(&mut bytes);
        assert!(bytes.iter().all(|b| *b == 0));
        let mut token = Token::new("ghp_Secret123").unwrap();
        token.wipe();
        assert_eq!(token.expose(), "");
    }

    #[test]
    fn find_looks_in_the_folders_without_starting_anything() {
        let root = std::env::temp_dir().join(format!("gh-find-{}", std::process::id()));
        let (first, second) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let name = program_names()[0];
        assert_eq!(Gh::find_in(None, vec![]), None);
        let path = std::env::join_paths([&first, &second]).unwrap();
        assert_eq!(Gh::find_in(Some(path.clone()), vec![]), None);
        std::fs::write(second.join(name), b"not run").unwrap();
        assert_eq!(Gh::find_in(Some(path.clone()), vec![]), Some(second.join(name)));
        std::fs::write(first.join(name), b"not run").unwrap();
        assert_eq!(Gh::find_in(Some(path), vec![]), Some(first.join(name)));
        // A folder named gh is not a program; relative folders are ignored; defaults come last.
        std::fs::create_dir_all(root.join("c").join(name)).unwrap();
        assert_eq!(Gh::find_in(None, vec![root.join("c")]), None);
        assert_eq!(Gh::find_in(Some(OsString::from(".")), vec![]), None);
        assert_eq!(Gh::find_in(None, vec![second.clone()]), Some(second.join(name)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_window_flag_is_create_no_window() {
        assert_eq!(CREATE_NO_WINDOW, 0x0800_0000);
    }

    /// The bodies of the people writes: the fields are fixed, and nothing above a member of an
    /// organization or Write on a repository can be expressed.
    #[test]
    fn the_exact_bodies_of_the_people_writes() {
        let built = |request: WriteRequest| {
            let (write, body) = request.build().unwrap();
            (Command::Write { write, body: body.clone() }.args().pop().unwrap(), String::from_utf8(body).unwrap())
        };
        let parsed = |text: &str| serde_json::from_str::<Value>(text).unwrap();
        let (path, body) = built(WriteRequest::InviteToOrganization { org: "acme-tools".into(), invitee: Invitee::Id(104), team: Some(7) });
        assert_eq!((path.as_str(), parsed(&body)), ("orgs/acme-tools/invitations", serde_json::json!({"invitee_id": 104, "role": "direct_member", "team_ids": [7]})));
        let (_, body) = built(WriteRequest::InviteToOrganization { org: "acme-tools".into(), invitee: Invitee::Email("eve@example.com".into()), team: None });
        assert_eq!(parsed(&body), serde_json::json!({"email": "eve@example.com", "role": "direct_member", "team_ids": []}));
        for (permission, word) in [(Permission::Read, "pull"), (Permission::Triage, "triage"), (Permission::Write, "push")] {
            let (path, body) = built(WriteRequest::InviteToRepository { repo: "acme/board".into(), login: "dave".into(), permission });
            assert_eq!((path.as_str(), parsed(&body)), ("repos/acme/board/collaborators/dave", serde_json::json!({"permission": word})));
        }
        assert_eq!(built(WriteRequest::CancelOrganizationInvitation { org: "acme-tools".into(), id: 9 }), ("orgs/acme-tools/invitations/9".into(), String::new()));
        assert_eq!(built(WriteRequest::CancelRepositoryInvitation { repo: "acme/board".into(), id: 9 }), ("repos/acme/board/invitations/9".into(), String::new()));
        // Nothing that is not valid is built, so no process starts for it.
        let org = |org: &str, invitee: Invitee, team| WriteRequest::InviteToOrganization { org: org.into(), invitee, team };
        for bad in [
            org("acme/../x", Invitee::Id(1), None),
            org("", Invitee::Id(1), None),
            org("acme", Invitee::Id(0), None),
            org("acme", Invitee::Id(1), Some(0)),
            org("acme", Invitee::Email("not an address".into()), None),
            WriteRequest::CancelOrganizationInvitation { org: "acme".into(), id: 0 },
            WriteRequest::CancelOrganizationInvitation { org: "acme/memberships".into(), id: 1 },
            WriteRequest::InviteToRepository { repo: "acme".into(), login: "dave".into(), permission: Permission::Read },
            WriteRequest::InviteToRepository { repo: "acme/board".into(), login: "a/b".into(), permission: Permission::Read },
            WriteRequest::InviteToRepository { repo: "acme/board".into(), login: "..".into(), permission: Permission::Read },
            WriteRequest::InviteToRepository { repo: "acme/board".into(), login: String::new(), permission: Permission::Read },
            WriteRequest::CancelRepositoryInvitation { repo: "acme/board".into(), id: 0 },
            WriteRequest::CancelRepositoryInvitation { repo: "acme/board/collaborators".into(), id: 1 },
        ] {
            assert_eq!(bad.build().unwrap_err(), GhError::NoAccess, "{bad:?}");
        }
    }

    #[test]
    fn a_success_without_a_body_is_a_success() {
        let http = |body: &str| parse::Http { status: 204, headers: Vec::new(), body: body.into() };
        assert_eq!(body_of(&http(""), true), Ok(Value::Null));
        assert_eq!(body_of(&http("\r\n"), true), Ok(Value::Null));
        // An empty list is `[]`: nothing at all is not a list that was read.
        assert_eq!(body_of(&http(""), false), Err(GhError::Unreadable));
        assert_eq!(body_of(&http("{\"a\":1}"), false), Ok(serde_json::json!({"a": 1})));
        assert_eq!(body_of(&http("{no"), true), Err(GhError::Unreadable));
    }

    /// The structural guard: no code of the app and its libraries starts a process except
    /// `gh/proc.rs`, which only takes the four-command enum. (`crates/mock`, the test double, is
    /// left out; the three files allowed are listed in the test.)
    #[test]
    fn only_proc_rs_starts_a_process() {
        fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    rust_files(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        fn code_of(text: &str) -> String {
            // Tests may mention the words; the code before the test module may not.
            text.split("#[cfg(test)]")
                .next()
                .unwrap()
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("
")
        }
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        for krate in ["core", "ai", "platform", "app", "term"] {
            for folder in ["src", "examples", "tests"] {
                rust_files(&crates.join(krate).join(folder), &mut files);
            }
        }
        assert!(files.len() > 20);
        let needles = ["Command::new(", "CommandBuilder::new(", ".spawn()", "process::Command", "tokio::process", "CreateProcess", "ShellExecute"];
        let mut starters: Vec<String> = files
            .iter()
            .filter(|file| {
                let code = code_of(&std::fs::read_to_string(file).unwrap());
                needles.iter().any(|needle| code.contains(needle))
            })
            .map(|file| {
                let name = file.strip_prefix(&crates).unwrap().to_string_lossy().replace('\\', "/");
                name.trim_start_matches("./").to_string()
            })
            .collect();
        starters.sort();
        // The complete list. The GitHub CLI is started from the first file only; the others
        // include the native macOS audio/speech helpers and screen capture;
        // `permissions.rs` opens a Settings page and checks the speech helper,
        // `probe_single_instance.rs` (a manual probe, not part of the app) starts itself.
        // `git/proc.rs` is the one place that starts git. In `crates/term` the terminal
        // (`session.rs`) and the review runner (`headless.rs`) start programs; `probe.rs` is a
        // stand-in for its tests and never shipped. `crates/mock` is not scanned.
        assert_eq!(
            starters,
            [
                "ai/src/cursor.rs",
                "ai/src/stt/macos.rs",
                "platform/examples/probe_single_instance.rs",
                "platform/src/audio/macos.rs",
                "platform/src/gh/proc.rs",
                "platform/src/git/proc.rs",
                "platform/src/macos/screen.rs",
                "platform/src/permissions.rs",
                "term/src/headless.rs",
                "term/src/probe.rs",
                "term/src/session.rs",
                "term/tests/processes.rs"
            ],
            "files that start a process"
        );
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let proc = code_of(&std::fs::read_to_string(src.join("gh").join("proc.rs")).unwrap());
        assert_eq!(proc.matches("process::Command::new(").count(), 1);
        assert_eq!(proc.matches(".spawn()").count(), 1);
        // No verb that changes an account, no comment, no form field, and no word of the paths
        // that could change a member, a role, a team or the owners of something.
        for word in [
            "\"switch\"", "\"refresh\"", "\"login\"", "\"logout\"", "\"setup-git\"", "\"-f\"", "\"-F\"", "\"-X\"", "--paginate", "comments", "reactions", "memberships", "members", "teams", "outside_collaborators",
            "admin", "maintain", "billing", "owners", "transfer", "graphql",
        ] {
            assert!(!proc.contains(word), "proc.rs spells {word}");
        }
        // The writes: exactly one spelling of each method (POST: create issue, create label,
        // invite, open and review a pull request; PATCH: update issue; PUT: the repository
        // invitation; DELETE: the two invitations), the body only from stdin, and the nine paths.
        for method in ["\"POST\"", "\"PATCH\"", "\"PUT\"", "\"DELETE\""] {
            assert_eq!(proc.matches(method).count(), 1, "{method}");
        }
        assert_eq!(proc.matches("\"--input\"").count(), 1);
        assert_eq!(proc.matches("format!(\"repos/{}/").count(), 7);
        assert_eq!(proc.matches("format!(\"orgs/{}/").count(), 2);
        assert_eq!(proc.matches("repos/").count() + proc.matches("orgs/").count(), 9);
        assert_eq!(proc.matches("/issues\"").count() + proc.matches("/issues/{number}\"").count() + proc.matches("/labels\"").count(), 3);
        assert_eq!((proc.matches("/collaborators/{}\"").count(), proc.matches("collaborators").count()), (1, 1));
        assert_eq!((proc.matches("/invitations\"").count(), proc.matches("/invitations/{id}\"").count(), proc.matches("invitations").count()), (1, 2, 3));
        // DELETE is only the method of the two cancelled invitations, which hold a number.
        assert!(proc.contains("Self::CancelOrgInvitation { .. } | Self::CancelRepoInvitation { .. } => \"DELETE\""));
        assert!(proc.contains("CancelOrgInvitation { org: Org, id: NonZeroU64 }") && proc.contains("CancelRepoInvitation { repo: Repo, id: NonZeroU64 }"));
        assert!(proc.contains("Self::InviteToRepo { .. } => \"PUT\""));
        // The bodies: one role, three permissions, and no word for anything above them.
        let module = code_of(&std::fs::read_to_string(src.join("gh").join("mod.rs")).unwrap());
        assert_eq!(module.matches("\"direct_member\"").count(), 1);
        assert_eq!((module.matches("json[\"role\"]").count(), module.matches("\"role\"").count(), module.matches("INVITED_AS").count()), (1, 1, 2));
        assert_eq!(module.matches("\"permission\"").count(), 1);
        for word in ["\"pull\"", "\"triage\"", "\"push\""] {
            assert_eq!(module.matches(word).count(), 1, "{word}");
        }
        for word in ["\"admin\"", "\"maintain\"", "\"billing_manager\"", "\"reinstate\"", "\"owner\"", "memberships"] {
            assert!(!module.contains(word), "mod.rs spells {word}");
        }
        // The people writes are built in one file of the app and nowhere else.
        let builders: Vec<String> = files
            .iter()
            .filter(|file| {
                let code = code_of(&std::fs::read_to_string(file).unwrap());
                ["InviteToOrganization {", "InviteToRepository {", "CancelOrganizationInvitation {", "CancelRepositoryInvitation {"].iter().any(|word| code.contains(word))
            })
            .map(|file| file.strip_prefix(&crates).unwrap().to_string_lossy().replace('\\', "/").trim_start_matches("./").to_string())
            .filter(|name| name != "platform/src/gh/mod.rs")
            .collect();
        assert_eq!(builders, ["app/src/people.rs"], "files that build a people write");
        // The read method is fixed to GET.
        assert!(proc.contains("\"--method\",
                    \"GET\""));
    }

    /// The bodies of the two pull request writes: a draft and a comment whatever is asked for.
    #[test]
    fn the_exact_bodies_of_the_pull_request_writes() {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        let built = |request: &WriteRequest| {
            let (write, body) = request.build()?;
            Ok::<_, GhError>((write, serde_json::from_slice::<Value>(&body).unwrap()))
        };
        let open = |title: &str, body: &str, head: &str, base: &str| WriteRequest::CreatePullRequest { repo: "acme/api".into(), title: title.into(), body: body.into(), head: head.into(), base: base.into() };
        let (write, body) = built(&open("Fix it", "Text", "ticket-12-fix", "main")).unwrap();
        assert_eq!(write, Write::CreatePull { repo: Repo::new("acme/api").unwrap() });
        assert_eq!(body, serde_json::json!({"title": "Fix it", "body": "Text", "head": "ticket-12-fix", "base": "main", "draft": true}));
        let review = |number: u64, commit: &str, body: &str| WriteRequest::ReviewPullRequest { repo: "acme/api".into(), number, commit: commit.into(), body: body.into() };
        let (write, body) = built(&review(7, sha, "Looks odd")).unwrap();
        assert_eq!(write, Write::ReviewPull { repo: Repo::new("acme/api").unwrap(), number: std::num::NonZeroU64::new(7).unwrap() });
        assert_eq!(body, serde_json::json!({"commit_id": sha, "body": "Looks odd", "event": "COMMENT"}));
        // Text that looks like fields stays text: it is one JSON string.
        let forged = "\", \"event\": \"APPROVE\", \"draft\": false, \"x\": \"";
        let (_, body) = built(&review(7, sha, forged)).unwrap();
        assert_eq!((body.as_object().unwrap().len(), &body["event"], &body["body"]), (3, &Value::from("COMMENT"), &Value::from(forged)));
        let (_, body) = built(&open(forged, forged, "ticket-12", "main")).unwrap();
        assert_eq!((body.as_object().unwrap().len(), &body["draft"], &body["title"]), (5, &Value::from(true), &Value::from(forged)));
        // The longest text still fits into a body, also when every byte is escaped.
        assert!(built(&open(&"\"".repeat(PULL_TITLE_MAX), &"\n".repeat(PULL_TEXT_MAX), &format!("ticket-1-{}", "a".repeat(111)), &"b".repeat(200))).is_ok());
        assert!(built(&review(7, sha, &"\"".repeat(PULL_TEXT_MAX))).is_ok());
        // Nothing that is not valid is built, so no process starts for it; and it is not an
        // error that says the write may have happened.
        for bad in [
            open("", "x", "ticket-12", "main"),
            open("  ", "x", "ticket-12", "main"),
            open("a\nb", "x", "ticket-12", "main"),
            open(&"t".repeat(PULL_TITLE_MAX + 1), "x", "ticket-12", "main"),
            open("t", &"x".repeat(PULL_TEXT_MAX + 1), "ticket-12", "main"),
            open("t", "x", "main", "develop"),
            open("t", "x", "feature/login", "main"),
            open("t", "x", "mallory:ticket-12", "main"),
            open("t", "x", "ticket-12", "ticket-12"),
            open("t", "x", "ticket-12", ""),
            open("t", "x", "ticket-12", "acme:main"),
            WriteRequest::CreatePullRequest { repo: "acme/api/pulls/7/merge".into(), title: "t".into(), body: String::new(), head: "ticket-1".into(), base: "main".into() },
            review(0, sha, "x"),
            review(7, "main", "x"),
            review(7, "", "x"),
            review(7, sha, " \n"),
            review(7, sha, &"x".repeat(PULL_TEXT_MAX + 1)),
            WriteRequest::ReviewPullRequest { repo: "acme".into(), number: 7, commit: sha.into(), body: "x".into() },
        ] {
            let error = built(&bad).unwrap_err();
            assert_eq!(error, GhError::NoAccess, "{bad:?}");
            assert!(!error.write_unknown());
        }
    }

    /// The code of a file before its test module, without comment lines. (A single field or
    /// function can be for tests only as well; the code after that one still counts.)
    fn code_before_tests(path: &Path) -> String {
        let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
        text.split("#[cfg(test)]\nmod ").next().unwrap().lines().filter(|line| !line.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
    }

    /// The structural guard of the pull request writes: the two fixed words are spelled once and
    /// as constants, and no word that could merge, approve, close, edit, mark as ready or delete a
    /// pull request is in the code that talks to GitHub.
    #[test]
    fn a_pull_request_is_only_opened_as_a_draft_and_commented_on() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let gh = crates.join("platform").join("src").join("gh");
        let (proc, module) = (code_before_tests(&gh.join("proc.rs")), code_before_tests(&gh.join("mod.rs")));
        // The two paths, and no other spelling of either word.
        assert_eq!((proc.matches("/pulls\"").count(), proc.matches("/pulls/{number}/reviews\"").count()), (1, 1));
        assert_eq!((proc.matches("pulls").count(), proc.matches("reviews").count()), (2, 1));
        assert!(proc.contains("CreatePull { repo: Repo }") && proc.contains("ReviewPull { repo: Repo, number: NonZeroU64 }"));
        assert!(proc.contains("Self::CreatePull { .. } | Self::ReviewPull { .. } => \"POST\""));
        // A body is made in one place, and there the draft and the event are fixed.
        assert_eq!(module.matches("Command::Write {").count(), 1);
        assert_eq!((module.matches("draft").count(), module.matches("\"draft\": true").count()), (1, 1));
        assert_eq!((module.matches("\"event\"").count(), module.matches("\"event\": REVIEW_EVENT").count()), (1, 1));
        assert_eq!((module.matches("REVIEW_EVENT").count(), module.matches("const REVIEW_EVENT: &str = \"COMMENT\";").count()), (2, 1));
        assert_eq!(module.matches("\"commit_id\": Sha::new(commit)?").count(), 1);
        assert_eq!(module.matches("TicketBranch::new(head)?").count(), 1);
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&gh).unwrap().flatten() {
            files.push((entry.file_name().into_string().unwrap(), code_before_tests(&entry.path())));
        }
        files.sort();
        assert_eq!(files.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["error.rs", "mod.rs", "parse.rs", "proc.rs", "reads.rs", "validate.rs"]);
        for (name, code) in &files {
            let lower = code.to_ascii_lowercase();
            for word in [
                "merge", "\"approve", "approve_", "request_changes", "dismiss", "maintainer_can_modify", "head_repo", "ready_for_review", "readyforreview", "requested_reviewers", "update-branch", "\"comments\"", "/comments",
                "/events", "git/refs", "graphql",
            ] {
                assert!(!lower.contains(word), "{name} spells {word}");
            }
        }
        // The reads only make paths: no process, no body, no method.
        let reads = &files.iter().find(|(name, _)| name == "reads.rs").unwrap().1;
        for word in ["Command", "Write", "\"POST\"", "\"PATCH\"", "\"PUT\"", "\"DELETE\"", "--method"] {
            assert!(!reads.contains(word), "reads.rs spells {word}");
        }
        assert_eq!(reads.matches("self.get_if(").count(), 1);
    }

    /// Where the writes that could touch a pull request are built. Only `workbench/pulls.rs`
    /// opens a pull request or posts a review, each right after a press. `UpdateIssue` stays
    /// where an issue is read (and a pull request refused) right before it is written.
    #[test]
    fn only_named_files_build_the_writes_near_a_pull_request() {
        fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    rust_files(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        for krate in ["core", "ai", "platform", "app", "term"] {
            for folder in ["src", "examples", "tests"] {
                rust_files(&crates.join(krate).join(folder), &mut files);
            }
        }
        let builders = |words: &[&str]| -> Vec<String> {
            let mut names: Vec<String> = files
                .iter()
                .filter(|file| {
                    let code = code_before_tests(file);
                    words.iter().any(|word| code.contains(word))
                })
                .map(|file| file.strip_prefix(&crates).unwrap().to_string_lossy().replace('\\', "/"))
                .filter(|name| name != "platform/src/gh/mod.rs")
                .collect();
            names.sort();
            names
        };
        assert_eq!(builders(&["CreatePullRequest {", "ReviewPullRequest {"]), ["app/src/workbench/pulls.rs"], "files that open or review a pull request");
        assert_eq!(builders(&["UpdateIssue {"]), ["app/src/workbench/shared.rs", "platform/src/gh/proc.rs"], "files that update an issue");
        // And no file anywhere has the words of an approval or of a change request.
        assert_eq!(builders(&["\"APPROVE\"", "\"REQUEST_CHANGES\"", "enablePullRequestAutoMerge", "markPullRequestReadyForReview"]), Vec::<String>::new());
    }
}
