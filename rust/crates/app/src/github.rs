//! The GitHub side of the workbench (`docs/WORKBENCH.md`, "GitHub accounts"). This file only reads
//! (the writes are in `workbench/shared.rs` and `people.rs`): it uses
//! the `gh` login of the person and stores no token. Every call here runs on the
//! workbench's own runtime, only after the person asked for it, and can be cancelled.
//!
//! Which program runs: normally the one `Gh::find()` finds. When `COMMIT_BIRD_DATA_DIR` is set
//! (every test and automated run) only `COMMIT_BIRD_GH` is used, and without it GitHub is off,
//! so a test can never reach the real `gh`.
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use commit_bird_core::workbench::{OrganizationRole, RepositoryAccess, RepositoryRole, Workspace, WorkspaceKind, visible_to_others};
pub use commit_bird_platform::gh::GhError;
use commit_bird_platform::gh::{Cancel, Gh};
use serde_json::Value;

/// Pages of repositories read at most; more is said honestly on the page.
pub const PAGES_MAX: usize = 3;
const PER_PAGE: &str = "100";
/// Longest message of GitHub shown to a person.
pub const MESSAGE_MAX: usize = 300;
const AFFILIATION: &str = "owner,collaborator,organization_member";

/// The program to run, by the rule above. `find` is only called without a data folder.
pub fn locate(data_folder_set: bool, commit_bird_gh: Option<PathBuf>, find: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    if data_folder_set { commit_bird_gh } else { find() }
}

/// [`locate`] for this process.
pub fn locate_here() -> Option<PathBuf> {
    locate(std::env::var_os("COMMIT_BIRD_DATA_DIR").is_some(), std::env::var_os("COMMIT_BIRD_GH").map(PathBuf::from).filter(|p| p.is_absolute()), Gh::find)
}

/// `text` as one line of plain text of at most `max` characters.
pub(crate) fn bounded_to(text: &str, max: usize) -> String {
    let one: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let one = one.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max { one } else { format!("{}…", one.chars().take(max.saturating_sub(1)).collect::<String>().trim_end()) }
}

/// A message of GitHub or of the CLI as one bounded line of plain text.
pub fn bounded(text: &str) -> String {
    bounded_to(text, MESSAGE_MAX)
}

/// What a person reads for an error: its sentence and next step, at most 300 characters.
/// When GitHub's own words are too long they are cut, never the next step after them.
pub fn error_text(error: &GhError) -> String {
    match error {
        GhError::Restricted { message } if !message.is_empty() => {
            let fixed = GhError::Restricted { message: "x".into() }.message().chars().count() - 1;
            GhError::Restricted { message: bounded_to(message, MESSAGE_MAX - fixed) }.message()
        }
        other => bounded(&other.message()),
    }
}

/// The error of a write that got no answer. Without "Try again": a second issue or a second
/// invitation could be the result.
pub fn unanswered_text(error: &GhError) -> String {
    let text = error_text(error);
    text.strip_suffix(" Try again.").map(str::to_string).unwrap_or(text)
}

// ---------- what the pages show ----------

/// One account of the CLI. `ready` is `None` until it was checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountView {
    pub login: String,
    pub active: bool,
    pub ready: Option<Result<(), GhError>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Connection {
    #[default]
    Unchecked,
    Connecting,
    Connected(Vec<AccountView>),
    Problem(GhError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgChoice {
    pub login: String,
    pub role: OrganizationRole,
}

/// Repository owners available to this signed-in account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Candidates {
    pub account: String,
    pub organizations: Vec<OrgChoice>,
    /// Owners that shared repositories with the account.
    pub owners: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoRow {
    pub full_name: String,
    /// `Some(true)` when anyone can see it; `None` when GitHub did not say.
    pub public: Option<bool>,
    pub role: RepositoryRole,
}

impl RepoRow {
    pub fn access(&self, now_ms: u64) -> RepositoryAccess {
        RepositoryAccess { role: self.role.name().into(), public: self.public, checked_at: now_ms }
    }
}

/// What a work of the CLI is doing, for the buttons and the automation state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Connect,
    Candidates,
    Repositories,
    Refresh,
    /// Reading the issues of a board repository.
    Board,
    /// A write the person asked for: publish, save, move, take over.
    Write,
    /// The read of a board repository before a publish.
    Check,
    /// Reading the people of a place.
    People,
    /// The reads before the confirm panel of an invitation.
    PeopleCheck,
    /// An invitation the person confirmed, or a cancelled one.
    Invite,
}

impl Work {
    pub fn name(self) -> &'static str {
        match self {
            Self::Connect => "connect",
            Self::Candidates => "candidates",
            Self::Repositories => "repositories",
            Self::Refresh => "refresh",
            Self::Board => "board",
            Self::Write => "write",
            Self::Check => "check",
            Self::People => "people",
            Self::PeopleCheck => "peopleCheck",
            Self::Invite => "invite",
        }
    }
}

