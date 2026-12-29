//! People of a GitHub workspace and the invitations a person sends from the app
//! (`docs/WORKBENCH.md`, "People and invitations"): what is read, who may invite, the check before the confirm
//! panel, the texts, and the calls. This is the only file that builds a people write.
//!
//! Rules kept here:
//! - A write is built only from a [`Ready`], which only [`check`] makes: it has just read that
//!   the account may invite and that the person has no access and no invitation yet. What
//!   cannot be ruled out is refused.
//! - Invitations and cancellations require fresh access. A different target, recipient,
//!   seat warning or pending invitation requires a new review.
//! - Meeting focus can stop a job up to the moment the write starts; the write itself is not
//!   stopped, and nothing here sends one twice.
//! - Everything GitHub says is bounded plain text. A login typed by a person reaches a path
//!   only after it was checked.
use std::path::Path;

use commit_bird_core::workbench::{OrganizationRole, RepositoryRole, Workspace, WorkspaceKind, visible_to_others};
use commit_bird_platform::gh::{Cancel, Email, Gh, GhError, Invitee, Login, Permission, Repo, WriteRequest};
use serde_json::Value;

use crate::github::{bounded_to, error_text, gh, org_role_text, role_text, unanswered_text, visibility_text};
use crate::workbench::WorkbenchState;

/// Adds the scope that organization invitations need. The app never runs it: it is shown and
/// copied only. Never built from anything GitHub says.
pub const SCOPE_COMMAND: &str = "gh auth refresh -h github.com -s admin:org";
pub const TICK_TEXT: &str = "I checked who is invited, and where";
pub const PERSONAL_TEXT: &str = "People are per GitHub workspace. Personal stays on this PC.";
/// Names listed in the sentence that says who can invite.
const NAMES_MAX: usize = 20;
/// Longest login, name, role or date kept from GitHub.
const WORD_MAX: usize = 80;

// ---------- what is shown ----------

/// Where people are: an organization, or one repository of an owner's workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Organization(String),
    /// `owner/name`
    Repository(String),
}

impl Place {
    pub fn name(&self) -> &str {
        match self {
            Self::Organization(name) | Self::Repository(name) => name,
        }
    }

    pub fn is_organization(&self) -> bool {
        matches!(self, Self::Organization(_))
    }
}

/// Rows of up to three pages. `more`: GitHub has more than were read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows<T> {
    pub rows: Vec<T>,
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub login: String,
    /// The role as GitHub says it, for people.
    pub role: String,
    /// An owner of the organization, or admin of the repository.
    pub manages: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    Login(String),
    Email(String),
}

impl Who {
    pub fn text(&self) -> &str {
        match self {
            Self::Login(text) | Self::Email(text) => text,
        }
    }

    fn is(&self, other: &Who) -> bool {
        match (self, other) {
            (Self::Login(a), Self::Login(b)) | (Self::Email(a), Self::Email(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        }
    }
}

/// An invitation that was not answered yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub id: u64,
    pub who: Who,
    pub role: String,
    pub inviter: String,
    /// As GitHub gives it.
    pub date: String,
    pub expired: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Team {
    pub id: u64,
    pub name: String,
}

/// What one read of a place gave. A list that was refused keeps its reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct People {
    pub place: Place,
    pub account: String,
    /// GitHub says the account is an owner of the organization, or admin of the repository.
    pub may_invite: bool,
    pub people: Result<Rows<Person>, GhError>,
    /// `None`: not asked, because only those who may invite can see it.
    pub pending: Option<Result<Rows<Pending>, GhError>>,
    pub teams: Result<Rows<Team>, GhError>,
    /// Repositories: whether anyone can see it.
    pub public: Option<bool>,
    /// Repositories: whether an organization owns it; `None` when GitHub did not say.
    pub org_owned: Option<bool>,
}

/// The paid seats of an organization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seats {
    Free,
    Paid { plan: String, used: u64, seats: u64 },
    Unknown,
}

/// What a person asked for in the form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub place: Place,
    pub account: String,
    pub who: Who,
    pub team: Option<u64>,
    pub permission: Permission,
}

/// An invitation that was checked and can be confirmed. Only [`check`] makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    place: Place,
    account: String,
    who: Who,
    /// The id GitHub gave for a login.
    id: Option<u64>,
    team: Option<Team>,
    permission: Permission,
    seats: Seats,
    public: Option<bool>,
    org_owned: Option<bool>,
}

impl Ready {
    pub fn place(&self) -> &Place {
        &self.place
    }

    pub fn account(&self) -> &str {
        &self.account
    }

    pub fn who(&self) -> &Who {
        &self.who
    }
}

/// A panel for the stills, where nothing was checked. It has no id, so [`invite`] never sends it.
pub fn ready_for_shot(org: &str, account: &str, login: &str, team: Team, seats: Seats) -> Ready {
    Ready { place: Place::Organization(org.into()), account: account.into(), who: Who::Login(login.into()), id: None, team: Some(team), permission: Permission::Read, seats, public: None, org_owned: None }
}

/// The confirm panel of an invitation.
#[derive(Clone, Debug)]
pub struct InviteDialog {
    /// The workspace it was opened in.
    pub workspace: String,
    pub ready: Ready,
    /// The tick "I checked who is invited, and where".
    pub understood: bool,
}

/// The confirm panel of a cancelled invitation.
#[derive(Clone, Debug)]
pub struct CancelDialog {
    pub workspace: String,
    pub place: Place,
    pub account: String,
    pub pending: Pending,
}

/// What the last check or write said. `scope`: the command that adds the scope is shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Note {
    pub text: String,
    pub error: bool,
    pub scope: bool,
}

impl Note {
    pub fn info(text: impl Into<String>) -> Self {
        Self { text: text.into(), error: false, scope: false }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self { text: text.into(), error: true, scope: false }
    }
}

/// The People section of Settings. Empty until the person presses "Load people".
#[derive(Clone, Debug, Default)]
pub struct PeopleState {
    /// The repository chosen in the workspace of an owner.
    pub repository: String,
    pub people: Option<People>,
    pub read_at: u64,
    /// A write happened after the list was read.
    pub stale: bool,
    pub note: Option<Note>,
    pub dialog: Option<InviteDialog>,
    pub cancel: Option<CancelDialog>,
    /// Counts the invitations that were sent, so the form empties after one.
    pub sent: u64,
}

// ---------- the workspace ----------

/// The repositories known in the projects of the active workspace, `owner/name`.
pub fn repositories(w: &WorkbenchState) -> Vec<String> {
    let workspace = w.active();
    let mut names: Vec<String> = Vec::new();
    for project in w.projects.iter() {
        if project.workspace != workspace.id { continue; }
        let all = project.repositories.iter().filter_map(|r| r.github.as_deref()).chain(project.board_repository.as_deref());
        for name in all {
            if repo_matches(&workspace, name) && !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                names.push(name.to_string());
            }
        }
    }
    names.sort_by_key(|n| n.to_lowercase());
    names
}

fn repo_matches(workspace: &Workspace, name: &str) -> bool {
    Repo::new(name).is_ok_and(|repo| {
        workspace.kind != WorkspaceKind::Owner
            || workspace.login.as_ref().is_some_and(|owner| repo.owner().eq_ignore_ascii_case(owner))
    })
}

