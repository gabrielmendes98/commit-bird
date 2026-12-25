//! Projects and their repositories, and the discovery of repositories already on
//! this PC. Discovery only reads folders and `.git` files; it starts no process.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{LoadReport, PERSONAL_WORKSPACE, SkippedFile, is_id, read_text_file};
use crate::history::write_private_json;
use crate::text::{bounded_text, js_len, js_trim};

/// File name inside the data folder.
pub const PROJECTS_FILE: &str = "projects.json";

pub const NAME_MAX: usize = 120;
pub const BRANCH_MAX: usize = 200;
pub const PATH_MAX: usize = 1_000;
/// At most this many repositories in one project.
pub const REPOSITORIES_MAX: usize = 20;
/// At most this many projects.
pub const PROJECTS_MAX: usize = 100;

/// Whether a repository can be used on this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readiness {
    Ready,
    NotGit,
    NotOnThisPc,
}

/// One repository of a project. `github` is `owner/name`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Repository {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub github: Option<String>,
    #[serde(default)]
    pub path: Option<PathBuf>,
    #[serde(default)]
    pub default_branch: Option<String>,
    /// What GitHub last said about the signed-in account's access. A cached value for
    /// showing, never a permission: GitHub decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<RepositoryAccess>,
}

/// The access of an account to a repository as of `checked_at`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryAccess {
    /// A standard role name (`none`, `read`, `triage`, `write`, `maintain`, `admin`).
    pub role: String,
    /// `Some(true)` when anyone can see the repository; `None` when GitHub did not say.
    #[serde(default)]
    pub public: Option<bool>,
    /// Milliseconds since 1970.
    pub checked_at: u64,
}

impl Repository {
    /// A repository with a fresh id and nothing else.
    pub fn new(name: &str) -> Self {
        Self {
            id: super::new_id(),
            name: name.to_string(),
            github: None,
            path: None,
            default_branch: None,
            access: None,
        }
    }

    /// An ordinary folder can still hold reference files for a ticket.
    pub fn readiness(&self) -> Readiness {
        let Some(dir) = self.path.as_deref().filter(|p| p.is_absolute() && p.is_dir()) else {
            return Readiness::NotOnThisPc;
        };
        if git_layout(dir).is_some() {
            Readiness::Ready
        } else {
            Readiness::NotGit
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    /// `"personal"` or the id of a workspace (see `WorkspaceStore`).
    pub workspace: String,
    #[serde(default)]
    pub repositories: Vec<Repository>,
    /// The GitHub `owner/name` that will hold the shared board. It is a repository of its
    /// own, usually private, and does not have to be one of `repositories`. Older files
    /// held the id of one of the project's repositories here; loading turns it into that
    /// repository's `owner/name`.
    #[serde(default)]
    pub board_repository: Option<String>,
}

impl Project {
    /// An empty personal project with a fresh id.
    pub fn new(name: &str) -> Self {
        Self {
            id: super::new_id(),
            name: name.to_string(),
            workspace: PERSONAL_WORKSPACE.into(),
            repositories: Vec::new(),
            board_repository: None,
        }
    }
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
}

/// `owner/name` with GitHub's allowed characters; no `.` or `..` parts.
fn valid_owner_name(value: &str) -> bool {
    let mut parts = value.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    [owner, name].iter().all(|part| {
        !part.is_empty() && *part != "." && *part != ".." && part.chars().all(is_name_char)
    })
}

/// The GitHub `owner/name` of a remote URL: https (with or without user, password
/// and `.git`), `git@github.com:owner/name` and `ssh://` URLs. Anything else, other
/// hosts included, gives `None`. Embedded credentials never appear in the result.
pub fn github_address(url: &str) -> Option<String> {
    let url = js_trim(url);
    let path = if let Some(rest) = url.strip_prefix("git@github.com:") {
        rest
    } else {
        let rest = ["https://", "ssh://"]
            .iter()
            .find_map(|scheme| strip_prefix_ignore_case(url, scheme))?;
        let (authority, path) = rest.split_once('/')?;
        // The user and password end at the last `@`; what follows is host[:port].
        let host_port = authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host);
        let (host, port) = match host_port.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (host_port, None),
        };
        if !host.eq_ignore_ascii_case("github.com")
            || port.is_some_and(|port| port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()))
        {
            return None;
        }
        path
    };
    let path = path.split(['?', '#']).next().unwrap_or("");
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    valid_owner_name(path).then(|| path.to_string())
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// The URL of each `[remote "name"]` section of a git config, in file order. `[url]`
/// and every other section is ignored; CRLF and comments are tolerated.
fn remote_urls(config: &str) -> Vec<(String, String)> {
    let mut remotes = Vec::new();
    let mut current: Option<String> = None;
    for raw in config.lines() {
        let mut line = js_trim(raw);
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        if let Some(header) = line.strip_prefix('[') {
            let Some((inside, after)) = header.split_once(']') else {
                current = None;
                continue;
            };
            let (kind, rest) = inside
                .split_once(char::is_whitespace)
                .unwrap_or((inside, ""));
            let rest = js_trim(rest);
            current = (kind.eq_ignore_ascii_case("remote")
                && rest.len() >= 2
                && rest.starts_with('"')
                && rest.ends_with('"'))
            .then(|| rest[1..rest.len() - 1].to_string());
            line = js_trim(after);
            if line.is_empty() {
                continue;
            }
        }
        let Some(name) = &current else { continue };
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if !js_trim(key).eq_ignore_ascii_case("url") {
            continue;
        }
        let value = js_trim(value);
        let value = [" #", " ;", "\t#", "\t;"]
            .iter()
            .filter_map(|mark| value.find(mark))
            .min()
            .map_or(value, |end| &value[..end]);
        let value = js_trim(value).trim_matches('"');
        // The first `url` of a remote wins.
        if !value.is_empty() && !remotes.iter().any(|(existing, _)| existing == name) {
            remotes.push((name.clone(), value.to_string()));
        }
    }
    remotes
}