/// Where an error is shown: next to the action that caused it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Spot {
    Settings,
    AddWorkspace,
    Repositories,
    Refresh,
    /// The Board toolbar (Refresh, Publish and the writes of shared tickets).
    Board,
    /// The same for the periodic read: shown in the toolbar, never as a message.
    BoardAuto,
    /// The People section of Settings.
    People,
}

impl Spot {
    pub fn name(self) -> &'static str {
        match self {
            Self::Settings => "settings",
            Self::AddWorkspace => "addWorkspace",
            Self::Repositories => "repositories",
            Self::Refresh => "refresh",
            Self::Board | Self::BoardAuto => "board",
            Self::People => "people",
        }
    }
}

/// The repository owner picker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddPanel {
    pub accounts: Vec<String>,
    pub account: String,
    pub candidates: Option<Candidates>,
    pub loading: bool,
}

impl AddPanel {
    /// The click may be queued while a different account starts loading.
    pub fn offers(&self, account: &str, kind: WorkspaceKind, login: &str) -> bool {
        if self.loading || self.account != account || !self.accounts.iter().any(|a| a == account) {
            return false;
        }
        let Some(found) = self.candidates.as_ref().filter(|c| c.account == account) else { return false };
        match kind {
            WorkspaceKind::Organization => found.organizations.iter().any(|org| org.login == login),
            WorkspaceKind::Owner => login == account || found.owners.iter().any(|owner| owner == login),
            WorkspaceKind::Personal => false,
        }
    }
}

/// The "Add from GitHub" list of one project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoPanel {
    pub project: String,
    pub rows: Vec<RepoRow>,
    pub more: bool,
    pub loading: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoardCheck {
    Private,
    Public,
    NoAccess,
}

#[derive(Clone, Debug, Default)]
pub struct GithubState {
    /// Whether a CLI program was found.
    pub program: bool,
    pub connection: Connection,
    pub work: Option<Work>,
    pub errors: BTreeMap<Spot, String>,
    pub add: Option<AddPanel>,
    pub list: Option<RepoPanel>,
    /// The board repository of a project, as of the last refresh.
    pub board: BTreeMap<String, BoardCheck>,
}

// ---------- texts ----------

pub fn role_text(role: RepositoryRole) -> &'static str {
    match role {
        RepositoryRole::None => "No access",
        RepositoryRole::Read => "Read",
        RepositoryRole::Triage => "Triage",
        RepositoryRole::Write => "Write",
        RepositoryRole::Maintain => "Maintain",
        RepositoryRole::Admin => "Admin",
    }
}

/// What the role does not allow, in words; nothing to say from Write up.
pub fn limit_text(role: RepositoryRole) -> Option<&'static str> {
    match role {
        RepositoryRole::None => Some("Your account cannot see this repository."),
        RepositoryRole::Read => Some("Read only: changes need a fork."),
        RepositoryRole::Triage => Some("You can move tickets, not push."),
        _ => None,
    }
}

pub const PUBLIC_TEXT: &str = "Public: its pull requests will be visible to everyone.";

pub fn visibility_text(public: Option<bool>) -> &'static str {
    match public {
        Some(true) => "Public",
        Some(false) => "Private",
        None => "Visibility unknown",
    }
}

pub fn board_text(check: &BoardCheck) -> &'static str {
    match check {
        BoardCheck::Private => "Private. Only people with access can see tickets shared there.",
        BoardCheck::Public => "Public. Tickets shared there would be visible to everyone.",
        BoardCheck::NoAccess => "Your account cannot see this repository.",
    }
}

pub fn org_role_text(role: OrganizationRole) -> &'static str {
    match role {
        OrganizationRole::Owner => "Owner",
        OrganizationRole::Member => "Member",
    }
}