/// The place and the account of a workspace. `None`: Personal, or no repository chosen yet.
pub fn place_of(workspace: &Workspace, repository: &str) -> Option<(Place, String)> {
    let account = workspace.account.clone()?;
    match workspace.kind {
        WorkspaceKind::Personal => None,
        WorkspaceKind::Organization => Some((Place::Organization(workspace.login.clone()?), account)),
        WorkspaceKind::Owner => repo_matches(workspace, repository).then(|| (Place::Repository(repository.to_string()), account)),
    }
}

/// [`place_of`] for the workspace that is shown.
pub fn place(w: &WorkbenchState) -> Option<(Place, String)> {
    let target = place_of(&w.active(), &w.people.repository)?;
    if let Place::Repository(name) = &target.0
        && !repositories(w).iter().any(|repo| repo.eq_ignore_ascii_case(name)) {
        return None;
    }
    Some(target)
}

// ---------- the form ----------

/// The login or e-mail address a person typed.
pub fn parse_who(text: &str, place: &Place) -> Result<Who, String> {
    let text = text.trim();
    let text = text.strip_prefix('@').filter(|rest| !rest.contains('@')).unwrap_or(text);
    if text.is_empty() {
        return Err(if place.is_organization() { "Write a GitHub login or an e-mail address." } else { "Write a GitHub login." }.into());
    }
    if text.contains('@') {
        if !place.is_organization() {
            return Err("A repository invitation needs a GitHub login, not an e-mail address.".into());
        }
        return Email::new(text).map(|e| Who::Email(e.as_str().to_string())).map_err(|_| "That is not an e-mail address.".into());
    }
    Login::new(text).map(|l| Who::Login(l.as_str().to_string())).map_err(|_| "That is not a GitHub login.".into())
}

pub const PERMISSIONS: [(Permission, &str, &str); 3] = [(Permission::Read, "read", "Read"), (Permission::Triage, "triage", "Triage"), (Permission::Write, "write", "Write")];

pub fn permission_named(name: &str) -> Option<Permission> {
    PERMISSIONS.iter().find(|(_, id, _)| name.eq_ignore_ascii_case(id)).map(|(p, ..)| *p)
}

pub fn permission_text(permission: Permission) -> &'static str {
    PERMISSIONS.iter().find(|(p, ..)| *p == permission).map_or("Read", |(.., text)| text)
}

// ---------- texts ----------

fn names(list: &[&str], more: bool) -> String {
    let shown: Vec<&str> = list.iter().take(NAMES_MAX).copied().collect();
    match (list.len() - shown.len(), more) {
        (0, false) => shown.join(", "),
        (0, true) => format!("{} and more", shown.join(", ")),
        (n, _) => format!("{} and {n} more", shown.join(", ")),
    }
}

/// Why there is no form, for someone who may not invite: who can.
pub fn only_text(people: &People) -> Option<String> {
    if people.may_invite {
        return None;
    }
    let managers: Vec<&str> = people.people.iter().flat_map(|r| r.rows.iter()).filter(|p| p.manages).map(|p| p.login.as_str()).collect();
    let more = people.people.as_ref().is_ok_and(|r| r.more);
    let (who, label) = match &people.place {
        Place::Organization(org) => (format!("Only owners of {org} can invite."), "Owners"),
        Place::Repository(full) => (format!("Only people with admin access to {full} can invite."), "Admin access"),
    };
    Some(if managers.is_empty() { who } else { format!("{who} {label}: {}.", names(&managers, more)) })
}

/// The honest line when GitHub has more rows than were read.
pub fn more_text<T>(rows: &Rows<T>, what: &str) -> Option<String> {
    rows.more.then(|| format!("More {what} exist than the {} read here.", rows.rows.len()))
}

/// What stands in the place of the pending invitations when they were not asked for.
pub fn pending_text(place: &Place) -> &'static str {
    if place.is_organization() { "Pending invitations are shown to owners only." } else { "Pending invitations are shown to people with admin access only." }
}

/// "dave · Member · invited by alice · 2026-01-01T00:00:00Z"
pub fn pending_line(pending: &Pending) -> String {
    let mut parts = vec![pending.role.clone()];
    if !pending.inviter.is_empty() {
        parts.push(format!("invited by {}", pending.inviter));
    }
    if !pending.date.is_empty() {
        parts.push(pending.date.clone());
    }
    if pending.expired {
        parts.push("expired".into());
    }
    parts.join(" · ")
}

pub fn seats_text(seats: &Seats) -> String {
    match seats {
        Seats::Free => "The Free plan has no paid seats.".into(),
        Seats::Paid { plan, used, seats } if used >= seats => {
            format!("All paid seats are in use: {used} of {seats} used on the {plan} plan. GitHub may refuse this invitation or need one more paid seat.")
        }
        Seats::Paid { plan, used, seats } => format!("This uses one paid seat: {used} of {seats} used on the {plan} plan."),
        Seats::Unknown => "The plan could not be read. An invitation can use a paid seat.".into(),
    }
}

/// The plan of an organization answer. Numbers that are not there are not guessed.
pub fn seats_from(organization: &Value) -> Seats {
    let plan = &organization["plan"];
    let Some(name) = plan["name"].as_str().map(word).filter(|n| !n.is_empty()) else { return Seats::Unknown };
    if name.eq_ignore_ascii_case("free") {
        return Seats::Free;
    }
    match (plan["filled_seats"].as_u64(), plan["seats"].as_u64()) {
        (Some(used), Some(seats)) if seats > 0 => {
            let mut chars = name.chars();
            let plan = chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default();
            Seats::Paid { plan, used, seats }
        }
        _ => Seats::Unknown,
    }
}

/// The rows of the confirm panel: everything the invitation is.
pub fn confirm_rows(ready: &Ready) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    match &ready.place {
        Place::Organization(org) => {
            rows.push(("Organization", org.clone()));
            rows.push(("Invited", ready.who.text().to_string()));
            rows.push(("Role", "Member".to_string()));
            rows.push(("Team", ready.team.as_ref().map_or("no team".to_string(), |t| t.name.clone())));
        }
        Place::Repository(full) => {
            rows.push(("Repository", full.clone()));
            rows.push(("Invited", ready.who.text().to_string()));
            rows.push(("Permission", permission_text(ready.permission).to_string()));
            rows.push(("Visibility", visibility_text(ready.public).to_string()));
        }
    }
    rows.push(("Sent by", ready.account.clone()));
    rows
}

/// What else a person should know before they confirm.
pub fn confirm_notes(ready: &Ready) -> Vec<String> {
    let mut notes = Vec::new();
    match &ready.place {
        Place::Organization(_) => {
            notes.push(seats_text(&ready.seats));
            if matches!(ready.who, Who::Email(_)) {
                notes.push("An e-mail address cannot be compared with the members here. GitHub decides when the person is already one.".into());
            }
        }
        Place::Repository(_) => match ready.org_owned {
            Some(false) => notes.push("In a repository of a personal account GitHub may give write access, whatever permission is chosen here.".into()),
            _ => notes.push("In an organization's repository GitHub may add an existing member directly, without an invitation.".into()),
        },
    }
    notes
}

