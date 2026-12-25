//! Workspaces (where a project lives), what a repository role allows, and which
//! workspace a meeting belongs to. Plain files under the data folder: no process is
//! started and nothing touches the network. The GitHub side is `commit-bird-platform::gh`.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::projects::Project;
use super::tickets::Ticket;
use super::{LoadReport, PERSONAL_WORKSPACE, SkippedFile, is_id, read_text_file};
use crate::history::write_private_json;
use crate::text::bounded_text;

pub const WORKSPACES_FILE: &str = "workspaces.json";
pub const MEETING_WORKSPACES_FILE: &str = "meeting-workspaces.json";
pub const NAME_MAX: usize = 120;
/// At most this many workspaces besides Personal.
pub const WORKSPACES_MAX: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceKind {
    Personal,
    Organization,
    Owner,
}

/// Where a project lives. `account` is the signed-in GitHub account used for it;
/// `login` is the organization or owner on GitHub. Personal has neither.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: String,
    pub kind: WorkspaceKind,
    pub name: String,
    #[serde(default)]
    pub account: Option<String>,
    #[serde(default)]
    pub login: Option<String>,
}

impl Workspace {
    /// The workspace every data folder has.
    pub fn personal() -> Self {
        Self {
            id: PERSONAL_WORKSPACE.into(),
            kind: WorkspaceKind::Personal,
            name: "Personal".into(),
            account: None,
            login: None,
        }
    }

    /// A new workspace with a fresh id.
    pub fn new(kind: WorkspaceKind, name: &str, account: &str, login: &str) -> Self {
        Self {
            id: super::new_id(),
            kind,
            name: name.to_string(),
            account: Some(account.to_string()),
            login: Some(login.to_string()),
        }
    }
}