/// How an account is doing, for a person.
pub fn ready_text(ready: &Option<Result<(), GhError>>) -> String {
    match ready {
        None => "Not checked yet".into(),
        Some(Ok(())) => "Ready".into(),
        Some(Err(error)) => error_text(error),
    }
}

/// "Organization acme-tools, as alice", or what Personal is.
pub fn workspace_line(workspace: &Workspace) -> String {
    match (workspace.kind, workspace.account.as_deref()) {
        (WorkspaceKind::Personal, _) | (_, None) => "Personal workspace. Everything stays on this PC.".into(),
        (kind, Some(account)) => {
            let word = if kind == WorkspaceKind::Organization { "Organization" } else { "Owner" };
            format!("{word} {}, as {account}", workspace.login.as_deref().unwrap_or(&workspace.name))
        }
    }
}

/// The name of a workspace in its select.
pub fn workspace_label(workspace: &Workspace) -> String {
    match workspace.kind {
        WorkspaceKind::Personal => "Personal (this PC only)".into(),
        WorkspaceKind::Organization => format!("Organization {}", workspace.name),
        WorkspaceKind::Owner => format!("Owner {}", workspace.name),
    }
}

/// What the GitHub section says about the connection, when it says one thing.
pub fn status_text(g: &GithubState) -> Option<String> {
    match (&g.connection, g.program) {
        (_, false) => Some("The GitHub CLI is not installed. Install it from cli.github.com, then choose Refresh.".to_string()),
        (Connection::Unchecked, _) => Some("Choose Connect to see the accounts you are signed in with.".to_string()),
        (Connection::Connecting, _) => Some("Connecting to the GitHub CLI…".to_string()),
        (Connection::Problem(GhError::NotSignedIn), _) => Some("Run gh auth login in a terminal, then choose Refresh.".to_string()),
        (Connection::Problem(error), _) => Some(error_text(error)),
        (Connection::Connected(accounts), _) if accounts.is_empty() => Some("No account is signed in.".to_string()),
        _ => None,
    }
}

// ---------- reading answers (pure) ----------

fn full_name(repository: &Value) -> Option<&str> {
    let name = repository.get("full_name")?.as_str()?;
    (name.split('/').count() == 2 && commit_bird_core::workbench::github_address(&format!("https://github.com/{name}")).is_some()).then_some(name)
}

/// The rows of a list answer; an entry that is not a repository is left out. `owner` keeps
/// only the repositories of that owner (without case).
pub fn rows_from(list: &Value, owner: Option<&str>) -> Vec<RepoRow> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|repository| {
            let full = full_name(repository)?;
            if owner.is_some_and(|owner| !full.split('/').next().unwrap_or("").eq_ignore_ascii_case(owner)) {
                return None;
            }
            Some(RepoRow { full_name: full.to_string(), public: Some(visible_to_others(repository)), role: RepositoryRole::from_repository(repository) })
        })
        .collect()
}

/// Organizations (with the role in them) and owners that shared repositories, from the
/// memberships and the repositories an account can reach.
pub fn candidates_from(account: &str, memberships: &Value, repositories: &Value) -> Candidates {
    let organizations: Vec<OrgChoice> = memberships
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m.get("state").and_then(Value::as_str).is_none_or(|s| s == "active"))
        .filter_map(|m| {
            let login = m.pointer("/organization/login")?.as_str()?;
            commit_bird_core::workbench::valid_login(login).then(|| OrgChoice { login: login.to_string(), role: OrganizationRole::from_membership(m.get("role").and_then(Value::as_str).unwrap_or("member")) })
        })
        .collect();
    let known = |login: &str| login.eq_ignore_ascii_case(account) || organizations.iter().any(|o| o.login.eq_ignore_ascii_case(login));
    let mut owners: Vec<String> = Vec::new();
    for repository in repositories.as_array().into_iter().flatten() {
        let Some(owner) = repository.pointer("/owner/login").and_then(Value::as_str) else { continue };
        if commit_bird_core::workbench::valid_login(owner) && !known(owner) && !owners.iter().any(|o| o.eq_ignore_ascii_case(owner)) {
            owners.push(owner.to_string());
        }
    }
    Candidates { account: account.to_string(), organizations, owners }
}

// ---------- the calls (blocking; run on the workbench runtime) ----------