/// Whether the seats line is a warning: the invitation costs money, or can.
pub fn seats_warn(ready: &Ready) -> bool {
    ready.place.is_organization() && ready.seats != Seats::Free
}

pub fn cancel_text(dialog: &CancelDialog) -> String {
    format!("Cancel the invitation of {} to {}, as {}? Only this invitation is removed. Nobody who already joined is changed.", dialog.pending.who.text(), dialog.place.name(), dialog.account)
}

/// What went wrong with a call about invitations. In an organization a refusal of an owner is
/// the missing scope: for certain when GitHub's headers say so, else as the usual reason.
pub fn invitation_note(place: &Place, account: &str, error: &GhError) -> Note {
    let next = format!("Make {account} the active account in gh, run this command in a terminal, then try again.");
    match error {
        GhError::MissingScope => Note { text: format!("The gh login of {account} does not have the admin:org scope, which GitHub needs for organization invitations. {next}"), error: true, scope: true },
        GhError::NoAccess if place.is_organization() => {
            Note { text: format!("GitHub refused this for {account}. Usually the gh login does not have the admin:org scope, which GitHub needs for organization invitations. {next}"), error: true, scope: true }
        }
        other => Note::error(error_text(other)),
    }
}

// ---------- reading answers (pure) ----------

fn word(text: &str) -> String {
    bounded_to(text, WORD_MAX)
}

fn text_at(value: &Value, pointer: &str) -> String {
    value.pointer(pointer).and_then(Value::as_str).map(word).unwrap_or_default()
}

fn member(value: &Value, role: OrganizationRole) -> Option<Person> {
    let login = text_at(value, "/login");
    (!login.is_empty()).then(|| Person { login, role: org_role_text(role).into(), manages: role == OrganizationRole::Owner })
}

fn collaborator(value: &Value) -> Option<Person> {
    let login = text_at(value, "/login");
    let role = RepositoryRole::from_repository(value);
    // A custom role keeps the name GitHub gives it.
    let named = text_at(value, "/role_name");
    let text = if named.is_empty() || RepositoryRole::from_name(&named).is_some() { role_text(role).to_string() } else { named };
    let admin = role == RepositoryRole::Admin || value.pointer("/permissions/admin").and_then(Value::as_bool) == Some(true);
    (!login.is_empty()).then_some(Person { login, role: text, manages: admin })
}

fn org_invitation_role(role: &str) -> String {
    match role {
        "direct_member" => "Member".into(),
        "admin" => "Owner".into(),
        "billing_manager" => "Billing manager".into(),
        other => word(other),
    }
}

/// An invitation of an organization, or of a repository.
fn pending(value: &Value, organization: bool) -> Option<Pending> {
    let id = value["id"].as_u64().filter(|id| *id > 0)?;
    let login = if organization { text_at(value, "/login") } else { text_at(value, "/invitee/login") };
    let who = match (login.is_empty(), text_at(value, "/email")) {
        (false, _) => Who::Login(login),
        (true, email) => Who::Email(if email.is_empty() { "an e-mail address".into() } else { email }),
    };
    let said = if organization { org_invitation_role(value["role"].as_str().unwrap_or("")) } else { text_at(value, "/permissions") };
    let role = match RepositoryRole::from_name(&said) {
        Some(role) if !organization => role_text(role).to_string(),
        _ => said,
    };
    Some(Pending { id, who, role, inviter: text_at(value, "/inviter/login"), date: text_at(value, "/created_at"), expired: value["expired"].as_bool().unwrap_or(false) })
}

fn team(value: &Value) -> Option<Team> {
    let name = text_at(value, "/name");
    Some(Team { id: value["id"].as_u64().filter(|id| *id > 0)?, name }).filter(|t| !t.name.is_empty())
}

// ---------- who may not be invited (pure) ----------

/// Why this person cannot be invited now, in words. `None` only when it was read that they
/// have no access and no invitation. `member`: what asking about the one person said, when the
/// list was longer than what was read.
pub fn refusal(people: &People, who: &Who, member: Option<bool>) -> Option<String> {
    let place = people.place.name();
    let name = who.text();
    let organization = people.place.is_organization();
    if let Who::Login(login) = who {
        if !organization && place.split('/').next().is_some_and(|owner| owner.eq_ignore_ascii_case(login)) {
            return Some(format!("{name} owns {place}."));
        }
        match &people.people {
            Err(error) => return Some(format!("The people of {place} could not be read, so it is not known whether {name} already has access. {}", error_text(error))),
            Ok(rows) => {
                if let Some(found) = rows.rows.iter().find(|p| p.login.eq_ignore_ascii_case(login)) {
                    return Some(if organization {
                        format!("{} is already in {place} ({}).", found.login, found.role)
                    } else {
                        format!("{} already has access to {place} ({}). An invitation would change that permission, so nothing is sent.", found.login, found.role)
                    });
                }
                match (rows.more, member) {
                    (true, Some(true)) => return Some(format!("{name} is already in {place}.")),
                    (true, None) => return Some(format!("{place} has more people than were read here, so it is not known whether {name} already has access. Nothing is sent.")),
                    _ => {}
                }
            }
        }
    }
    match &people.pending {
        None => Some(format!("The pending invitations of {place} were not read. Nothing is sent.")),
        Some(Err(error)) => Some(format!("The pending invitations of {place} could not be read. {}", error_text(error))),
        Some(Ok(rows)) => match rows.rows.iter().find(|p| p.who.is(who)) {
            Some(found) => Some(format!("{} already has an invitation to {place} ({}).", found.who.text(), pending_line(found))),
            None if rows.more => Some(format!("{place} has more pending invitations than were read here, so it is not known whether {name} was already invited. Nothing is sent.")),
            None => None,
        },
    }
}

// ---------- the calls (blocking; run on the workbench runtime) ----------

fn list<T>(g: &Gh, account: &str, path: &str, query: &[(&str, &str)], cancel: &Cancel, parse: impl Fn(&Value) -> Option<T>) -> Result<Rows<T>, GhError> {
    let mut all = query.to_vec();
    all.push(("per_page", "100"));
    let response = g.get(account, path, &all, cancel)?;
    // Only a list is a list: an answer that is not one never counts as "nobody".
    let rows = response.json.as_array().ok_or(GhError::Unreadable)?;
    Ok(Rows { rows: rows.iter().filter_map(parse).collect(), more: response.truncated })
}

/// A problem of one list is shown in its place; one that every call would share ends the read.
fn section<T>(result: Result<T, GhError>) -> Result<Result<T, GhError>, GhError> {
    match result {
        Err(error @ (GhError::NotInstalled | GhError::NotSignedIn | GhError::Expired | GhError::RateLimited { .. } | GhError::Unreachable | GhError::TimedOut | GhError::Cancelled)) => Err(error),
        other => Ok(other),
    }
}

/// Reads the people of a place as `account`: first what the account may do there.
pub fn read(program: &Path, place: &Place, account: &str, cancel: &Cancel) -> Result<People, GhError> {
    let g = gh(program);
    match place {
        Place::Organization(org) => read_organization(&g, org, account, cancel),
        Place::Repository(full) => read_repository(&g, full, account, cancel),
    }
}

