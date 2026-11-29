//! Reading GitHub through the user's own GitHub CLI (`gh`), read only.
//!
//! Rules (see `docs/WORKBENCH.md`, "Step 2, part A"):
//! - `proc::run` is the only code that starts a process, and it takes a [`proc::Command`]:
//!   `--version`, `auth status`, `auth token --user <login>`, `api --method GET` and three
//!   writes ([`Write`]: create an issue, update an issue, create a label, each of one
//!   validated repository, the JSON body on stdin). There is no way to pass another verb, so
//!   nothing here can switch, refresh, log in, log out, delete or comment.
//! - Every call is an argument vector (no shell), has no console window, no stdin, a timeout
//!   that ends the process and its children, an output limit and can be cancelled.
//! - A token lives in a [`Token`], reaches only the child's environment, is never printed
//!   and is wiped when dropped. No error, log or `Debug` output holds one.

mod error;
mod parse;
mod proc;
mod validate;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

pub use error::{GhError, redact};
pub use proc::{CREATE_NO_WINDOW, Cancel};
pub use proc::Write;
pub use validate::{ApiPath, Etag, Login, Repo};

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
            let json: Value = serde_json::from_str(http.body.trim()).map_err(|_| GhError::Unreadable)?;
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
    /// One of the three writes, as `account`. The body is built here from typed fields and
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
        let json: Value = serde_json::from_str(http.body.trim()).map_err(|_| GhError::Unreadable)?;
        Ok(Response { status: http.status, etag: http.header("etag").map(str::to_string), json, pages: 1, truncated: false })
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

/// A write, with the repository as `owner/name` (checked when it is built).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteRequest {
    CreateIssue { repo: String, fields: IssueFields },
    UpdateIssue { repo: String, number: u64, fields: IssueFields },
    CreateLabel { repo: String, label: LabelFields },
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
        };
        let body = serde_json::to_vec(&json).map_err(|_| GhError::Unreadable)?;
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
        for krate in ["core", "ai", "platform", "app"] {
            for folder in ["src", "examples", "tests"] {
                rust_files(&crates.join(krate).join(folder), &mut files);
            }
        }
        assert!(files.len() > 20);
        let needles = ["Command::new(", ".spawn()", "process::Command", "tokio::process", "CreateProcess", "ShellExecute"];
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
        // are old and unrelated: `permissions.rs` opens a Windows Settings page and
        // `probe_single_instance.rs` (a manual probe, not part of the app) starts itself.
        assert_eq!(
            starters,
            ["platform/examples/probe_single_instance.rs", "platform/src/gh/proc.rs", "platform/src/permissions.rs"],
            "files that start a process"
        );
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let proc = code_of(&std::fs::read_to_string(src.join("gh").join("proc.rs")).unwrap());
        assert_eq!(proc.matches("process::Command::new(").count(), 1);
        assert_eq!(proc.matches(".spawn()").count(), 1);
        // No verb that changes an account, no other method, no delete, no comment, no form field.
        for word in ["\"switch\"", "\"refresh\"", "\"login\"", "\"logout\"", "\"setup-git\"", "\"PUT\"", "\"DELETE\"", "\"-f\"", "\"-F\"", "\"-X\"", "--paginate", "comments", "reactions"] {
            assert!(!proc.contains(word), "proc.rs spells {word}");
        }
        // The writes: exactly one POST spelling (create issue, create label), one PATCH (update
        // issue), the body only from stdin, and the three paths.
        assert_eq!(proc.matches("\"POST\"").count(), 1);
        assert_eq!(proc.matches("\"PATCH\"").count(), 1);
        assert_eq!(proc.matches("\"--input\"").count(), 1);
        assert_eq!(proc.matches("repos/{}/").count(), 3);
        assert_eq!(proc.matches("/issues\"").count() + proc.matches("/issues/{number}\"").count() + proc.matches("/labels\"").count(), 3);
        // The read method is fixed to GET.
        assert!(proc.contains("\"--method\",
                    \"GET\""));
    }
}