/// A GitHub login: letters, digits, `-` and `_`, 1 to 64 characters, not starting with `-`.
pub fn valid_login(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= 64
        && !login.starts_with('-')
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn normalize_workspace(workspace: &Workspace) -> Result<Workspace, String> {
    if !is_id(&workspace.id) {
        return Err("Invalid workspace identifier.".into());
    }
    if workspace.kind == WorkspaceKind::Personal {
        return Err("There is only one personal workspace.".into());
    }
    let name = bounded_text(Some(&workspace.name), NAME_MAX, "Workspace name", false)?;
    let account = workspace.account.as_deref().map(str::trim).unwrap_or("");
    let login = workspace.login.as_deref().map(str::trim).unwrap_or("");
    if !valid_login(account) {
        return Err("The workspace needs a GitHub account.".into());
    }
    if !valid_login(login) {
        return Err("The workspace needs an organization or owner name.".into());
    }
    Ok(Workspace {
        id: workspace.id.clone(),
        kind: workspace.kind,
        name,
        account: Some(account.to_string()),
        login: Some(login.to_string()),
    })
}

/// Reads `{key: ...}` from a store file; on failure copies the file to `<file>.bad`.
pub(super) fn read_keyed(file: &std::path::Path, key: &str, what: &str) -> Result<Option<Value>, String> {
    read_keyed_with_backup(file, key, what, true)
}

fn read_keyed_with_backup(file: &std::path::Path, key: &str, what: &str, backup: bool) -> Result<Option<Value>, String> {
    if !file.try_exists().map_err(|_| format!("Could not check the {what} file."))? {
        return Ok(None);
    }
    let value = read_text_file(file)
        .and_then(|text| serde_json::from_str::<Value>(&text).map_err(|e| e.to_string()))
        .map_err(|_| ())
        .and_then(|value| match value {
            Value::Object(mut map) => map.remove(key).ok_or(()),
            _ => Err(()),
        });
    match value {
        Ok(value) => Ok(Some(value)),
        Err(()) if !backup => Err(format!("The {what} file could not be read.")),
        Err(()) => {
            let mut backup = file.as_os_str().to_owned();
            backup.push(".bad");
            let _ = fs::copy(file, PathBuf::from(backup));
            let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            Err(format!("The {what} file could not be read. A copy was kept as {name}.bad."))
        }
    }
}

/// The workspaces of the data folder. Personal always exists and is not stored.
#[derive(Clone, Debug)]
pub struct WorkspaceStore {
    dir: PathBuf,
    workspaces: Vec<Workspace>,
    /// Entries that did not check out, exactly as read; written back with every change.
    kept: Vec<Value>,
}

impl WorkspaceStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), workspaces: Vec::new(), kept: Vec::new() }
    }

    pub fn file(&self) -> PathBuf {
        self.dir.join(WORKSPACES_FILE)
    }

    /// Reads `workspaces.json` (missing is empty). An entry that does not check out, or
    /// repeats an id or the same account and login, is reported and kept as read. A file
    /// that is not a list at all is copied to `workspaces.json.bad` and reported as an error.
    pub fn load(&mut self) -> Result<LoadReport, String> {
        self.load_file(true)
    }

    fn load_file(&mut self, backup: bool) -> Result<LoadReport, String> {
        self.workspaces.clear();
        self.kept.clear();
        let entries = match read_keyed_with_backup(&self.file(), "workspaces", "workspaces", backup)? {
            None => return Ok(LoadReport::default()),
            Some(Value::Array(entries)) => entries,
            Some(_) if !backup => return Err("The account list could not be read.".into()),
            Some(_) => {
                let _ = fs::copy(self.file(), self.dir.join("workspaces.json.bad"));
                return Err("The workspaces file could not be read. A copy was kept as workspaces.json.bad.".into());
            }
        };
        let mut report = LoadReport::default();
        for (index, entry) in entries.into_iter().enumerate() {
            // A well-formed Personal entry is accepted: Personal is built in and not stored.
            if entry.get("id").and_then(Value::as_str) == Some(PERSONAL_WORKSPACE)
                && entry.get("kind").and_then(Value::as_str) == Some("personal")
            {
                continue;
            }
            let checked = serde_json::from_value::<Workspace>(entry.clone())
                .map_err(|_| "The workspace could not be read.".to_string())
                .and_then(|workspace| normalize_workspace(&workspace))
                .and_then(|workspace| match self.clash(&workspace) {
                    Some(reason) => Err(reason),
                    None => Ok(workspace),
                });
            match checked {
                Ok(workspace) => {
                    self.workspaces.push(workspace);
                    report.loaded += 1;
                }
                Err(reason) => {
                    report.skipped.push(SkippedFile {
                        file: format!("{WORKSPACES_FILE} #{}", index + 1),
                        reason,
                    });
                    self.kept.push(entry);
                }
            }
        }
        Ok(report)
    }

    fn clash(&self, workspace: &Workspace) -> Option<String> {
        self.workspaces.iter().find_map(|existing| {
            if existing.id == workspace.id {
                Some("The workspace appears twice.".to_string())
            } else if existing.kind == workspace.kind
                && existing.account == workspace.account
                && existing.login == workspace.login
            {
                Some("That workspace already exists.".to_string())
            } else {
                None
            }
        })
    }

    /// Personal first, then the others in the order they were added.
    pub fn list(&self) -> Vec<Workspace> {
        let mut all = vec![Workspace::personal()];
        all.extend(self.workspaces.iter().cloned());
        all
    }

    pub fn get(&self, id: &str) -> Result<Workspace, String> {
        self.list()
            .into_iter()
            .find(|workspace| workspace.id == id)
            .ok_or_else(|| "Workspace not found.".to_string())
    }

    pub fn exists(&self, id: &str) -> bool {
        id == PERSONAL_WORKSPACE || self.workspaces.iter().any(|w| w.id == id)
    }

    /// Reopen the saved account without creating a backup or repairing it.
    /// A duplicate ID may have been rejected when parsing the rest of the
    /// file. It makes this particular identity ambiguous even if one row fits.
    pub fn matches_saved(&self, expected: &Workspace) -> bool {
        if expected.kind == WorkspaceKind::Personal || self.get(&expected.id).as_ref() != Ok(expected) {
            return false;
        }
        let mut saved = Self::new(&self.dir);
        saved.load_file(false).is_ok()
            && saved.get(&expected.id).as_ref() == Ok(expected)
            && !saved.kept.iter().any(|row| row.get("id").and_then(Value::as_str) == Some(expected.id.as_str()))
    }

    /// Adds a workspace and returns it as stored. Nothing changes when it is refused.
    pub fn add(&mut self, workspace: Workspace) -> Result<Workspace, String> {
        let workspace = normalize_workspace(&workspace)?;
        if let Some(reason) = self.clash(&workspace) {
            return Err(reason);
        }
        if self.workspaces.len() >= WORKSPACES_MAX {
            return Err(format!("There can be at most {WORKSPACES_MAX} workspaces."));
        }
        let mut workspaces = self.workspaces.clone();
        workspaces.push(workspace.clone());
        self.write(&workspaces)?;
        self.workspaces = workspaces;
        Ok(workspace)
    }

    /// Removes a workspace. Refused for Personal and while a project or a ticket uses it;
    /// removing one that is already gone succeeds.
    pub fn remove(&mut self, id: &str, projects: &[Project], tickets: &[Ticket]) -> Result<(), String> {
        if id == PERSONAL_WORKSPACE {
            return Err("The personal workspace cannot be removed.".into());
        }
        if !self.workspaces.iter().any(|w| w.id == id) {
            return Ok(());
        }
        let used_by_projects = projects.iter().filter(|p| p.workspace == id).count();
        let used_by_tickets = tickets.iter().filter(|t| t.workspace == id).count();
        if used_by_projects > 0 || used_by_tickets > 0 {
            return Err(format!(
                "This workspace is still used by {used_by_projects} project(s) and {used_by_tickets} ticket(s). Move or delete them first."
            ));
        }
        let workspaces: Vec<Workspace> =
            self.workspaces.iter().filter(|w| w.id != id).cloned().collect();
        self.write(&workspaces)?;
        self.workspaces = workspaces;
        Ok(())
    }

    fn write(&self, workspaces: &[Workspace]) -> Result<(), String> {
        let mut entries = workspaces
            .iter()
            .map(|w| serde_json::to_value(w).map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        entries.extend(self.kept.iter().cloned());
        write_private_json(&self.file(), &serde_json::json!({ "workspaces": entries }))
    }
}