fn read_organization(g: &Gh, org: &str, account: &str, cancel: &Cancel) -> Result<People, GhError> {
    let membership = g.get(account, &format!("user/memberships/orgs/{org}"), &[], cancel)?.json;
    let active = membership["state"].as_str() == Some("active");
    let role = membership["role"].as_str().map_or(OrganizationRole::Member, OrganizationRole::from_membership);
    let may_invite = active && role.can_invite();
    let path = format!("orgs/{org}/members");
    let by_role = |word: &str, role: OrganizationRole| section(list(g, account, &path, &[("role", word)], cancel, |v| member(v, role)));
    let people = match by_role("admin", OrganizationRole::Owner)? {
        Err(error) => Err(error),
        Ok(mut owners) => by_role("member", OrganizationRole::Member)?.map(|members| {
            owners.more |= members.more;
            owners.rows.extend(members.rows);
            owners
        }),
    };
    let (mut waiting, mut teams) = (None, Ok(Rows { rows: Vec::new(), more: false }));
    if may_invite {
        waiting = Some(section(list(g, account, &format!("orgs/{org}/invitations"), &[], cancel, |v| pending(v, true)))?);
        teams = section(list(g, account, &format!("orgs/{org}/teams"), &[], cancel, team))?;
    }
    Ok(People { place: Place::Organization(org.into()), account: account.into(), may_invite, people, pending: waiting, teams, public: None, org_owned: None })
}

fn read_repository(g: &Gh, full: &str, account: &str, cancel: &Cancel) -> Result<People, GhError> {
    Repo::new(full)?;
    let repository = g.get(account, &format!("repos/{full}"), &[], cancel)?.json;
    let may_invite = RepositoryRole::from_repository(&repository) == RepositoryRole::Admin;
    let org_owned = match repository.pointer("/owner/type").and_then(Value::as_str) {
        Some("Organization") => Some(true),
        Some("User") => Some(false),
        _ => None,
    };
    let people = section(list(g, account, &format!("repos/{full}/collaborators"), &[], cancel, collaborator))?;
    let waiting = match may_invite {
        true => Some(section(list(g, account, &format!("repos/{full}/invitations"), &[], cancel, |v| pending(v, false)))?),
        false => None,
    };
    Ok(People {
        place: Place::Repository(full.into()),
        account: account.into(),
        may_invite,
        people,
        pending: waiting,
        teams: Ok(Rows { rows: Vec::new(), more: false }),
        public: Some(visible_to_others(&repository)),
        org_owned,
    })
}

/// What was read for an invitation, and whether it can be confirmed.
pub struct Checked {
    pub people: People,
    pub verdict: Result<Ready, Note>,
}

/// Reads everything again and says whether the invitation can be confirmed. Read only.
pub fn check(program: &Path, wanted: &Wanted, cancel: &Cancel) -> Result<Checked, GhError> {
    let people = read(program, &wanted.place, &wanted.account, cancel)?;
    let verdict = judge(&gh(program), &people, wanted, cancel)?;
    Ok(Checked { people, verdict })
}

fn judge(g: &Gh, people: &People, wanted: &Wanted, cancel: &Cancel) -> Result<Result<Ready, Note>, GhError> {
    let account = wanted.account.as_str();
    if let Some(only) = only_text(people) {
        return Ok(Err(Note::error(only)));
    }
    if let Some(Err(error)) = &people.pending {
        return Ok(Err(invitation_note(&people.place, account, error)));
    }
    let (mut who, mut id, mut is_member) = (wanted.who.clone(), None, None);
    if let Who::Login(typed) = &wanted.who {
        let user = match g.get(account, &format!("users/{typed}"), &[], cancel) {
            Ok(response) => response.json,
            Err(GhError::NoAccess) => return Ok(Err(Note::error(format!("There is no GitHub account named {typed}.")))),
            Err(error) => return Err(error),
        };
        let login = user["login"].as_str().and_then(|l| Login::new(l).ok()).filter(|l| l.as_str().eq_ignore_ascii_case(typed)).ok_or(GhError::Unreadable)?;
        if user["type"].as_str().is_some_and(|kind| kind != "User") {
            return Ok(Err(Note::error(format!("{} is not a person's account.", login.as_str()))));
        }
        id = Some(user["id"].as_u64().filter(|id| *id > 0).ok_or(GhError::Unreadable)?);
        // A list longer than what was read: ask about this one person.
        if let (Place::Organization(org), true) = (&people.place, people.people.as_ref().is_ok_and(|r| r.more)) {
            is_member = match g.get(account, &format!("orgs/{org}/members/{}", login.as_str()), &[], cancel) {
                Ok(response) if response.status == 204 => Some(true),
                Ok(_) => return Err(GhError::Unreadable),
                Err(GhError::NoAccess) => Some(false),
                Err(error) => return Err(error),
            };
        }
        who = Who::Login(login.as_str().to_string());
    }
    if let Some(words) = refusal(people, &who, is_member) {
        return Ok(Err(Note::error(words)));
    }
    let (mut chosen, mut seats) = (None, Seats::Unknown);
    if let Place::Organization(org) = &people.place {
        if let Some(wanted) = wanted.team {
            chosen = people.teams.as_ref().ok().and_then(|t| t.rows.iter().find(|t| t.id == wanted)).cloned();
            if chosen.is_none() {
                return Ok(Err(Note::error("That team was not found. Choose Refresh, then choose the team again.")));
            }
        }
        seats = match g.get(account, &format!("orgs/{org}"), &[], cancel) {
            Ok(response) => seats_from(&response.json),
            Err(GhError::Cancelled) => return Err(GhError::Cancelled),
            // The panel says that the plan could not be read.
            Err(_) => Seats::Unknown,
        };
    }
    Ok(Ok(Ready {
        place: people.place.clone(),
        account: account.into(),
        who,
        id,
        team: chosen,
        permission: wanted.permission,
        seats,
        public: people.public,
        org_owned: people.org_owned,
    }))
}

/// How a write ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// GitHub sent the invitation.
    Invited,
    /// GitHub added the person at once, without an invitation.
    Added,
    Cancelled,
    /// Nothing was sent: the check right before it said why.
    Refused(Note),
    /// The account file changed. Do not reload under the previous identity.
    AccountChanged,
    /// Nothing was sent: Meeting focus started first, or a read before it failed.
    NotSent(GhError),
    /// GitHub answered and said no.
    Denied(GhError),
    /// No answer: it may have reached GitHub.
    Unknown(GhError),
}

fn failed(error: GhError) -> Outcome {
    if error.write_unknown() { Outcome::Unknown(error) } else { Outcome::Denied(error) }
}

/// Recheck the reviewed facts, including the ID behind a login and any seat warning.
fn reviewed(ready: &Ready, again: &Ready) -> Result<(), Note> {
    if ready.id != again.id {
        return Err(Note::error("The account behind this login changed. Nothing was sent."));
    }
    if ready != again {
        return Err(Note::error("The invitation details changed. Review them again before sending."));
    }
    Ok(())
}