/// The GitHub address of `origin`; without `origin`, of the only remote.
fn github_from_config(config: &str) -> Option<String> {
    let remotes = remote_urls(config);
    let url = match remotes.iter().find(|(name, _)| name == "origin") {
        Some((_, url)) => url,
        None if remotes.len() == 1 => &remotes[0].1,
        None => return None,
    };
    github_address(url)
}

/// `ref: refs/heads/main` gives `main`; a detached HEAD gives `None`.
fn branch_from_head(head: &str) -> Option<String> {
    let branch = js_trim(head).strip_prefix("ref:")?;
    let branch = js_trim(branch).strip_prefix("refs/heads/")?;
    (!branch.is_empty()).then(|| branch.to_string())
}

fn resolve(base: &Path, value: &str) -> PathBuf {
    let path = Path::new(value);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

/// Where `HEAD` and `config` of the repository in `dir` are: both in `.git` for a
/// normal clone; for a linked worktree (`.git` is a file with `gitdir:`) `HEAD` is in
/// that folder and `config` in the common folder it names. `None` when `dir` has no
/// usable `.git`. A `.git` that is a link is not followed.
fn git_layout(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let dot_git = dir.join(".git");
    let meta = fs::symlink_metadata(&dot_git).ok()?;
    if meta.file_type().is_symlink() {
        return None;
    }
    if meta.is_dir() {
        return dot_git.join("HEAD").is_file().then(|| (dot_git.clone(), dot_git));
    }
    if !meta.is_file() {
        return None;
    }
    let text = read_text_file(&dot_git).ok()?;
    let gitdir = text
        .lines()
        .find_map(|line| js_trim(line).strip_prefix("gitdir:").map(js_trim))
        .filter(|value| !value.is_empty())?;
    let gitdir = resolve(dir, gitdir);
    if !gitdir.join("HEAD").is_file() {
        return None;
    }
    let common = read_text_file(&gitdir.join("commondir"))
        .ok()
        .map(|value| resolve(&gitdir, js_trim(&value)))
        .filter(|common| common.join("config").is_file())
        .unwrap_or_else(|| gitdir.clone());
    Some((gitdir, common))
}

/// A repository found on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundRepository {
    /// The folder's name.
    pub name: String,
    pub path: PathBuf,
    /// `owner/name` of `origin` when it is on GitHub.
    pub github: Option<String>,
    /// The checked-out branch, none for a detached HEAD.
    pub branch: Option<String>,
}

fn inspect(dir: &Path) -> Option<FoundRepository> {
    let (head_dir, config_dir) = git_layout(dir)?;
    let github = read_text_file(&config_dir.join("config"))
        .ok()
        .and_then(|config| github_from_config(&config));
    let branch = read_text_file(&head_dir.join("HEAD"))
        .ok()
        .and_then(|head| branch_from_head(&head));
    let name = dir.file_name()?.to_string_lossy().into_owned();
    Some(FoundRepository {
        name,
        path: dir.to_path_buf(),
        github,
        branch,
    })
}

/// Folder names never searched.
const SKIPPED_FOLDERS: &[&str] = &["node_modules", "target", ".git"];

/// The most repositories one discovery returns.
pub const DISCOVER_MAX: usize = 500;

fn walk(dir: &Path, depth: usize, max_depth: usize, found: &mut Vec<FoundRepository>) {
    if found.len() >= DISCOVER_MAX {
        return;
    }
    if let Some(repository) = inspect(dir) {
        found.push(repository);
        // Nested clones and submodules belong to this one.
        return;
    }
    if depth >= max_depth {
        return;
    }
    // An unreadable folder is skipped, not an error.
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries
        .flatten()
        // `DirEntry::file_type` does not follow links, so links are never entered.
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            !SKIPPED_FOLDERS.contains(&name.as_str())
        })
        .map(|entry| entry.path())
        .collect();
    children.sort();
    for child in children {
        walk(&child, depth + 1, max_depth, found);
    }
}