pub(crate) fn gh(program: &std::path::Path) -> Gh {
    Gh::new(program.to_path_buf()).with_max_pages(PAGES_MAX)
}

/// The accounts of the CLI, each checked with one call as itself.
pub fn connect(program: &std::path::Path, cancel: &Cancel) -> Result<Vec<AccountView>, GhError> {
    let gh = gh(program);
    let accounts = gh.accounts(cancel)?;
    let mut views = Vec::new();
    for account in accounts {
        if cancel.is_cancelled() {
            return Err(GhError::Cancelled);
        }
        let ready = if account.usable { gh.get(&account.login, "user", &[], cancel).map(|_| ()) } else { Err(GhError::Expired) };
        if matches!(ready, Err(GhError::Cancelled)) {
            return Err(GhError::Cancelled);
        }
        views.push(AccountView { login: account.login, active: account.active, ready: Some(ready) });
    }
    Ok(views)
}

/// The accounts that can be used, and what the chosen one (or the active one) offers.
pub struct Opened {
    pub accounts: Vec<String>,
    pub account: String,
    pub candidates: Result<Candidates, GhError>,
}

/// Only an unscoped request may default to the active CLI account. When
/// the user picked a specific login, do not query any other account.
fn owner_account(accounts: &[commit_bird_platform::gh::Account], wanted: Option<&str>) -> Result<String, GhError> {
    let mut usable = accounts.iter().filter(|a| a.usable);
    let chosen = match wanted {
        Some(login) => {
            let mut matches = accounts.iter().filter(|a| a.login.eq_ignore_ascii_case(login));
            matches.next().filter(|a| a.usable && matches.next().is_none())
        }
        None => usable.clone().find(|a| a.active).or_else(|| usable.next()),
    };
    chosen.map(|a| a.login.clone()).ok_or(GhError::Expired)
}

pub fn open_add(program: &std::path::Path, wanted: Option<&str>, cancel: &Cancel) -> Result<Opened, GhError> {
    let accounts = gh(program).accounts(cancel)?;
    let chosen = owner_account(&accounts, wanted)?;
    let candidates = candidates(program, &chosen, cancel);
    let accounts = accounts.into_iter().filter(|a| a.usable).map(|a| a.login).collect();
    Ok(Opened { accounts, account: chosen, candidates })
}

pub fn candidates(program: &std::path::Path, account: &str, cancel: &Cancel) -> Result<Candidates, GhError> {
    let gh = gh(program);
    let memberships = gh.get(account, "user/memberships/orgs", &[("per_page", PER_PAGE)], cancel)?;
    let repositories = gh.get(account, "user/repos", &[("per_page", PER_PAGE), ("affiliation", AFFILIATION)], cancel)?;
    Ok(candidates_from(account, &memberships.json, &repositories.json))
}

/// The repositories of a workspace's owner that its account can reach.
pub fn repositories(program: &std::path::Path, workspace: &Workspace, cancel: &Cancel) -> Result<(Vec<RepoRow>, bool), GhError> {
    let (Some(account), Some(login)) = (workspace.account.as_deref(), workspace.login.as_deref()) else { return Err(GhError::NoAccess) };
    let gh = gh(program);
    let (response, owner) = match workspace.kind {
        WorkspaceKind::Organization => (gh.get(account, &format!("orgs/{login}/repos"), &[("per_page", PER_PAGE), ("type", "all")], cancel)?, None),
        _ => (gh.get(account, "user/repos", &[("per_page", PER_PAGE), ("affiliation", AFFILIATION)], cancel)?, Some(login)),
    };
    let mut rows = rows_from(&response.json, owner);
    rows.sort_by_key(|r| r.full_name.to_lowercase());
    Ok((rows, response.truncated))
}

/// One repository as the account sees it; a repository it cannot see is a row without role.
pub fn repository(program: &std::path::Path, account: &str, full: &str, cancel: &Cancel) -> Result<RepoRow, GhError> {
    match gh(program).get(account, &format!("repos/{full}"), &[], cancel) {
        Ok(response) => rows_from(&Value::Array(vec![response.json]), None).into_iter().next().ok_or(GhError::Unreadable),
        Err(GhError::NoAccess) => Ok(RepoRow { full_name: full.to_string(), public: None, role: RepositoryRole::None }),
        Err(error) => Err(error),
    }
}