/// Send once, as the reviewed account, after rechecking the current role and recipient.
pub fn invite(program: &Path, ready: &Ready, stop: &Cancel, current: impl Fn() -> bool) -> Outcome {
    if stop.is_cancelled() { return Outcome::NotSent(GhError::Cancelled); }
    if !current() { return Outcome::AccountChanged; }
    let request = match &ready.place {
        Place::Organization(org) => {
            let invitee = match (&ready.who, ready.id) {
                (Who::Login(_), Some(id)) => Invitee::Id(id),
                (Who::Email(email), _) => Invitee::Email(email.clone()),
                (Who::Login(_), None) => return Outcome::NotSent(GhError::Unreadable),
            };
            WriteRequest::InviteToOrganization { org: org.clone(), invitee, team: ready.team.as_ref().map(|t| t.id) }
        }
        Place::Repository(full) => {
            let Who::Login(login) = &ready.who else { return Outcome::NotSent(GhError::Unreadable) };
            WriteRequest::InviteToRepository { repo: full.clone(), login: login.clone(), permission: ready.permission }
        }
    };
    let wanted = Wanted {
        place: ready.place.clone(), account: ready.account.clone(), who: ready.who.clone(),
        team: ready.team.as_ref().map(|t| t.id), permission: ready.permission,
    };
    let checked = match check(program, &wanted, stop) {
        Ok(checked) => checked,
        Err(error) => return Outcome::NotSent(error),
    };
    if let Err(note) = checked.verdict.and_then(|again| reviewed(ready, &again)) {
        return Outcome::Refused(note);
    }
    if !current() { return Outcome::AccountChanged; }
    if stop.is_cancelled() {
        return Outcome::NotSent(GhError::Cancelled);
    }
    match gh(program).write(&ready.account, &request, &Cancel::new()) {
        Ok(response) if response.status == 204 && !ready.place.is_organization() => Outcome::Added,
        Ok(_) => Outcome::Invited,
        Err(error) => failed(error),
    }
}

fn still_pending(dialog: &CancelDialog, fresh: &People) -> Result<(), Note> {
    if fresh.place != dialog.place || fresh.account != dialog.account {
        return Err(Note::error("The GitHub account or destination changed. Refresh the invitation list."));
    }
    if let Some(why) = only_text(fresh) { return Err(Note::error(why)); }
    match &fresh.pending {
        Some(Err(error)) => return Err(invitation_note(&dialog.place, &dialog.account, error)),
        Some(Ok(rows)) => {
            let mut found = rows.rows.iter().filter(|row| row.id == dialog.pending.id);
            if found.next() == Some(&dialog.pending) && found.next().is_none() { return Ok(()); }
        }
        None => {}
    }
    Err(Note::error("The invitation changed or is no longer listed. Refresh and review the pending invitations."))
}

/// Cancel only the reviewed row and only after another read as the same account.
pub fn cancel_invitation(program: &Path, dialog: &CancelDialog, stop: &Cancel, current: impl Fn() -> bool) -> Outcome {
    if stop.is_cancelled() { return Outcome::NotSent(GhError::Cancelled); }
    if !current() { return Outcome::AccountChanged; }
    let fresh = match read(program, &dialog.place, &dialog.account, stop) {
        Ok(fresh) => fresh,
        Err(error) => return Outcome::NotSent(error),
    };
    if let Err(note) = still_pending(dialog, &fresh) { return Outcome::Refused(note); }
    let id = dialog.pending.id;
    let request = match &dialog.place {
        Place::Organization(org) => WriteRequest::CancelOrganizationInvitation { org: org.clone(), id },
        Place::Repository(repo) => WriteRequest::CancelRepositoryInvitation { repo: repo.clone(), id },
    };
    if !current() { return Outcome::AccountChanged; }
    if stop.is_cancelled() {
        return Outcome::NotSent(GhError::Cancelled);
    }
    match gh(program).write(&dialog.account, &request, &Cancel::new()) {
        Ok(_) => Outcome::Cancelled,
        Err(error) => failed(error),
    }
}

/// What a person reads after a write. `what` is "The invitation of dave to acme-tools".
pub fn outcome_note(what: &str, place: &Place, account: &str, who: &Who, outcome: &Outcome) -> Note {
    match outcome {
        Outcome::Invited => Note::info(format!("GitHub sent the invitation to {} for {}.", who.text(), place.name())),
        Outcome::Added => Note::info(format!("GitHub added {} to {} directly, without an invitation. If they were given access at the same moment, this permission replaced it.", who.text(), place.name())),
        Outcome::Cancelled => Note::info(format!("The invitation of {} to {} was cancelled.", who.text(), place.name())),
        Outcome::AccountChanged => Note::error(format!("{what} was not sent. The saved GitHub account changed or cannot be read. Reopen the app and review the account.")),
        Outcome::Refused(note) => Note { text: format!("{what} was not sent. {}", note.text), ..note.clone() },
        Outcome::NotSent(GhError::Cancelled) => Note::error(format!("{what} was not sent, because Meeting focus started first.")),
        Outcome::NotSent(error) => Note::error(format!("{what} was not sent. {}", error_text(error))),
        Outcome::Denied(error) => {
            let note = invitation_note(place, account, error);
            Note { text: format!("{what} did not happen. {}", note.text), ..note }
        }
        Outcome::Unknown(error) => Note::error(format!("{what} did not get an answer, so it may have reached GitHub. {} Look at the list before you decide what to do.", unanswered_text(error))),
    }
}

/// What a person reads after a cancelled invitation. One that GitHub does not find may be gone.
pub fn cancel_note(dialog: &CancelDialog, outcome: &Outcome) -> Note {
    let what = format!("Cancelling the invitation of {} to {}", dialog.pending.who.text(), dialog.place.name());
    let mut note = outcome_note(&what, &dialog.place, &dialog.account, &dialog.pending.who, outcome);
    if *outcome == Outcome::Denied(GhError::NoAccess) {
        note.text = format!("{what} did not happen. It may be gone already: somebody accepted or cancelled it. {}", invitation_note(&dialog.place, &dialog.account, &GhError::NoAccess).text);
    }
    note
}

/// What the read after an invitation without an answer says about it.
pub fn unknown_text(people: &People, who: &Who) -> String {
    let name = who.text();
    let member = matches!(who, Who::Login(login) if people.people.iter().flat_map(|r| r.rows.iter()).any(|p| p.login.eq_ignore_ascii_case(login)));
    match &people.pending {
        _ if member => format!("The list read after it shows that {name} has access."),
        Some(Ok(rows)) if rows.rows.iter().any(|p| p.who.is(who)) => format!("The list read after it shows an invitation of {name}."),
        Some(Ok(rows)) if !rows.more => format!("The list read after it shows no invitation of {name}."),
        _ => format!("The list read after it does not say whether {name} was invited."),
    }
}