// ---------------------------------------------------------------- roles

/// What an account can do in one repository, lowest to highest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RepositoryRole {
    None,
    Read,
    Triage,
    Write,
    Maintain,
    Admin,
}

/// What the workbench lets a role do. Read can create tickets (issues), triage can also
/// move and assign them, write can also push, admin can also manage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allowed {
    pub create_ticket: bool,
    pub move_ticket: bool,
    pub push: bool,
    pub manage: bool,
}

pub fn allowed(role: RepositoryRole) -> Allowed {
    Allowed {
        create_ticket: role >= RepositoryRole::Read,
        move_ticket: role >= RepositoryRole::Triage,
        push: role >= RepositoryRole::Write,
        manage: role >= RepositoryRole::Admin,
    }
}

impl RepositoryRole {
    /// The standard lower-case name, as GitHub says it and as it is cached.
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Read => "read",
            Self::Triage => "triage",
            Self::Write => "write",
            Self::Maintain => "maintain",
            Self::Admin => "admin",
        }
    }

    /// The role of a standard name (`write` and `push` alike), if it is one.
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "admin" => Some(Self::Admin),
            "maintain" => Some(Self::Maintain),
            "write" | "push" => Some(Self::Write),
            "triage" => Some(Self::Triage),
            "read" | "pull" => Some(Self::Read),
            "none" => Some(Self::None),
            _ => None,
        }
    }

    /// From a GitHub repository object: `role_name` when it is one of the standard names
    /// (a custom role is read from `permissions` instead), else the highest flag of
    /// `permissions`. Neither present gives `None`.
    pub fn from_repository(repository: &Value) -> Self {
        if let Some(role) = repository
            .get("role_name")
            .and_then(Value::as_str)
            .and_then(Self::from_name)
        {
            return role;
        }
        let Some(permissions) = repository.get("permissions").and_then(Value::as_object) else {
            return Self::None;
        };
        let flag = |key: &str| permissions.get(key).and_then(Value::as_bool).unwrap_or(false);
        [
            ("admin", Self::Admin),
            ("maintain", Self::Maintain),
            ("push", Self::Write),
            ("triage", Self::Triage),
            ("pull", Self::Read),
        ]
        .into_iter()
        .find(|(key, _)| flag(key))
        .map_or(Self::None, |(_, role)| role)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrganizationRole {
    Member,
    Owner,
}

impl OrganizationRole {
    /// From the `role` of an organization membership: `admin` is an owner, anything else
    /// a member.
    pub fn from_membership(role: &str) -> Self {
        if role.eq_ignore_ascii_case("admin") { Self::Owner } else { Self::Member }
    }

    /// Only an owner can invite people.
    pub fn can_invite(self) -> bool {
        self == Self::Owner
    }
}

/// Whether people other than the author could read what is published there. Public
/// repositories, and internal ones, need a confirmation first; one with no information
/// counts as visible.
pub fn visible_to_others(repository: &Value) -> bool {
    match repository.get("visibility").and_then(Value::as_str) {
        Some(visibility) => !visibility.eq_ignore_ascii_case("private"),
        None => repository.get("private").and_then(Value::as_bool) != Some(true),
    }
}

// ------------------------------------------------------- meeting workspaces

/// Which workspace each meeting belongs to; a meeting not listed is Personal.
#[derive(Clone, Debug)]
pub struct MeetingWorkspaces {
    dir: PathBuf,
    map: Vec<(String, String)>,
    kept: Map<String, Value>,
    unreadable: bool,
}

fn valid_workspace_id(id: &str) -> bool {
    id == PERSONAL_WORKSPACE || is_id(id)
}

impl MeetingWorkspaces {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), map: Vec::new(), kept: Map::new(), unreadable: true }
    }

    pub fn file(&self) -> PathBuf {
        self.dir.join(MEETING_WORKSPACES_FILE)
    }

    /// Reads `meeting-workspaces.json` (`{"meetings": {meeting id: workspace id}}`). An
    /// entry that is not a meeting id and a workspace id is reported and kept as read.
    pub fn load(&mut self) -> Result<LoadReport, String> {
        self.load_file(true)
    }

    fn load_file(&mut self, backup: bool) -> Result<LoadReport, String> {
        self.unreadable = true;
        self.map.clear();
        self.kept.clear();
        let entries = match read_keyed_with_backup(&self.file(), "meetings", "meeting workspaces", backup)? {
            None => Map::new(),
            Some(Value::Object(entries)) => entries,
            Some(_) if !backup => return Err("The meeting links could not be read.".into()),
            Some(_) => {
                let _ = fs::copy(self.file(), self.dir.join("meeting-workspaces.json.bad"));
                return Err("The meeting workspaces file could not be read. A copy was kept as meeting-workspaces.json.bad.".into());
            }
        };
        let mut report = LoadReport::default();
        for (meeting, value) in entries {
            match value.as_str() {
                Some(workspace) if is_id(&meeting) && valid_workspace_id(workspace) => {
                    if workspace != PERSONAL_WORKSPACE {
                        self.map.push((meeting, workspace.to_string()));
                    }
                    report.loaded += 1;
                }
                _ => {
                    report.skipped.push(SkippedFile {
                        file: format!("{MEETING_WORKSPACES_FILE} {meeting}"),
                        reason: "The entry could not be read.".into(),
                    });
                    self.kept.insert(meeting, value);
                }
            }
        }
        self.unreadable = false;
        Ok(report)
    }

    /// An unreadable link must never make a meeting look Personal to Ask AI.
    pub fn can_group(&self) -> bool {
        !self.unreadable && self.kept.is_empty()
    }

    /// Recheck the exact group and meeting IDs shown to the user. A changed
    /// account, missing link or damaged file requires another review. This
    /// check never writes the profile, even when a file is malformed.
    pub fn verify_group(&self, owners: &WorkspaceStore, chosen: &Workspace, ids: &[String]) -> bool {
        if !self.can_group() || ids.is_empty() || owners.get(&chosen.id).as_ref() != Ok(chosen) {
            return false;
        }
        let mut current = Self::new(&self.dir);
        let mut known = WorkspaceStore::new(&self.dir);
        if current.load_file(false).is_err() || !current.can_group()
            || !known.load_file(false).is_ok_and(|report| report.skipped.is_empty())
            || known.list() != owners.list()
        {
            return false;
        }
        let mut seen = std::collections::HashSet::new();
        ids.iter().all(|id| is_id(id) && seen.insert(id)
            && self.workspace_of(id) == chosen.id && current.workspace_of(id) == chosen.id)
    }

    /// An unchanged local ID must still refer to the original GitHub account.
    fn same_owner(&self, owners: &WorkspaceStore, owner: &str) -> bool {
        if owner == PERSONAL_WORKSPACE { return true; }
        let Ok(expected) = owners.get(owner) else { return false };
        owners.dir == self.dir && owners.matches_saved(&expected)
    }

    /// A single ticket destination is independent of unrelated malformed
    /// entries. Never treat a missing or malformed link for this ID as a grant.
    pub fn verify_owner(&self, owners: &WorkspaceStore, meeting: &str, owner: &str) -> bool {
        if self.unreadable || !is_id(meeting) || self.kept.contains_key(meeting)
            || self.workspace_of(meeting) != owner || !self.same_owner(owners, owner) {
            return false;
        }
        let mut current = Self::new(&self.dir);
        current.load_file(false).is_ok() && !current.kept.contains_key(meeting)
            && current.workspace_of(meeting) == owner
    }

    /// Every meeting that is not Personal, with its workspace.
    pub fn entries(&self) -> impl Iterator<Item = (&str, &str)> {
        self.map.iter().map(|(meeting, workspace)| (meeting.as_str(), workspace.as_str()))
    }

    pub fn workspace_of(&self, meeting_id: &str) -> &str {
        self.map
            .iter()
            .find(|(meeting, _)| meeting == meeting_id)
            .map_or(PERSONAL_WORKSPACE, |(_, workspace)| workspace.as_str())
    }

    /// Puts a meeting in a workspace that exists in `workspaces`. Personal removes the entry.
    pub fn set(&mut self, meeting_id: &str, workspace_id: &str, workspaces: &WorkspaceStore) -> Result<(), String> {
        if self.unreadable {
            return Err("Restore the meeting links file before changing a meeting's account.".into());
        }
        if !is_id(meeting_id) {
            return Err("Invalid meeting identifier.".into());
        }
        if !workspaces.exists(workspace_id) {
            return Err("Workspace not found.".into());
        }
        // A second writer or a restored backup may have changed other
        // meetings since launch. Never replace its map with our stale copy.
        let mut current = Self::new(&self.dir);
        if current.load_file(false).is_err() || self.kept.contains_key(meeting_id)
            || current.kept != self.kept
            || current.entries().collect::<std::collections::BTreeMap<_, _>>()
                != self.entries().collect::<std::collections::BTreeMap<_, _>>()
            || !self.same_owner(workspaces, workspace_id) {
            return Err("Meeting accounts changed. Reopen the app and review the destination.".into());
        }
        let mut map: Vec<(String, String)> =
            self.map.iter().filter(|(meeting, _)| meeting != meeting_id).cloned().collect();
        if workspace_id != PERSONAL_WORKSPACE {
            map.push((meeting_id.to_string(), workspace_id.to_string()));
        }
        self.write(&map)?;
        self.map = map;
        Ok(())
    }

    fn write(&self, map: &[(String, String)]) -> Result<(), String> {
        let mut meetings = self.kept.clone();
        for (meeting, workspace) in map {
            meetings.insert(meeting.clone(), Value::String(workspace.clone()));
        }
        write_private_json(&self.file(), &serde_json::json!({ "meetings": meetings }))
    }
}