/// What a refresh learned: access by lower-case `owner/name`, and the board repository.
pub struct Refreshed {
    pub access: BTreeMap<String, RepoRow>,
    pub board: Option<BoardCheck>,
    pub more: bool,
}

/// Lists the workspace's repositories, then asks about each wanted one that was not in the
/// list (a repository of another owner, or one beyond the pages read).
pub fn refresh(program: &std::path::Path, workspace: &Workspace, wanted: &BTreeSet<String>, board: Option<&str>, cancel: &Cancel) -> Result<Refreshed, GhError> {
    let account = workspace.account.clone().unwrap_or_default();
    let (rows, more) = repositories(program, workspace, cancel)?;
    let mut access: BTreeMap<String, RepoRow> = rows.into_iter().map(|r| (r.full_name.to_lowercase(), r)).collect();
    for name in wanted.iter().map(String::as_str).chain(board) {
        if let std::collections::btree_map::Entry::Vacant(slot) = access.entry(name.to_lowercase()) {
            slot.insert(repository(program, &account, name, cancel)?);
        }
    }
    let board = board.and_then(|name| access.get(&name.to_lowercase())).map(|row| match (row.role, row.public) {
        (RepositoryRole::None, _) => BoardCheck::NoAccess,
        (_, Some(false)) => BoardCheck::Private,
        _ => BoardCheck::Public,
    });
    Ok(Refreshed { access, board, more })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use serde_json::json;

    fn repo(full: &str, private: bool, role: &str) -> Value {
        json!({"full_name": full, "owner": {"login": full.split('/').next().unwrap()}, "private": private, "visibility": if private { "private" } else { "public" }, "role_name": role})
    }

    #[test]
    fn the_real_cli_is_unreachable_whenever_a_data_folder_is_set() {
        let never = || panic!("looked for the real gh");
        assert_eq!(locate(true, None, never), None);
        let fake = PathBuf::from("C:\\fake\\gh.exe");
        assert_eq!(locate(true, Some(fake.clone()), never), Some(fake));
        assert_eq!(locate(false, None, || Some(PathBuf::from("found"))), Some(PathBuf::from("found")));
        // This process runs under tests: a test never starts the real CLI by accident.
        let source = include_str!("github.rs").split("#[cfg(test)]").next().unwrap();
        assert_eq!(source.matches("Gh::find)").count(), 1);
        for banned in ["auth switch", "logout", "--method POST", "Command::new"] {
            assert!(!source.contains(banned), "{banned}");
        }
    }

    #[test]
    fn messages_are_one_bounded_line_of_plain_text() {
        let long = format!("restricted\n{}", "x".repeat(400));
        let text = bounded(&long);
        assert!(text.chars().count() <= MESSAGE_MAX && !text.contains('\n') && text.ends_with('…'));
        assert_eq!(bounded("a\t b\r\n c"), "a b c");
        // GitHub's words are cut, the next step after them stays.
        let restricted = error_text(&GhError::Restricted { message: "y".repeat(500) });
        assert!(restricted.chars().count() <= MESSAGE_MAX && restricted.contains('…') && restricted.ends_with("Ask an owner to approve it, then try again."), "{restricted}");
        let short = error_text(&GhError::Restricted { message: "Blocked by acme.".into() });
        assert_eq!(short, "An organization restricts this sign-in: Blocked by acme. Ask an owner to approve it, then try again.");
        for error in [GhError::NotInstalled, GhError::NotSignedIn, GhError::Expired, GhError::NoAccess, GhError::Unreachable, GhError::TimedOut, GhError::RateLimited { seconds: 5 }] {
            assert!(!error_text(&error).is_empty());
        }
    }

    #[test]
    fn an_explicit_login_never_falls_back_to_another_account() {
        use commit_bird_platform::gh::Account;
        let user = |login: &str, active, usable| Account { login: login.into(), active, usable };
        let mut accounts = vec![user("bob", false, true), user("alice", true, true)];
        assert_eq!(owner_account(&accounts, None).as_deref(), Ok("alice"));
        assert_eq!(owner_account(&accounts, Some("BOB")).as_deref(), Ok("bob"));
        for missing in ["", "removed"] {
            assert_eq!(owner_account(&accounts, Some(missing)), Err(GhError::Expired));
        }
        accounts[0].usable = false;
        assert_eq!(owner_account(&accounts, Some("bob")), Err(GhError::Expired));
        accounts.push(user("BOB", false, true));
        assert_eq!(owner_account(&accounts, Some("bob")), Err(GhError::Expired));
        assert_eq!(owner_account(&[], None), Err(GhError::Expired));
    }

    #[test]
    fn delayed_owner_clicks_must_match_the_loaded_account_and_owner_kind() {
        use WorkspaceKind::{Organization, Owner, Personal};
        let mut panel = AddPanel {
            accounts: vec!["alice".into(), "bob".into()], account: "alice".into(), loading: false,
            candidates: Some(Candidates {
                account: "alice".into(), owners: vec!["other".into()],
                organizations: vec![OrgChoice { login: "acme".into(), role: OrganizationRole::Member }],
            }),
        };
        assert!(panel.offers("alice", Organization, "acme"));
        assert!(panel.offers("alice", Owner, "alice"));
        assert!(panel.offers("alice", Owner, "other"));
        assert!(!panel.offers("alice", Owner, "acme"));
        assert!(!panel.offers("alice", Personal, "alice"));
        assert!(!panel.offers("bob", Organization, "acme"));
        panel.loading = true;
        assert!(!panel.offers("alice", Organization, "acme"));
        panel.loading = false;
        panel.account = "bob".into();
        assert!(!panel.offers("alice", Organization, "acme"));
        assert!(!panel.offers("bob", Organization, "acme"));
        panel.candidates = None;
        assert!(!panel.offers("bob", Owner, "bob"));
    }

    #[test]
    fn organizations_owners_and_the_own_account_are_told_apart() {
        let memberships = json!([
            {"role": "admin", "state": "active", "organization": {"login": "acme"}},
            {"role": "member", "state": "active", "organization": {"login": "globex"}},
            {"role": "member", "state": "pending", "organization": {"login": "later"}},
        ]);
        let repositories = json!([repo("alice/notes", false, "admin"), repo("acme/api", true, "admin"), repo("other/lib", false, "read"), repo("Other/second", false, "read"), {"nothing": 1}]);
        let found = candidates_from("alice", &memberships, &repositories);
        assert_eq!(found.organizations, [OrgChoice { login: "acme".into(), role: OrganizationRole::Owner }, OrgChoice { login: "globex".into(), role: OrganizationRole::Member }]);
        assert_eq!(found.owners, ["other"]);
    }

    #[test]
    fn rows_keep_role_and_visibility_and_only_the_owner_asked_for() {
        let list = json!([repo("acme/api", true, "admin"), repo("acme/site", false, "read"), repo("other/x", false, "write"), {"full_name": "../bad"}]);
        let rows = rows_from(&list, Some("ACME"));
        assert_eq!(rows.iter().map(|r| (r.full_name.as_str(), r.public, r.role)).collect::<Vec<_>>(), [("acme/api", Some(false), RepositoryRole::Admin), ("acme/site", Some(true), RepositoryRole::Read)]);
        assert_eq!(rows_from(&list, None).len(), 3);
        // The cached value says when it was read and that it is only a role name.
        let access = rows[0].access(7);
        assert_eq!((access.role.as_str(), access.checked_at), ("admin", 7));
    }

    #[test]
    fn limits_are_said_in_words() {
        assert_eq!(limit_text(RepositoryRole::Read), Some("Read only: changes need a fork."));
        assert_eq!(limit_text(RepositoryRole::Triage), Some("You can move tickets, not push."));
        assert_eq!(limit_text(RepositoryRole::None), Some("Your account cannot see this repository."));
        assert_eq!(limit_text(RepositoryRole::Write), None);
        assert_eq!(PUBLIC_TEXT, "Public: its pull requests will be visible to everyone.");
        assert_eq!(board_text(&BoardCheck::Public), "Public. Tickets shared there would be visible to everyone.");
    }

    #[test]
    fn the_workspace_line_names_kind_login_and_account() {
        let acme = Workspace::new(WorkspaceKind::Organization, "acme-tools", "alice", "acme-tools");
        assert_eq!(workspace_line(&acme), "Organization acme-tools, as alice");
        assert_eq!(workspace_label(&Workspace::personal()), "Personal (this PC only)");
        assert!(workspace_line(&Workspace::personal()).contains("this PC"));
    }
}