/// The same after a cancelled invitation that got no answer.
pub fn unknown_cancel_text(people: &People, id: u64, who: &Who) -> String {
    match &people.pending {
        Some(Ok(rows)) if rows.rows.iter().any(|p| p.id == id) => format!("The list read after it still shows the invitation of {}.", who.text()),
        Some(Ok(rows)) if !rows.more => format!("The list read after it does not show the invitation of {} any more.", who.text()),
        _ => format!("The list read after it does not say whether the invitation of {} is still there.", who.text()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use serde_json::json;

    fn acme() -> Place {
        Place::Organization("acme-tools".into())
    }

    fn lib() -> Place {
        Place::Repository("octo/lib".into())
    }

    impl Ready {
        fn for_test(place: Place, who: Who, team: Option<Team>, permission: Permission, seats: Seats, public: Option<bool>, org_owned: Option<bool>) -> Self {
            let id = matches!(who, Who::Login(_)).then_some(104);
            Self { place, account: "alice".into(), who, id, team, permission, seats, public, org_owned }
        }
    }

    fn login(name: &str) -> Who {
        Who::Login(name.into())
    }

    fn person(login: &str, role: &str, manages: bool) -> Person {
        Person { login: login.into(), role: role.into(), manages }
    }

    fn rows<T>(rows: Vec<T>) -> Rows<T> {
        Rows { rows, more: false }
    }

    fn invitation(id: u64, who: Who) -> Pending {
        Pending { id, who, role: "Member".into(), inviter: "alice".into(), date: "2026-01-01T00:00:00Z".into(), expired: false }
    }

    fn people(place: Place, may_invite: bool) -> People {
        People {
            place,
            account: "alice".into(),
            may_invite,
            people: Ok(rows(vec![person("alice", "Owner", true), person("bob", "Owner", true), person("carol", "Member", false)])),
            pending: may_invite.then(|| Ok(rows(vec![invitation(7, login("Dave")), invitation(8, Who::Email("Eve@example.com".into()))]))),
            teams: Ok(rows(vec![Team { id: 3, name: "Platform".into() }])),
            public: None,
            org_owned: None,
        }
    }

    #[test]
    fn the_seats_line_says_what_the_plan_says_and_guesses_nothing() {
        let paid = |used: u64, seats: u64| seats_from(&json!({"plan": {"name": "team", "filled_seats": used, "seats": seats}}));
        assert_eq!(seats_text(&paid(7, 10)), "This uses one paid seat: 7 of 10 used on the Team plan.");
        let full = seats_text(&paid(10, 10));
        assert!(full.starts_with("All paid seats are in use: 10 of 10 used on the Team plan.") && full.contains("one more paid seat"), "{full}");
        assert!(seats_text(&paid(12, 10)).starts_with("All paid seats are in use: 12 of 10"));
        assert_eq!(seats_text(&seats_from(&json!({"plan": {"name": "free", "filled_seats": 3, "seats": 0}}))), "The Free plan has no paid seats.");
        let unreadable = "The plan could not be read. An invitation can use a paid seat.";
        for value in [json!({}), json!({"plan": null}), json!({"plan": {"name": "team"}}), json!({"plan": {"name": "team", "seats": 10}}), json!({"plan": {"name": "team", "filled_seats": "7", "seats": "10"}}), json!({"plan": {"name": "team", "filled_seats": 1, "seats": 0}}), json!({"plan": {"seats": 10, "filled_seats": 7}}), json!([]), json!(null)] {
            assert_eq!(seats_text(&seats_from(&value)), unreadable, "{value}");
        }
        // The name of a plan is GitHub's word, bounded and on one line.
        let odd = seats_from(&json!({"plan": {"name": format!("enterprise\n{}", "x".repeat(300)), "filled_seats": 1, "seats": 2}}));
        assert!(matches!(&odd, Seats::Paid { plan, .. } if plan.starts_with("Enterprise x") && plan.chars().count() <= WORD_MAX), "{odd:?}");
    }

    #[test]
    fn a_login_or_an_address_is_told_apart_and_checked() {
        assert_eq!(parse_who(" dave ", &acme()), Ok(login("dave")));
        assert_eq!(parse_who("@dave", &acme()), Ok(login("dave")));
        assert_eq!(parse_who("eve@example.com", &acme()), Ok(Who::Email("eve@example.com".into())));
        assert_eq!(parse_who("eve@example.com", &lib()).unwrap_err(), "A repository invitation needs a GitHub login, not an e-mail address.");
        for bad in ["", "  ", "@", "a b", "../x", "a/b", "dave;x", "-x", "@a@b", "eve@", "eve@x", "a@b.co,c@d.co", "dave\nx", "d\u{e4}ve", "users?x=1", "--input"] {
            assert!(parse_who(bad, &acme()).is_err(), "{bad:?}");
        }
        assert_eq!(permission_named("Triage"), Some(Permission::Triage));
        for bad in ["admin", "maintain", "pull", "push", "", "owner"] {
            assert_eq!(permission_named(bad), None, "{bad}");
        }
        assert_eq!(PERMISSIONS.map(|(p, ..)| permission_text(p)), ["Read", "Triage", "Write"]);
    }

    #[test]
    fn only_those_who_may_invite_get_a_form_and_the_others_see_who_can() {
        assert_eq!(only_text(&people(acme(), true)), None);
        assert_eq!(only_text(&people(acme(), false)).unwrap(), "Only owners of acme-tools can invite. Owners: alice, bob.");
        assert_eq!(only_text(&people(lib(), false)).unwrap(), "Only people with admin access to octo/lib can invite. Admin access: alice, bob.");
        // The list was refused: who can is not known, and the reason is shown in its place.
        let mut refused = people(acme(), false);
        refused.people = Err(GhError::NoAccess);
        assert_eq!(only_text(&refused).unwrap(), "Only owners of acme-tools can invite.");
        let mut many = people(acme(), false);
        many.people = Ok(Rows { rows: (0..30).map(|n| person(&format!("o{n}"), "Owner", true)).collect(), more: true });
        assert!(only_text(&many).unwrap().ends_with("o19 and 10 more."));
        let mut cut = people(acme(), false);
        cut.people = Ok(Rows { rows: vec![person("alice", "Owner", true)], more: true });
        assert!(only_text(&cut).unwrap().ends_with("Owners: alice and more."));
        assert_eq!(more_text(&Rows { rows: vec![1, 2, 3], more: true }, "members").unwrap(), "More members exist than the 3 read here.");
        assert_eq!(more_text(&rows(vec![1]), "members"), None);
    }

    #[test]
    fn someone_with_access_or_an_invitation_is_refused_in_words() {
        let org = people(acme(), true);
        assert_eq!(refusal(&org, &login("CAROL"), None).unwrap(), "carol is already in acme-tools (Member).");
        assert!(refusal(&org, &login("dave"), None).unwrap().starts_with("Dave already has an invitation to acme-tools (Member · invited by alice · 2026-01-01T00:00:00Z)."));
        assert!(refusal(&org, &Who::Email("eve@EXAMPLE.com".into()), None).unwrap().contains("already has an invitation"));
        assert_eq!(refusal(&org, &login("frank"), None), None);
        assert_eq!(refusal(&org, &Who::Email("new@example.com".into()), None), None);
        // A repository: the permission would change, so the words say that.
        let repo = people(lib(), true);
        let words = refusal(&repo, &login("Carol"), None).unwrap();
        assert!(words.contains("carol already has access to octo/lib (Member)") && words.contains("would change that permission"), "{words}");
        assert_eq!(refusal(&repo, &login("OCTO"), None).unwrap(), "OCTO owns octo/lib.");
        assert_eq!(refusal(&repo, &login("frank"), None), None);
    }

    #[test]
    fn what_cannot_be_ruled_out_is_refused() {
        for place in [acme(), lib()] {
            let mut unread = people(place.clone(), true);
            unread.people = Err(GhError::NoAccess);
            assert!(refusal(&unread, &login("frank"), None).unwrap().contains("could not be read"));
            let mut waiting = people(place.clone(), true);
            waiting.pending = Some(Err(GhError::Unreadable));
            assert!(refusal(&waiting, &login("frank"), None).unwrap().contains("could not be read"));
            waiting.pending = None;
            assert!(refusal(&waiting, &login("frank"), None).unwrap().contains("were not read"));
            waiting.pending = Some(Ok(Rows { rows: vec![], more: true }));
            assert!(refusal(&waiting, &login("frank"), None).unwrap().contains("more pending invitations than were read"));
            let mut long = people(place.clone(), true);
            long.people = Ok(Rows { rows: vec![person("alice", "Owner", true)], more: true });
            assert!(refusal(&long, &login("frank"), None).unwrap().contains("more people than were read"));
            // Asking about the one person settles it.
            assert!(refusal(&long, &login("frank"), Some(true)).unwrap().contains("already in"));
            assert_eq!(refusal(&long, &login("frank"), Some(false)), None);
        }
    }

    #[test]
    fn the_confirm_panel_names_everything() {
        let team = Team { id: 3, name: "Platform".into() };
        let ready = Ready::for_test(acme(), login("dave"), Some(team), Permission::Read, Seats::Paid { plan: "Team".into(), used: 7, seats: 10 }, None, None);
        assert_eq!(confirm_rows(&ready), [("Organization", "acme-tools".into()), ("Invited", "dave".into()), ("Role", "Member".into()), ("Team", "Platform".into()), ("Sent by", "alice".into())]);
        assert_eq!(confirm_notes(&ready), ["This uses one paid seat: 7 of 10 used on the Team plan."]);
        assert!(seats_warn(&ready), "a paid seat costs money");
        let mail = Ready::for_test(acme(), Who::Email("eve@example.com".into()), None, Permission::Read, Seats::Free, None, None);
        assert_eq!((confirm_rows(&mail)[1].1.as_str(), confirm_rows(&mail)[3].1.as_str()), ("eve@example.com", "no team"));
        assert!(!seats_warn(&mail));
        assert!(confirm_notes(&mail)[0] == "The Free plan has no paid seats." && confirm_notes(&mail)[1].contains("cannot be compared"));
        let unknown = Ready::for_test(acme(), login("dave"), None, Permission::Read, Seats::Unknown, None, None);
        assert!(seats_warn(&unknown) && confirm_notes(&unknown)[0].starts_with("The plan could not be read."));
        let repo = Ready::for_test(lib(), login("dave"), None, Permission::Triage, Seats::Unknown, Some(false), Some(true));
        assert_eq!(confirm_rows(&repo), [("Repository", "octo/lib".into()), ("Invited", "dave".into()), ("Permission", "Triage".into()), ("Visibility", "Private".into()), ("Sent by", "alice".into())]);
        assert!(confirm_notes(&repo)[0].contains("may add an existing member directly, without an invitation"));
        assert!(confirm_notes(&Ready::for_test(lib(), login("dave"), None, Permission::Triage, Seats::Unknown, Some(true), Some(false)))[0].contains("personal account"));
        assert!(confirm_notes(&Ready::for_test(lib(), login("dave"), None, Permission::Triage, Seats::Unknown, None, None))[0].contains("may add an existing member directly"));
        let cancel = CancelDialog { workspace: "w".into(), place: acme(), account: "alice".into(), pending: invitation(7, login("dave")) };
        assert!(cancel_text(&cancel).starts_with("Cancel the invitation of dave to acme-tools, as alice?"));
        let gone = cancel_note(&cancel, &Outcome::Denied(GhError::NoAccess));
        assert!(gone.text.contains("did not happen. It may be gone already") && gone.scope && gone.error);
        assert_eq!(cancel_note(&cancel, &Outcome::Cancelled).text, "The invitation of dave to acme-tools was cancelled.");
    }

    #[test]
    fn a_missing_scope_shows_the_command_and_the_app_never_builds_it() {
        let certain = invitation_note(&acme(), "alice", &GhError::MissingScope);
        assert!(certain.scope && certain.error && certain.text.contains("does not have the admin:org scope") && certain.text.contains("alice"));
        let usual = invitation_note(&acme(), "alice", &GhError::NoAccess);
        assert!(usual.scope && usual.text.contains("Usually"));
        // A repository needs no such scope; a restriction has its own words.
        assert!(!invitation_note(&lib(), "alice", &GhError::NoAccess).scope);
        assert!(!invitation_note(&acme(), "alice", &GhError::Restricted { message: "SSO".into() }).scope);
        assert!(!invitation_note(&acme(), "alice", &GhError::Refused { message: "gh auth refresh -s delete_repo".into() }).scope);
        assert_eq!(SCOPE_COMMAND, "gh auth refresh -h github.com -s admin:org");
    }

    #[test]
    fn a_write_without_an_answer_says_so_and_the_next_read_says_what_it_shows() {
        let what = "The invitation of dave to acme-tools";
        for error in [GhError::Unreachable, GhError::TimedOut, GhError::Unreadable] {
            assert_eq!(failed(error.clone()), Outcome::Unknown(error.clone()));
            let note = outcome_note(what, &acme(), "alice", &login("dave"), &Outcome::Unknown(error));
            assert!(note.error && note.text.contains("may have reached GitHub"));
            assert!(!note.text.contains("Try again"), "{}", note.text);
        }
        for error in [GhError::NoAccess, GhError::MissingScope, GhError::RateLimited { seconds: 5 }, GhError::Refused { message: "no".into() }, GhError::Expired] {
            assert_eq!(failed(error.clone()), Outcome::Denied(error.clone()));
            let note = outcome_note(what, &acme(), "alice", &login("dave"), &Outcome::Denied(error));
            assert!(note.error && note.text.contains("did not happen") && !note.text.contains("may have reached"), "{}", note.text);
        }
        let stopped = outcome_note(what, &acme(), "alice", &login("dave"), &Outcome::NotSent(GhError::Cancelled));
        assert!(stopped.text.contains("was not sent, because Meeting focus started first"));
        assert!(outcome_note(what, &acme(), "alice", &login("dave"), &Outcome::Added).text.contains("directly, without an invitation"));
        // Access that came between the last read and the write was replaced: that is said.
        assert!(outcome_note(what, &acme(), "alice", &login("dave"), &Outcome::Added).text.contains("this permission replaced it"));
        let read = people(acme(), true);
        assert!(unknown_text(&read, &login("dave")).contains("shows an invitation of dave"));
        assert!(unknown_text(&read, &login("carol")).contains("carol has access"));
        assert!(unknown_text(&read, &login("frank")).contains("shows no invitation of frank"));
        let mut blind = people(acme(), true);
        blind.pending = Some(Err(GhError::NoAccess));
        assert!(unknown_text(&blind, &login("frank")).contains("does not say"));
        assert!(unknown_cancel_text(&read, 7, &login("dave")).contains("still shows"));
        assert!(unknown_cancel_text(&read, 99, &login("dave")).contains("any more"));
    }

    #[test]
    fn what_github_says_is_bounded_plain_text() {
        let odd = json!({"login": format!("da\nve{}", "x".repeat(200)), "role_name": "our-custom-role", "permissions": {"admin": false, "push": true}});
        let read = collaborator(&odd).unwrap();
        assert!(read.login.starts_with("da ve") && read.login.chars().count() <= WORD_MAX && !read.login.contains('\n'));
        assert_eq!((read.role.as_str(), read.manages), ("our-custom-role", false));
        assert_eq!(collaborator(&json!({"login": "a", "role_name": "admin"})).unwrap(), person("a", "Admin", true));
        assert_eq!(collaborator(&json!({"login": "a", "role_name": "write"})).unwrap(), person("a", "Write", false));
        assert_eq!(collaborator(&json!({"role_name": "write"})), None);
        let org = pending(&json!({"id": 5, "login": null, "email": "a@b.co", "role": "direct_member", "inviter": {"login": "alice"}, "created_at": "2026-01-01T00:00:00Z"}), true).unwrap();
        assert_eq!((org.who.clone(), org.role.as_str(), org.inviter.as_str()), (Who::Email("a@b.co".into()), "Member", "alice"));
        assert_eq!(pending(&json!({"id": 5, "login": "x", "role": "admin"}), true).unwrap().role, "Owner");
        let repo = pending(&json!({"id": 6, "invitee": {"login": "dave"}, "inviter": {"login": "alice"}, "permissions": "write", "expired": true}), false).unwrap();
        assert_eq!((repo.who.clone(), repo.role.as_str(), repo.expired), (login("dave"), "Write", true));
        assert_eq!(pending_line(&repo), "Write · invited by alice · expired");
        for bad in [json!({"login": "x"}), json!({"id": 0, "login": "x"}), json!({"id": "7", "login": "x"}), json!({"id": -1, "login": "x"})] {
            assert_eq!(pending(&bad, true), None, "{bad}");
        }
        assert_eq!(team(&json!({"id": 3, "name": "Platform"})), Some(Team { id: 3, name: "Platform".into() }));
        assert_eq!(team(&json!({"id": 0, "name": "x"})), None);
    }

    #[test]
    fn confirmation_is_bound_to_the_reviewed_seats_team_visibility_and_recipient() {
        let team = Team { id: 3, name: "Platform".into() };
        let ready = Ready::for_test(acme(), login("dave"), Some(team), Permission::Read, Seats::Free, None, None);
        assert!(reviewed(&ready, &ready).is_ok());
        for changed in [
            Ready { account: "bob".into(), ..ready.clone() },
            Ready { id: Some(201), ..ready.clone() },
            Ready { team: Some(Team { id: 3, name: "Design".into() }), ..ready.clone() },
            Ready { seats: Seats::Paid { plan: "Team".into(), used: 8, seats: 10 }, ..ready.clone() },
        ] {
            assert!(reviewed(&ready, &changed).is_err());
        }
        let repo = Ready::for_test(lib(), login("dave"), None, Permission::Read, Seats::Unknown, Some(false), Some(false));
        assert!(reviewed(&repo, &Ready { public: Some(true), ..repo.clone() }).is_err());
        assert!(reviewed(&repo, &Ready { org_owned: Some(true), ..repo.clone() }).is_err());
        assert!(reviewed(&repo, &Ready { permission: Permission::Write, ..repo.clone() }).is_err());
    }

    #[test]
    fn cancellation_needs_fresh_access_and_one_unchanged_row_for_the_same_account() {
        let dialog = CancelDialog { workspace: "w".into(), place: acme(), account: "alice".into(), pending: invitation(7, login("Dave")) };
        let fresh = people(acme(), true);
        assert!(still_pending(&dialog, &fresh).is_ok());
        assert!(still_pending(&dialog, &people(acme(), false)).is_err());
        assert!(still_pending(&dialog, &people(lib(), true)).is_err());
        assert!(still_pending(&dialog, &People { account: "bob".into(), ..fresh.clone() }).is_err());
        for pending in [
            None, Some(Err(GhError::NoAccess)), Some(Ok(rows(vec![]))),
            Some(Ok(rows(vec![invitation(7, login("Alice"))]))),
            Some(Ok(rows(vec![dialog.pending.clone(), dialog.pending.clone()]))),
        ] {
            assert!(still_pending(&dialog, &People { pending, ..fresh.clone() }).is_err());
        }
        let absent = Path::new("Z:\\no\\such\\gh.exe");
        assert_eq!(cancel_invitation(absent, &dialog, &Cancel::new(), || false), Outcome::AccountChanged);
        let mail = Ready::for_test(acme(), Who::Email("a@b.co".into()), None, Permission::Read, Seats::Free, None, None);
        assert_eq!(invite(absent, &mail, &Cancel::new(), || false), Outcome::AccountChanged);
    }

    #[test]
    fn a_panel_of_the_stills_cannot_be_sent() {
        let ready = ready_for_shot("acme-tools", "alice", "dave", Team { id: 3, name: "Platform".into() }, Seats::Unknown);
        assert_eq!(invite(Path::new("Z:\\no\\such\\gh.exe"), &ready, &Cancel::new(), || true), Outcome::NotSent(GhError::Unreadable));
        // Stopped before the write: nothing starts (the program does not exist, so it would fail).
        let stop = Cancel::new();
        stop.cancel();
        let mail = Ready::for_test(acme(), Who::Email("a@b.co".into()), None, Permission::Read, Seats::Free, None, None);
        assert_eq!(invite(Path::new("Z:\\no\\such\\gh.exe"), &mail, &stop, || true), Outcome::NotSent(GhError::Cancelled));
        let cancel = CancelDialog { workspace: "w".into(), place: lib(), account: "alice".into(), pending: invitation(7, login("dave")) };
        assert_eq!(cancel_invitation(Path::new("Z:\\no\\such\\gh.exe"), &cancel, &stop, || true), Outcome::NotSent(GhError::Cancelled));
        assert_eq!(cancel_invitation(Path::new("Z:\\no\\such\\gh.exe"), &cancel, &Cancel::new(), || true), Outcome::NotSent(GhError::NotInstalled));
    }

    #[test]
    fn the_place_of_a_workspace() {
        let acme = Workspace::new(WorkspaceKind::Organization, "acme-tools", "alice", "acme-tools");
        assert_eq!(place_of(&acme, ""), Some((self::acme(), "alice".into())));
        let octo = Workspace::new(WorkspaceKind::Owner, "octo", "bob", "octo");
        assert_eq!(place_of(&octo, ""), None);
        assert_eq!(place_of(&octo, "octo/../x"), None);
        assert_eq!(place_of(&octo, "other/lib"), None);
        assert_eq!(place_of(&octo, "octo/lib"), Some((lib(), "bob".into())));
        assert_eq!(place_of(&Workspace::personal(), "octo/lib"), None);
    }

    #[test]
    fn no_new_text_has_an_em_dash_and_this_file_starts_nothing() {
        let source = include_str!("people.rs").replace('\r', "");
        let source = source.split("#[cfg(test)]\nmod tests").next().unwrap();
        assert!(!source.contains(['\u{2014}', '\u{2013}']));
        for banned in ["Command::new", "auth switch", "auth token", "memberships/{", "outside_collaborators", "\"admin:org\""] {
            assert!(!source.contains(banned), "{banned}");
        }
        assert_eq!(source.matches("gh auth refresh").count(), 1);
        assert_eq!(source.matches(".write(").count(), 2);
        // A write is only built after a check, from its result or from a row that was read.
        assert_eq!(source.matches("WriteRequest::").count(), 4);
    }
}