/// A filter for "Ask AI": true for the meetings that belong to `workspace` (a meeting
/// that is not listed belongs to Personal). Meeting text is only ever offered to AI
/// together with the text of meetings of its own workspace.
pub fn same_workspace<'a>(
    meetings: &'a MeetingWorkspaces,
    workspace: &'a str,
) -> impl Fn(&str) -> bool + 'a {
    move |meeting_id| meetings.workspace_of(meeting_id) == workspace
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ws(login: &str) -> Workspace {
        Workspace::new(WorkspaceKind::Organization, login, "alice", login)
    }

    fn open(dir: &std::path::Path) -> WorkspaceStore {
        let mut store = WorkspaceStore::new(dir);
        store.load().unwrap();
        store
    }

    #[test]
    fn personal_is_always_there_and_first() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        assert_eq!(store.list(), vec![Workspace::personal()]);
        let acme = store.add(ws("acme")).unwrap();
        assert_eq!(store.list()[0].id, "personal");
        assert_eq!(store.list()[1], acme);
        assert!(store.exists("personal") && store.exists(&acme.id) && !store.exists("x"));
        // Personal is not stored and cannot be added or removed.
        let mut personal = Workspace::personal();
        assert!(store.add(personal.clone()).is_err());
        personal.id = super::super::new_id();
        assert!(store.add(personal).is_err());
        assert!(store.remove("personal", &[], &[]).is_err());
        assert_eq!(open(root.path()).list(), store.list());
    }

    #[test]
    fn add_checks_names_logins_and_repeats() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        store.add(ws("acme")).unwrap();
        assert!(store.add(ws("acme")).unwrap_err().contains("already exists"));
        let mut bad = ws("beta");
        bad.login = Some("-x".into());
        assert!(store.add(bad).is_err());
        let mut bad = ws("beta");
        bad.account = None;
        assert!(store.add(bad).is_err());
        let mut bad = ws("beta");
        bad.name = "  ".into();
        assert!(store.add(bad).is_err());
        let mut bad = ws("beta");
        bad.id = "nope".into();
        assert!(store.add(bad).is_err());
        assert_eq!(store.list().len(), 2);
        // Same login under another account is a different workspace.
        let mut other = ws("acme");
        other.account = Some("bob".into());
        assert!(store.add(other).is_ok());
    }

    #[test]
    fn remove_is_refused_while_projects_or_tickets_use_it() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        let acme = store.add(ws("acme")).unwrap();
        let mut project = Project::new("P");
        project.workspace = acme.id.clone();
        let error = store.remove(&acme.id, std::slice::from_ref(&project), &[]).unwrap_err();
        assert!(error.contains("1 project"), "{error}");
        assert!(store.exists(&acme.id));
        store.remove(&acme.id, &[], &[]).unwrap();
        assert!(!store.exists(&acme.id));
        store.remove(&acme.id, &[], &[]).unwrap();
        assert_eq!(open(root.path()).list().len(), 1);
    }

    #[test]
    fn unreadable_workspaces_are_kept_and_written_back() {
        let root = tempfile::tempdir().unwrap();
        let good = ws("acme");
        let strange = json!({"id": super::super::new_id(), "kind": "alien", "future": [1, 2]});
        let bad_login = json!({"id": super::super::new_id(), "kind": "owner", "name": "x", "account": "a b", "login": "c"});
        let personal = json!({"id": "personal", "kind": "owner", "name": "Imposter"});
        let real_personal = json!({"id": "personal", "kind": "personal", "name": "Personal"});
        fs::write(
            root.path().join(WORKSPACES_FILE),
            json!({"workspaces": [strange, serde_json::to_value(&good).unwrap(), bad_login, personal, real_personal]}).to_string(),
        )
        .unwrap();
        let mut store = WorkspaceStore::new(root.path());
        let report = store.load().unwrap();
        assert_eq!(report.loaded, 1);
        assert_eq!(report.skipped.len(), 3);
        store.add(ws("beta")).unwrap();
        let text = fs::read_to_string(root.path().join(WORKSPACES_FILE)).unwrap();
        assert!(text.contains("alien") && text.contains("future") && text.contains("a b"));
        let mut again = WorkspaceStore::new(root.path());
        let report = again.load().unwrap();
        assert_eq!((report.loaded, report.skipped.len()), (2, 3));
    }

    #[test]
    fn a_file_that_is_not_a_list_is_copied_aside() {
        let root = tempfile::tempdir().unwrap();
        for text in ["[1,2", "{\"workspaces\": 5}"] {
            fs::write(root.path().join(WORKSPACES_FILE), text).unwrap();
            let mut store = WorkspaceStore::new(root.path());
            assert!(store.load().unwrap_err().contains("workspaces.json.bad"));
            assert_eq!(fs::read_to_string(root.path().join("workspaces.json.bad")).unwrap(), text);
            assert_eq!(store.list().len(), 1);
        }
    }

    #[test]
    fn role_table() {
        use RepositoryRole::*;
        // role, create, move, push, manage
        let table = [
            (None, false, false, false, false),
            (Read, true, false, false, false),
            (Triage, true, true, false, false),
            (Write, true, true, true, false),
            (Maintain, true, true, true, false),
            (Admin, true, true, true, true),
        ];
        for (role, create, mv, push, manage) in table {
            let a = allowed(role);
            assert_eq!(
                (a.create_ticket, a.move_ticket, a.push, a.manage),
                (create, mv, push, manage),
                "{role:?}"
            );
        }
    }

    #[test]
    fn roles_from_role_name_or_permissions() {
        use RepositoryRole::*;
        for (name, role) in [("admin", Admin), ("maintain", Maintain), ("write", Write), ("triage", Triage), ("read", Read)] {
            assert_eq!(RepositoryRole::from_repository(&json!({"role_name": name})), role);
        }
        let perms = |admin, maintain, push, triage, pull| {
            json!({"permissions": {"admin": admin, "maintain": maintain, "push": push, "triage": triage, "pull": pull}})
        };
        assert_eq!(RepositoryRole::from_repository(&perms(true, true, true, true, true)), Admin);
        assert_eq!(RepositoryRole::from_repository(&perms(false, true, true, true, true)), Maintain);
        assert_eq!(RepositoryRole::from_repository(&perms(false, false, true, true, true)), Write);
        assert_eq!(RepositoryRole::from_repository(&perms(false, false, false, true, true)), Triage);
        assert_eq!(RepositoryRole::from_repository(&perms(false, false, false, false, true)), Read);
        assert_eq!(RepositoryRole::from_repository(&perms(false, false, false, false, false)), None);
        // A custom role name falls back to the permissions; role_name wins when standard.
        let custom = json!({"role_name": "deployers", "permissions": {"push": true, "pull": true}});
        assert_eq!(RepositoryRole::from_repository(&custom), Write);
        let both = json!({"role_name": "read", "permissions": {"admin": true}});
        assert_eq!(RepositoryRole::from_repository(&both), Read);
        assert_eq!(RepositoryRole::from_repository(&json!({})), None);
        assert_eq!(RepositoryRole::from_repository(&json!({"permissions": "x"})), None);
    }

    #[test]
    fn only_an_owner_can_invite() {
        assert_eq!(OrganizationRole::from_membership("admin"), OrganizationRole::Owner);
        assert_eq!(OrganizationRole::from_membership("member"), OrganizationRole::Member);
        assert_eq!(OrganizationRole::from_membership("billing_manager"), OrganizationRole::Member);
        assert!(OrganizationRole::Owner.can_invite());
        assert!(!OrganizationRole::Member.can_invite());
    }

    #[test]
    fn public_repositories_need_a_confirmation() {
        assert!(visible_to_others(&json!({"private": false})));
        assert!(visible_to_others(&json!({"visibility": "public", "private": false})));
        assert!(visible_to_others(&json!({"visibility": "internal", "private": true})));
        assert!(!visible_to_others(&json!({"private": true})));
        assert!(!visible_to_others(&json!({"visibility": "private", "private": true})));
        assert!(visible_to_others(&json!({})));
    }

    #[test]
    fn group_questions_require_the_same_account_and_only_its_reviewed_meetings() {
        let root = tempfile::tempdir().unwrap();
        let mut owners = open(root.path());
        let first = owners.add(ws("acme")).unwrap();
        let second = owners.add(Workspace::new(WorkspaceKind::Organization, "acme", "bob", "acme")).unwrap();
        let mut map = MeetingWorkspaces::new(root.path());
        map.load().unwrap();
        let (a, b, c) = (super::super::new_id(), super::super::new_id(), super::super::new_id());
        map.set(&a, &first.id, &owners).unwrap();
        map.set(&b, &second.id, &owners).unwrap();
        let personal = Workspace::personal();
        let ok = |owner: &Workspace, ids: &[&str]| map.verify_group(&owners, owner,
            &ids.iter().map(|id| id.to_string()).collect::<Vec<_>>());
        assert!(ok(&first, &[&a]) && ok(&second, &[&b]) && ok(&personal, &[&c]));
        assert!(!ok(&first, &[&b]) && !ok(&first, &[&a, &c]) && !ok(&personal, &[&a]));
        assert!(!ok(&first, &[]) && !ok(&first, &[&a, &a]) && !ok(&personal, &["bad"]));
        let mut changed = first.clone();
        changed.account = Some("bob".into());
        assert!(!ok(&changed, &[&a]));
        let mut separate = map.clone();
        separate.set(&c, &second.id, &owners).unwrap();
        assert!(!ok(&personal, &[&c]));
        fs::remove_file(map.file()).unwrap();
        assert!(!ok(&second, &[&b]));
        fs::write(owners.file(), "broken").unwrap();
        assert!(!ok(&personal, &[&c]));
        assert!(!root.path().join("workspaces.json.bad").exists());
    }

    #[test]
    fn a_reviewed_identity_must_still_be_unambiguous_on_disk() {
        let root = tempfile::tempdir().unwrap();
        let mut owners = open(root.path());
        let team = owners.add(ws("acme")).unwrap();
        let mut other = team.clone();
        other.account = Some("bob".into());
        assert!(owners.matches_saved(&team));
        assert!(!owners.matches_saved(&Workspace::personal()));
        assert!(!owners.matches_saved(&other));
        for data in [
            json!({"workspaces":[other]}).to_string(),
            json!({"workspaces":[team,other]}).to_string(),
            json!({"workspaces":[]}).to_string(),
            "broken".to_string(),
        ] {
            fs::write(owners.file(), &data).unwrap();
            assert!(!owners.matches_saved(&team));
            assert_eq!(fs::read_to_string(owners.file()).unwrap(), data);
            assert!(!root.path().join("workspaces.json.bad").exists());
        }
        fs::remove_file(owners.file()).unwrap();
        assert!(!owners.matches_saved(&team));
    }

    #[test]
    fn late_account_changes_cannot_redirect_drafts_or_replace_other_links() {
        let root = tempfile::tempdir().unwrap();
        let mut owners = open(root.path());
        let team = owners.add(ws("acme")).unwrap();
        let mut map = MeetingWorkspaces::new(root.path());
        map.load().unwrap();
        let (a, b) = (super::super::new_id(), super::super::new_id());
        map.set(&a, &team.id, &owners).unwrap();
        assert!(map.verify_owner(&owners, &a, &team.id));
        assert!(map.verify_owner(&owners, &b, PERSONAL_WORKSPACE));
        let mut changed = map.clone();
        changed.set(&b, &team.id, &owners).unwrap();
        let saved = fs::read(map.file()).unwrap();
        assert!(!map.verify_owner(&owners, &b, PERSONAL_WORKSPACE));
        assert!(map.set(&a, PERSONAL_WORKSPACE, &owners).is_err());
        assert_eq!(fs::read(map.file()).unwrap(), saved);
        map.load().unwrap();
        let mut other = team.clone();
        other.account = Some("bob".into());
        fs::write(owners.file(), json!({"workspaces":[other]}).to_string()).unwrap();
        assert!(!map.verify_owner(&owners, &a, &team.id));
        assert!(map.set(&super::super::new_id(), &team.id, &owners).is_err());
        assert_eq!(fs::read(map.file()).unwrap(), saved);
        fs::write(map.file(), "damaged").unwrap();
        assert!(map.set(&b, PERSONAL_WORKSPACE, &owners).is_err());
        assert_eq!(fs::read_to_string(map.file()).unwrap(), "damaged");
        assert!(!root.path().join("meeting-workspaces.json.bad").exists());
    }

    #[test]
    fn broken_meeting_links_never_fall_back_to_personal_or_overwrite_the_file() {
        let root = tempfile::tempdir().unwrap();
        let owners = open(root.path());
        let mut map = MeetingWorkspaces::new(root.path());
        let id = super::super::new_id();
        let ids = std::slice::from_ref(&id);
        assert!(!map.can_group());
        map.load().unwrap();
        assert!(map.verify_group(&owners, &Workspace::personal(), ids));
        fs::write(map.file(), "bad").unwrap();
        assert!(!map.verify_group(&owners, &Workspace::personal(), ids));
        assert!(!root.path().join("meeting-workspaces.json.bad").exists());
        assert!(map.load().is_err() && !map.can_group());
        assert!(map.set(&id, PERSONAL_WORKSPACE, &owners).is_err());
        assert_eq!(fs::read_to_string(map.file()).unwrap(), "bad");
        fs::write(map.file(), json!({"meetings": {id.clone(): false}}).to_string()).unwrap();
        assert_eq!(map.load().unwrap().skipped.len(), 1);
        assert!(!map.can_group());
        assert!(!map.verify_group(&owners, &Workspace::personal(), ids));
    }

    #[test]
    fn meetings_default_to_personal_and_filter_by_workspace() {
        let root = tempfile::tempdir().unwrap();
        let mut workspaces = open(root.path());
        let acme = workspaces.add(ws("acme")).unwrap();
        let mut meetings = MeetingWorkspaces::new(root.path());
        meetings.load().unwrap();
        let (a, b, c) = (super::super::new_id(), super::super::new_id(), super::super::new_id());
        meetings.set(&a, &acme.id, &workspaces).unwrap();
        meetings.set(&b, "personal", &workspaces).unwrap();
        assert!(meetings.set(&c, "missing", &workspaces).is_err());
        assert!(meetings.set("bad", &acme.id, &workspaces).is_err());
        assert_eq!(meetings.workspace_of(&a), acme.id);
        assert_eq!(meetings.workspace_of(&b), "personal");
        assert_eq!(meetings.workspace_of(&c), "personal");
        let in_acme = same_workspace(&meetings, &acme.id);
        assert!(in_acme(&a) && !in_acme(&b) && !in_acme(&c));
        let in_personal = same_workspace(&meetings, "personal");
        assert!(!in_personal(&a) && in_personal(&b) && in_personal(&c));
        let mut again = MeetingWorkspaces::new(root.path());
        assert_eq!(again.load().unwrap().loaded, 1);
        assert_eq!(again.workspace_of(&a), acme.id);
        again.set(&a, "personal", &workspaces).unwrap();
        assert_eq!(again.workspace_of(&a), "personal");
    }

    #[test]
    fn unreadable_meeting_entries_are_kept() {
        let root = tempfile::tempdir().unwrap();
        let workspaces = open(root.path());
        let good = super::super::new_id();
        fs::write(
            root.path().join(MEETING_WORKSPACES_FILE),
            json!({"meetings": {"not-an-id": "personal", good.clone(): "team", "x": 5}}).to_string(),
        )
        .unwrap();
        let mut meetings = MeetingWorkspaces::new(root.path());
        let report = meetings.load().unwrap();
        assert_eq!((report.loaded, report.skipped.len()), (0, 3));
        meetings.set(&super::super::new_id(), "personal", &workspaces).unwrap();
        let text = fs::read_to_string(root.path().join(MEETING_WORKSPACES_FILE)).unwrap();
        assert!(text.contains("not-an-id") && text.contains("team") && text.contains("\"x\""));
        fs::write(root.path().join(MEETING_WORKSPACES_FILE), "oops").unwrap();
        assert!(meetings.load().is_err());
        assert!(root.path().join("meeting-workspaces.json.bad").exists());
    }
}