/// Git repositories in `folders`, down to `max_depth` levels (0 checks only the folders
/// themselves). A repository is a folder whose `.git` is a folder or, for a linked
/// worktree, a file with `gitdir:`. Links are not followed and no search leaves the
/// given folders; only the `HEAD` and `config` a worktree points to are read. The same
/// GitHub repository cloned twice is returned twice. Sorted by path.
pub fn discover(folders: &[PathBuf], max_depth: usize) -> Vec<FoundRepository> {
    let mut found = Vec::new();
    for folder in folders {
        walk(folder, 0, max_depth, &mut found);
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found.dedup_by(|a, b| a.path == b.path);
    found
}

fn clean(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(js_trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn check_id(id: &str, what: &str) -> Result<(), String> {
    if is_id(id) {
        Ok(())
    } else {
        Err(format!("Invalid {what} identifier."))
    }
}

fn normalize_repository(repository: &Repository) -> Result<Repository, String> {
    check_id(&repository.id, "repository")?;
    let name = bounded_text(Some(&repository.name), NAME_MAX, "Repository name", false)?;
    let github = clean(&repository.github);
    if github
        .as_deref()
        .is_some_and(|value| !valid_owner_name(value))
    {
        return Err("A GitHub address must look like owner/name.".into());
    }
    let path = repository
        .path
        .as_ref()
        .map(|path| path.to_string_lossy().trim().to_string())
        .filter(|path| !path.is_empty());
    if path.as_deref().is_some_and(|path| js_len(path) > PATH_MAX) {
        return Err(format!(
            "A folder path must contain at most {PATH_MAX} characters."
        ));
    }
    let default_branch = clean(&repository.default_branch);
    if let Some(branch) = &default_branch
        && (js_len(branch) > BRANCH_MAX
            || branch.chars().any(|c| c.is_whitespace() || c.is_control()))
    {
        return Err("A branch name cannot contain spaces.".into());
    }
    Ok(Repository {
        id: repository.id.clone(),
        name,
        github,
        path: path.map(PathBuf::from),
        default_branch,
        access: match &repository.access {
            None => None,
            Some(access) if super::workspaces::RepositoryRole::from_name(&access.role).is_some() => {
                Some(access.clone())
            }
            // A cache that cannot be read is dropped; the next refresh fills it again.
            Some(_) => None,
        },
    })
}

/// The project as it will be stored: trimmed, checked, ids lower-case UUIDs.
fn normalize_project(project: &Project) -> Result<Project, String> {
    check_id(&project.id, "project")?;
    let name = bounded_text(Some(&project.name), NAME_MAX, "Project name", false)?;
    if project.workspace != PERSONAL_WORKSPACE && !is_id(&project.workspace) {
        return Err("The workspace is not valid.".into());
    }
    if project.repositories.len() > REPOSITORIES_MAX {
        return Err(format!(
            "A project can have at most {REPOSITORIES_MAX} repositories."
        ));
    }
    let repositories = project
        .repositories
        .iter()
        .map(normalize_repository)
        .collect::<Result<Vec<_>, _>>()?;
    let mut ids = HashSet::new();
    if !repositories
        .iter()
        .all(|repository| ids.insert(repository.id.as_str()))
    {
        return Err("A repository can only be listed once in a project.".into());
    }
    let board_repository = match clean(&project.board_repository) {
        None => None,
        // A file of an older version names one of the repositories by its id.
        Some(value) if ids.contains(value.as_str()) => repositories
            .iter()
            .find(|repository| repository.id == value)
            .and_then(|repository| repository.github.clone()),
        Some(value) => Some(
            github_address(&value)
                .or_else(|| valid_owner_name(&value).then_some(value))
                .ok_or("The board repository must look like owner/name.")?,
        ),
    };
    Ok(Project {
        id: project.id.clone(),
        name,
        workspace: project.workspace.clone(),
        repositories,
        board_repository,
    })
}

/// The projects of the data folder, kept in `projects.json`.
#[derive(Clone, Debug)]
pub struct ProjectStore {
    dir: PathBuf,
    projects: Vec<Project>,
    /// Entries of `projects.json` that did not check out, exactly as they were read. They
    /// are written back with every save, so a project is never lost by an update.
    kept: Vec<serde_json::Value>,
}

impl ProjectStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            projects: Vec::new(),
            kept: Vec::new(),
        }
    }

    pub fn file(&self) -> PathBuf {
        self.dir.join(PROJECTS_FILE)
    }

    /// Reads `projects.json` (a missing file is an empty store). A project that does
    /// not check out, or appears twice, is reported and kept as it was read: it stays in
    /// the file with every save. A file that cannot be read at all is kept as
    /// `projects.json.bad` and reported as an error, so a later save does not destroy
    /// it; the store stays empty.
    pub fn load(&mut self) -> Result<LoadReport, String> {
        self.load_file(true)
    }

    fn load_file(&mut self, backup: bool) -> Result<LoadReport, String> {
        self.projects.clear();
        self.kept.clear();
        let file = self.file();
        if !file.exists() {
            return Ok(LoadReport::default());
        }
        let entries = read_text_file(&file)
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).map_err(|e| e.to_string()))
            .and_then(|value| match value {
                serde_json::Value::Object(mut map) => match map.remove("projects") {
                    Some(serde_json::Value::Array(entries)) => Ok(entries),
                    _ => Err("There is no list of projects.".to_string()),
                },
                _ => Err("The file is not an object.".to_string()),
            });
        let entries = match entries {
            Ok(entries) => entries,
            Err(_) if !backup => return Err("The projects file could not be read.".into()),
            Err(_) => {
                let mut backup = file.as_os_str().to_owned();
                backup.push(".bad");
                let _ = fs::copy(&file, PathBuf::from(backup));
                return Err(
                    "The projects file could not be read. A copy was kept as projects.json.bad."
                        .into(),
                );
            }
        };
        let mut report = LoadReport::default();
        let mut ids = HashSet::new();
        for (index, entry) in entries.into_iter().enumerate() {
            let checked = serde_json::from_value::<Project>(entry.clone())
                .map_err(|_| "The project could not be read.".to_string())
                .and_then(|project| normalize_project(&project));
            match checked {
                Ok(project) if ids.insert(project.id.clone()) => {
                    self.projects.push(project);
                    report.loaded += 1;
                }
                other => {
                    let reason = match other {
                        Err(reason) => reason,
                        Ok(_) => "The project appears twice.".into(),
                    };
                    report.skipped.push(SkippedFile {
                        file: format!("{PROJECTS_FILE} #{}", index + 1),
                        reason,
                    });
                    self.kept.push(entry);
                }
            }
        }
        Ok(report)
    }

    /// A review must still match exactly one project on disk. A damaged
    /// entry with the same ID also makes this destination ambiguous.
    /// This read never creates backups or changes the live store.
    pub fn matches_saved(&self, expected: &Project) -> bool {
        if self.get(&expected.id).as_ref() != Ok(expected)
            || !self.file().symlink_metadata().is_ok_and(|meta| meta.is_file())
        {
            return false;
        }
        let mut current = Self::new(&self.dir);
        current.load_file(false).is_ok()
            && current.get(&expected.id).as_ref() == Ok(expected)
            && !current.kept.iter().any(|entry| entry.get("id").and_then(|id| id.as_str()) == Some(expected.id.as_str()))
    }

    pub fn list(&self) -> Vec<Project> {
        self.projects.clone()
    }

    pub fn get(&self, id: &str) -> Result<Project, String> {
        check_id(id, "project")?;
        self.projects
            .iter()
            .find(|project| project.id == id)
            .cloned()
            .ok_or_else(|| "Project not found.".to_string())
    }

    /// Adds the project or replaces the one with the same id, and returns it as
    /// stored. Nothing changes, on disk or here, when the project is refused or the
    /// write fails.
    pub fn save(&mut self, project: Project) -> Result<Project, String> {
        if is_id(&project.workspace) {
            return Err("Use save_in for a project outside the personal workspace.".into());
        }
        self.store(project)
    }

    /// Like `save`, for a project whose `workspace` must be one of `workspaces`.
    pub fn save_in(&mut self, project: Project, workspaces: &super::WorkspaceStore) -> Result<Project, String> {
        if !workspaces.exists(&project.workspace) {
            return Err("The workspace does not exist.".into());
        }
        self.store(project)
    }

    fn store(&mut self, project: Project) -> Result<Project, String> {
        let project = normalize_project(&project)?;
        let mut projects = self.projects.clone();
        match projects
            .iter()
            .position(|existing| existing.id == project.id)
        {
            Some(index) => projects[index] = project.clone(),
            None if projects.len() >= PROJECTS_MAX => {
                return Err(format!("There can be at most {PROJECTS_MAX} projects."));
            }
            None => projects.push(project.clone()),
        }
        self.write(&projects)?;
        self.projects = projects;
        Ok(project)
    }

    /// Removes a project; removing one that is already gone succeeds.
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        check_id(id, "project")?;
        if !self.projects.iter().any(|project| project.id == id) {
            return Ok(());
        }
        let projects: Vec<Project> = self
            .projects
            .iter()
            .filter(|p| p.id != id)
            .cloned()
            .collect();
        self.write(&projects)?;
        self.projects = projects;
        Ok(())
    }

    /// The projects, then the entries that were kept as they were read.
    fn write(&self, projects: &[Project]) -> Result<(), String> {
        let mut entries = projects
            .iter()
            .map(|project| serde_json::to_value(project).map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        entries.extend(self.kept.iter().cloned());
        write_private_json(&self.file(), &serde_json::json!({ "projects": entries }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// A clone in `root/name` with the given git config and HEAD.
    fn clone(root: &Path, name: &str, config: &str, head: &str) -> PathBuf {
        let dir = root.join(name);
        write(&dir.join(".git/config"), config);
        write(&dir.join(".git/HEAD"), head);
        dir
    }

    const ORIGIN: &str = "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = https://github.com/acme/api.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n";

    #[test]
    fn github_addresses_from_every_url_form() {
        for (url, expected) in [
            ("https://github.com/acme/api", Some("acme/api")),
            ("https://github.com/acme/api.git", Some("acme/api")),
            ("https://github.com/acme/api/", Some("acme/api")),
            ("HTTPS://GitHub.com/Acme/Api.git", Some("Acme/Api")),
            ("https://octo@github.com/acme/api.git", Some("acme/api")),
            (
                "https://octo:ghp_secret@github.com/acme/api.git",
                Some("acme/api"),
            ),
            (
                "https://x-access-token:abc@github.com/acme/my.repo",
                Some("acme/my.repo"),
            ),
            ("git@github.com:acme/api.git", Some("acme/api")),
            ("git@github.com:acme/api", Some("acme/api")),
            ("ssh://git@github.com/acme/api.git", Some("acme/api")),
            ("ssh://git@github.com:22/acme/api.git", Some("acme/api")),
            ("  https://github.com/acme/api.git\r\n", Some("acme/api")),
            ("https://github.com/acme/api.git?x=1#y", Some("acme/api")),
            ("https://gitlab.com/acme/api.git", None),
            ("https://github.com.evil.com/acme/api.git", None),
            ("https://github.com@evil.com/acme/api.git", None),
            ("https://evil.com/github.com/acme/api", None),
            ("git@gitlab.com:acme/api.git", None),
            ("https://github.com/acme", None),
            ("https://github.com/acme/api/extra", None),
            ("https://github.com/../api", None),
            ("https://github.com/acme/ap i", None),
            ("https://github.com:abc/acme/api", None),
            ("http://github.com/acme/api", None),
            ("file:///home/me/api", None),
            ("../api", None),
            ("", None),
        ] {
            assert_eq!(github_address(url).as_deref(), expected, "{url:?}");
        }
    }

    #[test]
    fn credentials_never_reach_the_address() {
        let address = github_address("https://octo:ghp_topsecret@github.com/acme/api.git").unwrap();
        assert_eq!(address, "acme/api");
        assert!(!address.contains("ghp_") && !address.contains('@') && !address.contains(':'));
    }

    #[test]
    fn config_parsing_handles_crlf_comments_and_url_sections() {
        let config = "[url \"git@github.com:\"]\r\n\tinsteadOf = https://github.com/\r\n\turl = https://github.com/wrong/one\r\n; comment\r\n[remote \"upstream\"]\r\n\turl = https://github.com/other/fork.git\r\n[REMOTE \"origin\"]\r\n  # note\r\n  URL = https://github.com/acme/api.git ; trailing\r\n  pushurl = https://github.com/acme/ignored.git\r\n";
        assert_eq!(
            remote_urls(config),
            [
                (
                    "upstream".to_string(),
                    "https://github.com/other/fork.git".to_string()
                ),
                (
                    "origin".to_string(),
                    "https://github.com/acme/api.git".to_string()
                ),
            ]
        );
        assert_eq!(github_from_config(config).as_deref(), Some("acme/api"));
        // The url section alone gives nothing, and so does no remote at all.
        assert_eq!(
            github_from_config("[url \"x\"]\n\turl = https://github.com/a/b\n"),
            None
        );
        assert_eq!(github_from_config("[core]\n\tbare = false\n"), None);
        // Several remotes without origin: no guess. A single remote is used.
        let two = "[remote \"a\"]\n\turl = git@github.com:x/a.git\n[remote \"b\"]\n\turl = git@github.com:x/b.git\n";
        assert_eq!(github_from_config(two), None);
        assert_eq!(
            github_from_config(&two[..two.find("[remote \"b\"]").unwrap()]).as_deref(),
            Some("x/a")
        );
        // Same section on one line as the key.
        assert_eq!(
            github_from_config("[remote \"origin\"] url = git@github.com:x/y.git\n").as_deref(),
            Some("x/y")
        );
    }

    #[test]
    fn branches_from_head() {
        assert_eq!(
            branch_from_head("ref: refs/heads/main\n").as_deref(),
            Some("main")
        );
        assert_eq!(
            branch_from_head("ref: refs/heads/feat/x\r\n").as_deref(),
            Some("feat/x")
        );
        assert_eq!(
            branch_from_head("0123456789abcdef0123456789abcdef01234567\n"),
            None
        );
        assert_eq!(branch_from_head("ref: refs/tags/v1\n"), None);
    }

    #[test]
    fn discovery_finds_clones_and_reads_remote_and_branch() {
        let root = tempfile::tempdir().unwrap();
        clone(root.path(), "api", ORIGIN, "ref: refs/heads/main\n");
        clone(
            root.path(),
            "nested/web",
            "[remote \"origin\"]\r\n\turl = git@github.com:acme/web.git\r\n",
            "ref: refs/heads/dev\r\n",
        );
        clone(
            root.path(),
            "local-only",
            "[core]\n\tbare = false\n",
            "ref: refs/heads/trunk\n",
        );
        clone(
            root.path(),
            "detached",
            ORIGIN,
            "0123456789abcdef0123456789abcdef01234567\n",
        );
        let found = discover(&[root.path().to_path_buf()], 3);
        let summary: Vec<_> = found
            .iter()
            .map(|r| (r.name.as_str(), r.github.as_deref(), r.branch.as_deref()))
            .collect();
        assert_eq!(
            summary,
            [
                ("api", Some("acme/api"), Some("main")),
                ("detached", Some("acme/api"), None),
                ("local-only", None, Some("trunk")),
                ("web", Some("acme/web"), Some("dev")),
            ]
        );
    }

    #[test]
    fn several_remotes_use_origin() {
        let root = tempfile::tempdir().unwrap();
        let config = "[remote \"upstream\"]\n\turl = https://github.com/up/stream.git\n[remote \"origin\"]\n\turl = https://github.com/me/fork.git\n[remote \"zzz\"]\n\turl = https://github.com/z/z.git\n";
        clone(root.path(), "fork", config, "ref: refs/heads/main\n");
        let found = discover(&[root.path().to_path_buf()], 1);
        assert_eq!(found[0].github.as_deref(), Some("me/fork"));
    }

    #[test]
    fn the_same_repository_cloned_twice_is_returned_twice() {
        let root = tempfile::tempdir().unwrap();
        clone(root.path(), "api", ORIGIN, "ref: refs/heads/main\n");
        clone(root.path(), "api-copy", ORIGIN, "ref: refs/heads/other\n");
        // The same folder given twice, or through its parent, is listed once.
        let found = discover(
            &[
                root.path().to_path_buf(),
                root.path().join("api"),
                root.path().to_path_buf(),
            ],
            1,
        );
        assert_eq!(found.len(), 2);
        assert!(
            found
                .iter()
                .all(|r| r.github.as_deref() == Some("acme/api"))
        );
        assert_ne!(found[0].path, found[1].path);
    }

    #[test]
    fn discovery_skips_build_folders_and_respects_the_depth() {
        let root = tempfile::tempdir().unwrap();
        clone(
            root.path(),
            "node_modules/dep",
            ORIGIN,
            "ref: refs/heads/main\n",
        );
        clone(
            root.path(),
            "target/debug/thing",
            ORIGIN,
            "ref: refs/heads/main\n",
        );
        clone(root.path(), "a/b/c/deep", ORIGIN, "ref: refs/heads/main\n");
        clone(root.path(), "a/near", ORIGIN, "ref: refs/heads/main\n");
        let names = |depth| -> Vec<String> {
            discover(&[root.path().to_path_buf()], depth)
                .into_iter()
                .map(|r| r.name)
                .collect()
        };
        assert_eq!(names(2), ["near"]);
        assert_eq!(names(4), ["deep", "near"]);
        assert_eq!(names(0), Vec::<String>::new());
        // A clone inside a clone belongs to the outer one.
        clone(
            root.path(),
            "a/near/vendor/inner",
            ORIGIN,
            "ref: refs/heads/main\n",
        );
        assert_eq!(names(6), ["deep", "near"]);
    }

    #[test]
    fn the_given_folder_may_itself_be_a_repository() {
        let root = tempfile::tempdir().unwrap();
        let dir = clone(root.path(), "api", ORIGIN, "ref: refs/heads/main\n");
        let found = discover(std::slice::from_ref(&dir), 0);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, dir);
    }

    #[test]
    fn linked_worktrees_read_the_common_config_and_their_own_head() {
        let root = tempfile::tempdir().unwrap();
        let main = clone(root.path(), "main-clone", ORIGIN, "ref: refs/heads/main\n");
        let worktree_git = main.join(".git/worktrees/feature");
        write(&worktree_git.join("HEAD"), "ref: refs/heads/feature\n");
        write(&worktree_git.join("commondir"), "../..\n");
        let linked = root.path().join("feature-tree");
        write(
            &linked.join(".git"),
            &format!("gitdir: {}\n", worktree_git.display()),
        );
        let found = discover(std::slice::from_ref(&linked), 0);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "feature-tree");
        assert_eq!(found[0].github.as_deref(), Some("acme/api"));
        assert_eq!(found[0].branch.as_deref(), Some("feature"));
        // A relative gitdir and a missing commondir work too.
        let other_git = root.path().join("store/wt");
        write(&other_git.join("HEAD"), "ref: refs/heads/topic\n");
        write(&other_git.join("config"), ORIGIN);
        let relative = root.path().join("rel");
        write(&relative.join(".git"), "gitdir: ../store/wt\r\n");
        let found = discover(&[relative], 0);
        assert_eq!(found[0].branch.as_deref(), Some("topic"));
        assert_eq!(found[0].github.as_deref(), Some("acme/api"));
        // A `.git` file that points nowhere is not a repository.
        let broken = root.path().join("broken");
        write(&broken.join(".git"), "gitdir: ../nowhere\n");
        write(&root.path().join("garbage/.git"), "not a pointer\n");
        assert!(discover(&[broken, root.path().join("garbage")], 0).is_empty());
    }

    #[test]
    fn unreadable_and_missing_folders_are_skipped() {
        let root = tempfile::tempdir().unwrap();
        clone(root.path(), "api", ORIGIN, "ref: refs/heads/main\n");
        let found = discover(
            &[
                root.path().join("does-not-exist"),
                root.path().join("api/.git/HEAD"),
                root.path().to_path_buf(),
            ],
            2,
        );
        assert_eq!(found.len(), 1);
        // A file among the folders, and an empty list, are fine.
        assert!(discover(&[], 3).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        clone(outside.path(), "secret", ORIGIN, "ref: refs/heads/main\n");
        std::os::unix::fs::symlink(outside.path(), root.path().join("link")).unwrap();
        let linked_git = root.path().join("linked-git");
        fs::create_dir_all(&linked_git).unwrap();
        std::os::unix::fs::symlink(outside.path().join("secret/.git"), linked_git.join(".git"))
            .unwrap();
        assert!(discover(&[root.path().to_path_buf()], 4).is_empty());
    }

    #[test]
    fn readiness_distinguishes_a_checkout_from_an_ordinary_or_missing_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut repository = Repository::new("api");
        assert_eq!(repository.readiness(), Readiness::NotOnThisPc);
        repository.path = Some(dir.path().to_path_buf());
        assert_eq!(repository.readiness(), Readiness::NotGit);
        fs::create_dir(dir.path().join(".git")).unwrap();
        assert_eq!(repository.readiness(), Readiness::NotGit);
        write(&dir.path().join(".git/HEAD"), "ref: refs/heads/main\n");
        assert_eq!(repository.readiness(), Readiness::Ready);
        repository.path = Some(dir.path().join("gone"));
        assert_eq!(repository.readiness(), Readiness::NotOnThisPc);
        // A file is not a repository folder.
        let file = dir.path().join("file");
        fs::write(&file, "x").unwrap();
        repository.path = Some(file);
        assert_eq!(repository.readiness(), Readiness::NotOnThisPc);
    }

    #[test]
    fn readiness_follows_a_worktree_pointer_but_rejects_a_broken_one() {
        let root = tempfile::tempdir().unwrap();
        let linked = root.path().join("linked");
        let mut repo = Repository::new("linked");
        repo.path = Some(linked.clone());
        write(&linked.join(".git"), "garbage\n");
        assert_eq!(repo.readiness(), Readiness::NotGit);
        write(&linked.join(".git"), "gitdir: ../metadata\n");
        assert_eq!(repo.readiness(), Readiness::NotGit);
        write(&root.path().join("metadata/HEAD"), "0123456789abcdef0123456789abcdef01234567\n");
        assert_eq!(repo.readiness(), Readiness::Ready);
    }

    fn sample_project() -> Project {
        let mut project = Project::new("  Checkout  ");
        let mut api = Repository::new("api");
        api.github = Some(" acme/api ".into());
        api.default_branch = Some("main".into());
        let web = Repository::new("web");
        project.board_repository = Some("acme/board".into());
        project.repositories = vec![api, web];
        project
    }

    #[test]
    fn projects_are_saved_normalized_and_reloaded() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ProjectStore::new(dir.path());
        assert_eq!(store.load().unwrap(), LoadReport::default());
        assert!(store.list().is_empty());
        let saved = store.save(sample_project()).unwrap();
        assert_eq!(saved.name, "Checkout");
        assert_eq!(saved.repositories[0].github.as_deref(), Some("acme/api"));
        assert_eq!(store.get(&saved.id).unwrap(), saved);
        let mut renamed = saved.clone();
        renamed.name = "Checkout v2".into();
        store.save(renamed).unwrap();
        assert_eq!(store.list().len(), 1);

        let mut again = ProjectStore::new(dir.path());
        assert_eq!(again.load().unwrap().loaded, 1);
        assert_eq!(again.list()[0].name, "Checkout v2");
        again.remove(&saved.id).unwrap();
        again.remove(&saved.id).unwrap();
        assert!(again.list().is_empty());
        let mut third = ProjectStore::new(dir.path());
        assert_eq!(third.load().unwrap().loaded, 0);
        assert_eq!(third.get(&saved.id).unwrap_err(), "Project not found.");
    }

    #[test]
    fn save_in_needs_an_existing_workspace_and_old_data_stays_personal() {
        use super::super::workspaces::{Workspace, WorkspaceKind, WorkspaceStore};
        let dir = tempfile::tempdir().unwrap();
        let mut workspaces = WorkspaceStore::new(dir.path());
        let acme = workspaces
            .add(Workspace::new(WorkspaceKind::Organization, "Acme", "alice", "acme"))
            .unwrap();
        let mut store = ProjectStore::new(dir.path());
        let mut project = sample_project();
        project.workspace = acme.id.clone();
        assert!(store.save(project.clone()).is_err());
        assert!(store.save_in(project.clone(), &workspaces).is_ok());
        let mut missing = sample_project();
        missing.workspace = super::super::new_id();
        assert_eq!(store.save_in(missing, &workspaces).unwrap_err(), "The workspace does not exist.");
        let mut gone = sample_project();
        gone.workspace = "team".into();
        assert!(store.save_in(gone, &workspaces).is_err());
        // Personal works through both, and a reload keeps each project's workspace.
        assert!(store.save_in(sample_project(), &workspaces).is_ok());
        let mut again = ProjectStore::new(dir.path());
        assert_eq!(again.load().unwrap().loaded, 2);
        assert!(again.list().iter().any(|p| p.workspace == acme.id));
        assert!(again.list().iter().any(|p| p.workspace == "personal"));
    }

    #[test]
    fn invalid_projects_are_refused_and_change_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ProjectStore::new(dir.path());
        let good = store.save(sample_project()).unwrap();
        let before = fs::read_to_string(store.file()).unwrap();

        let mut cases: Vec<(Project, &str)> = Vec::new();
        let mut p = sample_project();
        p.id = "../settings".into();
        cases.push((p, "Invalid project identifier."));
        let mut p = sample_project();
        p.name = "   ".into();
        cases.push((p, "Project name must contain between 1 and 120 characters."));
        let mut p = sample_project();
        p.workspace = "team".into();
        cases.push((p, "The workspace is not valid."));
        let mut p = sample_project();
        p.repositories[0].id = "UPPER".into();
        cases.push((p, "Invalid repository identifier."));
        let mut p = sample_project();
        p.repositories[1].id = p.repositories[0].id.clone();
        cases.push((p, "A repository can only be listed once in a project."));
        let mut p = sample_project();
        p.repositories[0].github = Some("https://github.com/acme/api".into());
        cases.push((p, "A GitHub address must look like owner/name."));
        let mut p = sample_project();
        p.repositories[0].default_branch = Some("my branch".into());
        cases.push((p, "A branch name cannot contain spaces."));
        let mut p = sample_project();
        p.board_repository = Some("acme".into());
        cases.push((p, "The board repository must look like owner/name."));
        let mut p = sample_project();
        p.board_repository = Some("https://gitlab.com/acme/board".into());
        cases.push((p, "The board repository must look like owner/name."));
        let mut p = sample_project();
        p.board_repository = Some("acme/bo ard".into());
        cases.push((p, "The board repository must look like owner/name."));
        let mut p = sample_project();
        p.repositories = (0..=REPOSITORIES_MAX)
            .map(|i| Repository::new(&format!("r{i}")))
            .collect();
        p.board_repository = None;
        cases.push((p, "A project can have at most 20 repositories."));
        for (project, message) in cases {
            assert_eq!(store.save(project).unwrap_err(), message);
        }
        assert_eq!(fs::read_to_string(store.file()).unwrap(), before);
        assert_eq!(store.list(), [good]);
        assert_eq!(
            store.get("nope").unwrap_err(),
            "Invalid project identifier."
        );
        assert_eq!(
            store.remove("nope").unwrap_err(),
            "Invalid project identifier."
        );
    }

    #[test]
    fn a_failed_write_keeps_the_old_file_and_state() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ProjectStore::new(dir.path());
        let saved = store.save(sample_project()).unwrap();
        let before = fs::read_to_string(store.file()).unwrap();
        // Make the rename target impossible: projects.json becomes a folder in a new store.
        let blocked = tempfile::tempdir().unwrap();
        fs::create_dir(blocked.path().join(PROJECTS_FILE)).unwrap();
        let mut broken = ProjectStore::new(blocked.path());
        assert!(broken.save(Project::new("x")).is_err());
        assert!(broken.list().is_empty());
        // And in the working store nothing was disturbed.
        assert_eq!(fs::read_to_string(store.file()).unwrap(), before);
        assert_eq!(store.get(&saved.id).unwrap(), saved);
        let leftovers = fs::read_dir(blocked.path()).unwrap().count();
        assert_eq!(leftovers, 1, "no temporary file is left behind");
    }

    #[test]
    fn reviewing_a_saved_project_never_accepts_a_changed_or_ambiguous_record() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ProjectStore::new(dir.path());
        let saved = store.save(sample_project()).unwrap();
        assert!(store.matches_saved(&saved));
        let mut changed = saved.clone();
        changed.repositories[0].github = Some("other/api".into());
        assert!(!store.matches_saved(&changed));
        for entries in [
            serde_json::json!([changed]),
            serde_json::json!([saved, saved]),
            serde_json::json!([saved, {"id": saved.id}]),
        ] {
            let data = serde_json::json!({"projects":entries}).to_string();
            fs::write(store.file(), &data).unwrap();
            assert!(!store.matches_saved(&saved));
            assert_eq!(fs::read_to_string(store.file()).unwrap(), data);
        }
        fs::write(store.file(), "{not valid").unwrap();
        assert!(!store.matches_saved(&saved));
        assert!(!dir.path().join("projects.json.bad").exists());
        fs::remove_file(store.file()).unwrap();
        assert!(!store.matches_saved(&saved));
        assert_eq!(store.get(&saved.id).unwrap(), saved);
    }

    #[test]
    fn a_corrupt_file_is_kept_and_reported() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(PROJECTS_FILE), "{ not json").unwrap();
        let mut store = ProjectStore::new(dir.path());
        let error = store.load().unwrap_err();
        assert!(error.contains("projects.json.bad"), "{error}");
        assert_eq!(
            fs::read_to_string(dir.path().join("projects.json.bad")).unwrap(),
            "{ not json"
        );
        assert!(store.list().is_empty());
    }

    #[test]
    fn one_bad_project_does_not_stop_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let good = sample_project();
        let mut bad = sample_project();
        bad.id = "bad".into();
        let text = serde_json::json!({ "projects": [bad, good.clone(), good.clone()] }).to_string();
        fs::write(dir.path().join(PROJECTS_FILE), text).unwrap();
        let mut store = ProjectStore::new(dir.path());
        let report = store.load().unwrap();
        assert_eq!(report.loaded, 1);
        assert_eq!(report.skipped.len(), 2);
        assert_eq!(report.skipped[0].file, "projects.json #1");
        assert_eq!(report.skipped[1].reason, "The project appears twice.");
    }

    #[test]
    fn the_board_repository_is_any_github_repository_and_credentials_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ProjectStore::new(dir.path());
        for (typed, stored) in [
            ("acme/board", Some("acme/board")),
            ("  acme/board  ", Some("acme/board")),
            ("https://github.com/acme/board.git", Some("acme/board")),
            ("git@github.com:acme/board.git", Some("acme/board")),
            (
                "https://octo:ghp_secret@github.com/acme/board.git",
                Some("acme/board"),
            ),
            ("   ", None),
        ] {
            let mut project = sample_project();
            project.board_repository = Some(typed.into());
            let saved = store.save(project).unwrap();
            assert_eq!(saved.board_repository.as_deref(), stored, "{typed:?}");
        }
        let text = fs::read_to_string(store.file()).unwrap();
        assert!(!text.contains("ghp_") && !text.contains("secret"), "{text}");
        // It is not one of the project's repositories, and that is fine.
        let saved = store.list().remove(0);
        assert!(
            saved
                .repositories
                .iter()
                .all(|r| r.github.as_deref() != Some("acme/board"))
        );
    }

    #[test]
    fn an_old_file_with_a_repository_id_loads_as_its_address() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = sample_project();
        let with_address = old.repositories[0].id.clone();
        let without_address = old.repositories[1].id.clone();
        let mut second = old.clone();
        second.id = crate::workbench::new_id();
        old.board_repository = Some(with_address);
        second.board_repository = Some(without_address);
        let text = serde_json::json!({ "projects": [old, second] }).to_string();
        fs::write(dir.path().join(PROJECTS_FILE), text).unwrap();
        let mut store = ProjectStore::new(dir.path());
        let report = store.load().unwrap();
        assert_eq!((report.loaded, report.skipped.len()), (2, 0));
        let projects = store.list();
        assert_eq!(projects[0].board_repository.as_deref(), Some("acme/api"));
        assert_eq!(projects[1].board_repository, None);
    }

    fn entry(project: &Project) -> serde_json::Value {
        serde_json::to_value(project).unwrap()
    }

    fn stored_entries(store: &ProjectStore) -> Vec<serde_json::Value> {
        let text = fs::read_to_string(store.file()).unwrap();
        let file: serde_json::Value = serde_json::from_str(&text).unwrap();
        file["projects"].as_array().unwrap().clone()
    }

    #[test]
    fn a_project_that_does_not_check_out_stays_in_the_file_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let mut bad_name = entry(&sample_project());
        bad_name["name"] = "   ".into();
        let mut bad_workspace = entry(&sample_project());
        bad_workspace["workspace"] = "team".into();
        // A shape that is not a project at all, with a field a newer version may know.
        let strange = serde_json::json!({ "id": 5, "future": { "a": [1, 2.5, null] } });
        let good = sample_project();
        let duplicate = entry(&good);
        let text = serde_json::json!({
            "projects": [bad_name, good.clone(), bad_workspace, strange, duplicate]
        })
        .to_string();
        fs::write(dir.path().join(PROJECTS_FILE), text).unwrap();
        let mut store = ProjectStore::new(dir.path());
        let report = store.load().unwrap();
        assert_eq!(report.loaded, 1);
        let files: Vec<&str> = report.skipped.iter().map(|s| s.file.as_str()).collect();
        assert_eq!(
            files,
            [
                "projects.json #1",
                "projects.json #3",
                "projects.json #4",
                "projects.json #5"
            ]
        );
        assert_eq!(report.skipped[3].reason, "The project appears twice.");
        let kept = report.skipped.len();

        // Every kind of save and remove writes them back, equal as parsed JSON.
        let mut changed = store.list().remove(0);
        changed.name = "Renamed".into();
        store.save(changed).unwrap();
        let extra = store.save(Project::new("Another")).unwrap();
        store.remove(&extra.id).unwrap();
        let entries = stored_entries(&store);
        assert_eq!(entries.len(), 1 + kept);
        assert_eq!(entries[0]["name"], "Renamed");
        let got = &entries[1..];
        assert_eq!(got.len(), kept);
        assert!(got.iter().any(|v| v["name"] == "   "));
        assert!(got.iter().any(|v| v["workspace"] == "team"));
        assert!(
            got.iter()
                .any(|v| v["future"] == serde_json::json!({ "a": [1, 2.5, null] }))
        );
        assert!(got.iter().any(|v| v["name"] == "  Checkout  "), "the duplicate as read");

        // A fresh load reports the same ones again.
        let mut again = ProjectStore::new(dir.path());
        let report = again.load().unwrap();
        assert_eq!((report.loaded, report.skipped.len()), (1, kept));
        // Removing the last good project keeps them too.
        let id = again.list()[0].id.clone();
        again.remove(&id).unwrap();
        assert_eq!(stored_entries(&again).len(), kept);
    }

    #[test]
    fn the_stored_format_is_camel_case() {
        let value = serde_json::to_value(sample_project()).unwrap();
        assert!(value.get("boardRepository").is_some());
        assert!(value["repositories"][0].get("defaultBranch").is_some());
        assert_eq!(value["workspace"], "personal");
    }

    #[test]
    fn cached_access_is_kept_checked_and_optional() {
        use super::super::workspaces::RepositoryRole;
        let dir = tempfile::tempdir().unwrap();
        let mut store = ProjectStore::new(dir.path());
        let mut project = Project::new("Access");
        let mut repository = Repository::new("api");
        repository.github = Some("acme/api".into());
        assert!(repository.access.is_none());
        repository.access = Some(RepositoryAccess { role: RepositoryRole::Triage.name().into(), public: Some(false), checked_at: 5 });
        let mut odd = Repository::new("odd");
        odd.access = Some(RepositoryAccess { role: "owner-ish".into(), public: None, checked_at: 1 });
        project.repositories = vec![repository.clone(), odd];
        let saved = store.save(project).unwrap();
        assert_eq!(saved.repositories[0].access, repository.access);
        // An unknown role is dropped, not trusted.
        assert!(saved.repositories[1].access.is_none());
        let mut again = ProjectStore::new(dir.path());
        again.load().unwrap();
        assert_eq!(again.list()[0].repositories[0].access, repository.access);
        // Without a cache nothing is written for it.
        let text = std::fs::read_to_string(dir.path().join(PROJECTS_FILE)).unwrap();
        assert_eq!(text.matches("\"access\"").count(), 1);
    }
}
