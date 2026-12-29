//! Sharing tickets as GitHub issues: what leaves the PC, what is read back, and how the two
//! sides are merged. Pure functions; nothing here starts a process or touches the network.
//!
//! What an issue holds (see `docs/WORKBENCH.md`, "Shared boards"):
//! - title, a readable body and a hidden marker `<!-- commit-bird:v1 {json} -->` with the
//!   fields of the ticket (title, description, acceptance, questions, the `owner/name` of its
//!   repositories, the project name, the id of the ticket it was made from);
//! - the labels `commit-bird` and exactly one of `commit-bird: todo|in progress|review|done`;
//! - the owner of the ticket is the single assignee; Done also closes the issue.
//!
//! Never in an issue: the transcript, the notes, the meeting title, local paths, and the
//! excerpt unless the person asked for it. Text that goes out is neutralised so that it
//! cannot mention anyone, reference or close an issue, or close the marker's comment.
//! Everything read back comes from other people: it is parsed strictly, bounded, and used as
//! plain text only.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::projects::github_address;
use super::tickets::{
    DESCRIPTION_MAX, LINE_MAX, LINES_MAX, REPOSITORIES_MAX, RepoPurpose, Synced, TITLE_MAX, Ticket, TicketStatus, clamp_text,
};
use super::is_id;
use crate::text::{bounded_text, js_len};

/// The label every issue of ours has.
pub const BOARD_LABEL: &str = "commit-bird";
/// A zero-width joiner, inserted where GitHub would otherwise act on the text.
pub const ZWJ: char = '\u{200d}';
const MARKER_START: &str = "<!-- commit-bird:v1 ";
const MARKER_END: &str = " -->";
/// Largest marker (bytes).
pub const MARKER_MAX: usize = 56_000;
/// Most the body of an issue holds (bytes); GitHub's own limit is 65 536 characters.
pub const BODY_MAX: usize = 64_000;
/// GitHub's limit for a title.
pub const ISSUE_TITLE_MAX: usize = 256;

/// The label of a column.
pub fn status_label(status: TicketStatus) -> &'static str {
    match status {
        TicketStatus::Todo => "commit-bird: todo",
        TicketStatus::InProgress => "commit-bird: in progress",
        TicketStatus::Review => "commit-bird: review",
        TicketStatus::Done => "commit-bird: done",
    }
}

fn status_of_label(label: &str) -> Option<TicketStatus> {
    TicketStatus::ALL.into_iter().find(|status| status_label(*status) == label)
}

/// The labels with their colours, for creating the ones a board repository lacks.
pub fn labels_to_create() -> Vec<(&'static str, &'static str, &'static str)> {
    let mut all = vec![(BOARD_LABEL, "5319e7", "Ticket shared from Commit Bird")];
    all.extend(TicketStatus::ALL.map(|s| (status_label(s), "ededed", "Column of the ticket on the board")));
    all
}

/// The column of an issue from its state and labels: closed is Done; open with exactly one
/// status label other than done is that column; anything else is TODO.
pub fn status_from(state: &str, labels: &[String]) -> TicketStatus {
    if state == "closed" {
        return TicketStatus::Done;
    }
    let found: Vec<TicketStatus> = labels.iter().filter_map(|l| status_of_label(l)).collect();
    match found.as_slice() {
        [one] if *one != TicketStatus::Done => *one,
        _ => TicketStatus::Todo,
    }
}

/// The labels an issue should have for `status`: the ones it has that are not ours, the
/// marker label, and exactly one status label.
pub fn labels_after(current: &[String], status: TicketStatus) -> Vec<String> {
    let mut labels: Vec<String> = current.iter().filter(|l| status_of_label(l).is_none() && l.as_str() != BOARD_LABEL).cloned().collect();
    labels.push(BOARD_LABEL.into());
    labels.push(status_label(status).into());
    labels
}

/// Whether the issue is open for `status`: Done closes it, anything else opens it.
pub fn is_open_for(status: TicketStatus) -> bool {
    status != TicketStatus::Done
}

// ---------- neutralising ----------

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub(super) const CLOSING: [&str; 9] = ["close", "closes", "closed", "fix", "fixes", "fixed", "resolve", "resolves", "resolved"];

/// `text` made harmless for GitHub: `@name` cannot mention, `#123`, `GH-123` and
/// `owner/name#1` cannot reference an issue, and a closing keyword cannot close one (a
/// joiner is inserted after the `@`, the `#`, the first letter of the keyword). The text
/// reads the same to a person. `html` also turns `<` into `&lt;` so no comment or tag can
/// start (the marker cannot be forged).
pub fn neutralize(text: &str, html: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let prev_word = i > 0 && is_word_char(chars[i - 1]);
        if c == '@' || (c == '#' && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit())) {
            out.push(c);
            out.push(ZWJ);
        } else if c == '<' && html {
            out.push_str("&lt;");
        } else if is_word_char(c) && !prev_word {
            let end = (i..chars.len()).find(|&k| !is_word_char(chars[k])).unwrap_or(chars.len());
            let word: String = chars[i..end].iter().collect();
            let lower = word.to_lowercase();
            let github_ref = word == "GH" && chars.get(end) == Some(&'-') && chars.get(end + 1).is_some_and(|n| n.is_ascii_digit());
            if CLOSING.contains(&lower.as_str()) || github_ref {
                let mut letters = word.chars();
                out.extend(letters.next());
                out.push(ZWJ);
                out.extend(letters);
            } else {
                out.push_str(&word);
            }
            i = end;
            continue;
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// `text` without the joiners [`neutralize`] put in.
pub fn strip_joiners(text: &str) -> String {
    text.chars().filter(|c| *c != ZWJ).collect()
}

fn cut_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max { text.to_string() } else { format!("{}…", text.chars().take(max.saturating_sub(1)).collect::<String>()) }
}

fn cut_bytes(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max.saturating_sub(4);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

// ---------- the marker ----------

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkerRepository {
    repo: String,
    purpose: RepoPurpose,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Marker {
    v: u32,
    id: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    acceptance: Vec<String>,
    #[serde(default)]
    questions: Vec<String>,
    #[serde(default)]
    repositories: Vec<MarkerRepository>,
    #[serde(default)]
    project: String,
}

/// The JSON of the marker with the characters that matter to GitHub or to an HTML comment
/// written as `\u` escapes (still valid JSON, read back unchanged).
fn marker_json(marker: &Marker) -> Result<String, String> {
    let json = serde_json::to_string(marker).map_err(|e| e.to_string())?;
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        match c {
            '<' | '>' | '@' | '#' | '&' => out.push_str(&format!("\\u{:04x}", c as u32)),
            other => out.push(other),
        }
    }
    Ok(out)
}

/// What a person chose for one publication.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IssueOptions {
    /// The ticket's repositories that have a GitHub address, as `owner/name`.
    pub repositories: Vec<(String, RepoPurpose)>,
    pub project: String,
    pub include_excerpt: bool,
}

/// What goes into an issue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueContent {
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
}

impl IssueContent {
    /// The exact visible Markdown, including neutralization and any truncation.
    /// The synchronization marker is appended after the last newline.
    pub fn visible_body(&self) -> &str {
        match self.body.rsplit_once('\n') {
            Some((text, marker)) if marker.starts_with(MARKER_START) && marker.ends_with(MARKER_END) => text,
            _ => &self.body,
        }
    }
}

/// The issue for `ticket`. `Err` only when the ticket is too large to share.
pub fn to_issue(ticket: &Ticket, options: &IssueOptions) -> Result<IssueContent, String> {
    let repositories: Vec<MarkerRepository> = options
        .repositories
        .iter()
        .filter(|(repo, _)| github_address(&format!("https://github.com/{repo}")).as_deref() == Some(repo.as_str()))
        .take(REPOSITORIES_MAX)
        .map(|(repo, purpose)| MarkerRepository { repo: repo.clone(), purpose: *purpose })
        .collect();
    let marker = Marker {
        v: 1,
        id: ticket.id.clone(),
        title: ticket.title.clone(),
        description: ticket.description.clone(),
        acceptance: ticket.acceptance.clone(),
        questions: ticket.questions.clone(),
        repositories,
        project: clamp_text(&options.project, TITLE_MAX),
    };
    let json = marker_json(&marker)?;
    let comment = format!("{MARKER_START}{json}{MARKER_END}");
    if comment.len() > MARKER_MAX {
        return Err("This ticket is too large to share.".into());
    }
    let mut visible = String::new();
    let text = |s: &str| neutralize(s, true);
    if !ticket.description.trim().is_empty() {
        visible.push_str(&text(&ticket.description));
        visible.push_str("\n\n");
    }
    if !ticket.acceptance.is_empty() {
        visible.push_str("**Acceptance criteria**\n");
        for line in &ticket.acceptance {
            visible.push_str(&format!("- [ ] {}\n", text(line)));
        }
        visible.push('\n');
    }
    if !ticket.questions.is_empty() {
        visible.push_str("**Questions**\n");
        for line in &ticket.questions {
            visible.push_str(&format!("- {}\n", text(line)));
        }
        visible.push('\n');
    }
    if !marker.repositories.is_empty() {
        visible.push_str("**Repositories**\n");
        for repository in &marker.repositories {
            let purpose = if repository.purpose == RepoPurpose::Change { "change" } else { "reference" };
            visible.push_str(&format!("- `{}` ({purpose})\n", repository.repo));
        }
        visible.push('\n');
    }
    if !marker.project.is_empty() {
        visible.push_str(&format!("**Project:** {}\n\n", text(&marker.project)));
    }
    // Only to be read: the marker has no such field, and a name is nobody's login.
    if let Some(owner) = &ticket.suggested_owner {
        visible.push_str(&format!("**Suggested owner:** {}\n\n", text(owner)));
    }
    if options.include_excerpt && !ticket.excerpt.trim().is_empty() {
        visible.push_str("**Meeting excerpt**\n");
        for line in ticket.excerpt.lines() {
            visible.push_str(&format!("> {}\n", text(line)));
        }
        visible.push('\n');
    }
    visible.push_str("---\n_Shared from Commit Bird. Change this ticket in the app._\n");
    let room = BODY_MAX.saturating_sub(comment.len() + 2);
    let visible = cut_bytes(&visible, room);
    Ok(IssueContent {
        title: cut_chars(&neutralize(&clamp_text(&ticket.title, TITLE_MAX), false), ISSUE_TITLE_MAX),
        body: format!("{visible}\n{comment}"),
        labels: labels_after(&[], ticket.status),
    })
}

// ---------- reading ----------

/// What a valid issue of ours says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedIssue {
    pub number: u64,
    /// The id of the ticket the issue was made from, in the marker.
    pub uid: String,
    pub synced: Synced,
    /// The repositories named in the marker, as validated `owner/name`.
    pub repositories: Vec<(String, RepoPurpose)>,
    pub project: String,
    /// The single assignee, if any.
    pub owner: Option<String>,
    pub updated_at: String,
    pub open: bool,
    pub labels: Vec<String>,
}

fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn login_ok(login: &str) -> bool {
    super::workspaces::valid_login(login)
}

/// The marker of an issue body: exactly one, well formed, small, strictly parsed, with every
/// field inside the limits of a ticket. `None` for anything else.
fn parse_marker(body: &str) -> Option<Marker> {
    if body.matches("<!-- commit-bird:").count() != 1 {
        return None;
    }
    let start = body.find(MARKER_START)?;
    let rest = &body[start + MARKER_START.len()..];
    let end = rest.find(MARKER_END)?;
    if end + MARKER_START.len() + MARKER_END.len() > MARKER_MAX {
        return None;
    }
    let marker: Marker = serde_json::from_str(&rest[..end]).ok()?;
    let lines = |lines: &[String]| lines.len() <= LINES_MAX && lines.iter().all(|l| js_len(l) <= LINE_MAX);
    let ok = marker.v == 1
        && is_id(&marker.id)
        && bounded_text(Some(&marker.title), TITLE_MAX, "", false).is_ok()
        && js_len(&marker.description) <= DESCRIPTION_MAX
        && lines(&marker.acceptance)
        && lines(&marker.questions)
        && js_len(&marker.project) <= TITLE_MAX
        && marker.repositories.len() <= REPOSITORIES_MAX
        && marker.repositories.iter().all(|r| github_address(&format!("https://github.com/{}", r.repo)).as_deref() == Some(r.repo.as_str()));
    ok.then_some(marker)
}

/// An issue of the board as one of ours, or `None`: it needs the label `commit-bird`, no
/// pull request, a number, and a valid marker. The title is the issue's own (someone may have
/// renamed it); the rest comes from the marker. Text is plain text, bounded.
pub fn from_issue(issue: &Value) -> Option<ParsedIssue> {
    if issue.get("pull_request").is_some() {
        return None;
    }
    let number = issue.get("number")?.as_u64().filter(|n| *n > 0)?;
    let labels: Vec<String> = issue
        .get("labels")?
        .as_array()?
        .iter()
        .filter_map(|l| l.get("name").and_then(Value::as_str).or_else(|| l.as_str()))
        .filter(|l| l.len() <= 100)
        .map(str::to_string)
        .collect();
    if !labels.iter().any(|l| l == BOARD_LABEL) {
        return None;
    }
    let marker = parse_marker(text_of(issue, "body")?)?;
    let state = text_of(issue, "state").unwrap_or("open");
    let issue_title = text_of(issue, "title").unwrap_or("");
    // An unchanged title is the marker's; a renamed one is the issue's, without our joiners.
    let title = if issue_title == neutralize(&clamp_text(&marker.title, TITLE_MAX), false) || issue_title.is_empty() {
        marker.title.trim().to_string()
    } else {
        let renamed = clamp_text(&strip_joiners(issue_title), TITLE_MAX);
        if renamed.is_empty() { marker.title.trim().to_string() } else { renamed }
    };
    let owner = issue
        .get("assignees")
        .and_then(Value::as_array)
        .and_then(|list| list.first())
        .or_else(|| issue.get("assignee").filter(|a| !a.is_null()))
        .and_then(|a| a.get("login").and_then(Value::as_str))
        .filter(|l| login_ok(l))
        .map(str::to_string);
    let strict = |lines: &[String]| -> Vec<String> { lines.iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect() };
    Some(ParsedIssue {
        number,
        uid: marker.id,
        synced: Synced {
            title,
            description: marker.description.trim().to_string(),
            acceptance: strict(&marker.acceptance),
            questions: strict(&marker.questions),
            status: status_from(state, &labels),
        },
        repositories: marker.repositories.into_iter().map(|r| (r.repo, r.purpose)).collect(),
        project: marker.project,
        owner,
        updated_at: text_of(issue, "updated_at").unwrap_or("").chars().take(40).collect(),
        open: state != "closed",
        labels,
    })
}

// ---------- merging ----------

/// What a read of an issue means for a shared ticket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Merge {
    /// Nothing differs.
    InSync,
    /// Only GitHub changed: take its version (a new revision, the approval is lost).
    TakeRemote,
    /// Only this PC changed: offer "Save to GitHub".
    OfferSave,
    /// Both changed in different ways: the person decides, field by field.
    Conflict,
}

/// `local` is the ticket now, `base` the last state in step, `remote` what GitHub has now.
pub fn merge(local: &Synced, base: &Synced, remote: &Synced) -> Merge {
    let here = local != base;
    let there = remote != base;
    match (here, there) {
        (false, false) => Merge::InSync,
        (false, true) => Merge::TakeRemote,
        (true, false) => Merge::OfferSave,
        // Both made the same change: nothing to decide.
        (true, true) if local == remote => Merge::TakeRemote,
        (true, true) => Merge::Conflict,
    }
}

/// One field that differs between the two sides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldDiff {
    pub field: &'static str,
    pub mine: String,
    pub theirs: String,
}

fn lines_text(lines: &[String]) -> String {
    lines.join("\n")
}

/// The fields that differ, for the conflict panel.
pub fn field_diffs(mine: &Synced, theirs: &Synced) -> Vec<FieldDiff> {
    let mut diffs = Vec::new();
    let mut add = |field: &'static str, a: String, b: String| {
        if a != b {
            diffs.push(FieldDiff { field, mine: a, theirs: b });
        }
    };
    add("Title", mine.title.clone(), theirs.title.clone());
    add("Description", mine.description.clone(), theirs.description.clone());
    add("Acceptance criteria", lines_text(&mine.acceptance), lines_text(&theirs.acceptance));
    add("Questions", lines_text(&mine.questions), lines_text(&theirs.questions));
    add("Column", mine.status.label().to_string(), theirs.status.label().to_string());
    diffs
}


// ---------- issues this PC stopped sharing ----------

/// The file of the issues a person stopped sharing (or deleted the ticket of): they are not
/// read in again.
pub const IGNORED_FILE: &str = "ignored-issues.json";
/// At most this many are kept; the oldest go first.
pub const IGNORED_MAX: usize = 1_000;

/// `owner/name#number` in lower case, the key of an issue.
pub fn issue_key(repository: &str, number: u64) -> String {
    format!("{}#{number}", repository.to_ascii_lowercase())
}

/// Issues of the board that Refresh must not bring back as tickets. Kept in
/// `ignored-issues.json` as a list of keys.
#[derive(Clone, Debug)]
pub struct IgnoredIssues {
    dir: std::path::PathBuf,
    keys: Vec<String>,
}

impl IgnoredIssues {
    pub fn new(dir: impl Into<std::path::PathBuf>) -> Self {
        Self { dir: dir.into(), keys: Vec::new() }
    }

    pub fn file(&self) -> std::path::PathBuf {
        self.dir.join(IGNORED_FILE)
    }

    /// Reads the file; a missing or unreadable one is an empty list (an unreadable one is
    /// only replaced by the next `add`).
    pub fn load(&mut self) {
        self.keys = super::read_text_file(&self.file())
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|k| k.len() <= 160 && k.contains('#'))
            .collect();
    }

    pub fn contains(&self, repository: &str, number: u64) -> bool {
        self.keys.contains(&issue_key(repository, number))
    }

    pub fn add(&mut self, repository: &str, number: u64) -> Result<(), String> {
        let key = issue_key(repository, number);
        if self.keys.contains(&key) {
            return Ok(());
        }
        let mut keys = self.keys.clone();
        keys.push(key);
        if keys.len() > IGNORED_MAX {
            keys.remove(0);
        }
        crate::history::write_private_json(&self.file(), &keys)?;
        self.keys = keys;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::tickets::Approval;
    use serde_json::json;

    fn ticket() -> Ticket {
        Ticket {
            id: crate::workbench::new_id(),
            number: 7,
            title: "Fix the login".into(),
            description: "Users cannot sign in.".into(),
            acceptance: vec!["Sign in works".into()],
            questions: vec!["Which browsers?".into()],
            excerpt: "EXCERPT-MARKER said hello".into(),
            suggested_owner: None,
            status: TicketStatus::Todo,
            workspace: "personal".into(),
            project_id: None,
            repositories: vec![],
            meeting_id: Some(crate::workbench::new_id()),
            meeting_title: "MEETING-TITLE-MARKER".into(),
            created_at: 1,
            updated_at: 1,
            revision: 1,
            approval: Some(Approval { at: 1, revision: 1 }),
            remote: None,
        }
    }

    fn options() -> IssueOptions {
        IssueOptions { repositories: vec![("acme/api".into(), RepoPurpose::Change), ("acme/web".into(), RepoPurpose::Reference)], project: "Platform".into(), include_excerpt: false }
    }

    /// An issue as GitHub returns it for content we made.
    fn as_issue(content: &IssueContent, number: u64, state: &str, assignee: Option<&str>) -> Value {
        json!({
            "number": number, "title": content.title, "body": content.body, "state": state,
            "labels": content.labels.iter().map(|l| json!({"name": l})).collect::<Vec<_>>(),
            "assignees": assignee.map(|a| vec![json!({"login": a})]).unwrap_or_default(),
            "updated_at": "2026-01-01T00:00:05Z",
        })
    }

    #[test]
    fn mentions_references_and_closing_words_are_neutralised() {
        let bad = "Thanks @alice and @acme/devs, see #12 and acme/api#3 and GH-9. Fixes #4, closes acme/api#5, resolved https://github.com/a/b/issues/6. <!-- x -->";
        let safe = neutralize(bad, true);
        assert!(!safe.contains("@a") && !safe.contains("@acme"), "{safe}");
        for forbidden in ["#1", "#3", "#4", "#5", "GH-9", "Fixes", "closes", "resolved", "<!--"] {
            assert!(!safe.contains(forbidden), "{forbidden} in {safe}");
        }
        // Read by a person it is the same text.
        assert_eq!(strip_joiners(&safe).replace("&lt;", "<"), bad);
        // Ordinary words stay whole.
        assert_eq!(neutralize("prefix suffixes disclose email me@x.com 3 # 4 fix-ed", false), format!("prefix suffixes disclose email me@{ZWJ}x.com 3 # 4 f{ZWJ}ix-ed"));
        assert_eq!(neutralize("", true), "");
    }

    #[test]
    fn a_suggested_owner_is_only_to_be_read() {
        let mut t = ticket();
        t.suggested_owner = Some("Priya @acme/all <!-- x -->".into());
        let issue = to_issue(&t, &options()).unwrap();
        let (readable, marker) = issue.body.split_at(issue.body.find(MARKER_START).unwrap());
        assert_eq!(issue.visible_body(), readable.strip_suffix('\n').unwrap());
        assert!(readable.contains("**Suggested owner:** Priya ") && !readable.contains("@acme/all") && !readable.contains("<!--"), "{readable}");
        assert!(!marker.contains("Priya") && !marker.contains("wner"), "{marker}");
        // The marker is the same with and without it, so every version reads the issue.
        t.suggested_owner = None;
        let without = to_issue(&t, &options()).unwrap().body;
        assert_eq!(marker, &without[without.find(MARKER_START).unwrap()..]);
        assert!(!without.contains("uggested owner"));
    }

    #[test]
    fn nothing_private_leaves_and_the_excerpt_only_when_asked() {
        let t = ticket();
        let issue = to_issue(&t, &options()).unwrap();
        let all = format!("{} {} {:?}", issue.title, issue.body, issue.labels);
        let meeting_id = t.meeting_id.clone().unwrap();
        for secret in ["EXCERPT-MARKER", "MEETING-TITLE-MARKER", meeting_id.as_str(), "personal"] {
            assert!(!all.contains(secret), "{secret}");
        }
        assert!(issue.body.contains("acme/api") && issue.body.contains("Platform") && issue.body.contains(MARKER_START));
        let with = to_issue(&t, &IssueOptions { include_excerpt: true, ..options() }).unwrap();
        assert!(with.body.contains("EXCERPT-MARKER"));
        assert!(with.visible_body().contains("EXCERPT-MARKER"));
        assert!(!with.visible_body().contains(MARKER_START));
        assert!(!issue.visible_body().contains("EXCERPT-MARKER"));
        // The excerpt is never in the marker, so it is not read back either.
        let marker_part = &with.body[with.body.find(MARKER_START).unwrap()..];
        assert!(!marker_part.contains("EXCERPT-MARKER"));
        assert_eq!(issue.labels, ["commit-bird", "commit-bird: todo"]);
    }

    #[test]
    fn a_local_path_cannot_go_out_through_repositories() {
        let mut o = options();
        o.repositories.push(("C:\\Users\\me\\code".into(), RepoPurpose::Change));
        o.repositories.push(("../x/y".into(), RepoPurpose::Change));
        let issue = to_issue(&ticket(), &o).unwrap();
        assert!(!issue.body.contains("code") && !issue.body.contains("Users\\me") && !issue.body.contains("../"));
    }

    #[test]
    fn the_body_cannot_forge_or_close_the_marker() {
        let mut t = ticket();
        t.description = format!("{MARKER_START}{{\"v\":1}}{MARKER_END} --> <!-- commit-bird:v1 -->");
        t.title = "Title with --> and <!-- @bob".into();
        let issue = to_issue(&t, &options()).unwrap();
        assert_eq!(issue.body.matches("<!-- commit-bird:").count(), 1);
        let parsed = from_issue(&as_issue(&issue, 1, "open", None)).unwrap();
        assert_eq!(parsed.synced.description, t.description.trim());
        // The marker holds no raw @, #, < or > that GitHub could act on.
        let json = &issue.body[issue.body.find(MARKER_START).unwrap() + MARKER_START.len()..];
        let json = &json[..json.find(MARKER_END).unwrap()];
        assert!(!json.contains(['@', '#', '<', '>']));
    }

    #[test]
    fn a_ticket_round_trips_through_an_issue() {
        let mut t = ticket();
        t.title = "Dollar $ \"quotes\" ünï @alice #5".into();
        t.description = "Line one\n\nLine @two fixes #9".into();
        let issue = to_issue(&t, &options()).unwrap();
        let parsed = from_issue(&as_issue(&issue, 42, "open", Some("bob"))).unwrap();
        assert_eq!(parsed.number, 42);
        assert_eq!(parsed.uid, t.id);
        assert_eq!(parsed.synced, t.synced());
        assert_eq!(parsed.owner.as_deref(), Some("bob"));
        assert_eq!(parsed.repositories, [("acme/api".to_string(), RepoPurpose::Change), ("acme/web".to_string(), RepoPurpose::Reference)]);
        assert_eq!(parsed.project, "Platform");
    }

    #[test]
    fn a_renamed_issue_gives_its_new_title_as_plain_text() {
        let issue = to_issue(&ticket(), &options()).unwrap();
        let mut json = as_issue(&issue, 1, "open", None);
        json["title"] = json!("New \u{1b}[31m title");
        let parsed = from_issue(&json).unwrap();
        assert!(parsed.synced.title.starts_with("New "));
        assert!(parsed.synced.title.chars().count() <= TITLE_MAX);
        // The rest still comes from the marker.
        assert_eq!(parsed.synced.description, "Users cannot sign in.");
    }

    #[test]
    fn issues_that_are_not_ours_or_not_valid_are_ignored() {
        let content = to_issue(&ticket(), &options()).unwrap();
        let good = as_issue(&content, 1, "open", None);
        assert!(from_issue(&good).is_some());
        let mut no_label = good.clone();
        no_label["labels"] = json!([{"name": "bug"}]);
        assert!(from_issue(&no_label).is_none());
        let mut pr = good.clone();
        pr["pull_request"] = json!({});
        assert!(from_issue(&pr).is_none());
        let body = |text: String| {
            let mut v = good.clone();
            v["body"] = json!(text);
            from_issue(&v)
        };
        assert!(body("just text".into()).is_none());
        let marker = |json: &str| format!("x\n{MARKER_START}{json}{MARKER_END}");
        let id = ticket().id;
        let ok = format!("{{\"v\":1,\"id\":\"{id}\",\"title\":\"T\"}}");
        assert!(body(marker(&ok)).is_some());
        for bad in [
            format!("{{\"v\":2,\"id\":\"{id}\",\"title\":\"T\"}}"),
            "{\"v\":1,\"id\":\"not-a-uuid\",\"title\":\"T\"}".to_string(),
            format!("{{\"v\":1,\"id\":\"{id}\",\"title\":\"\"}}"),
            format!("{{\"v\":1,\"id\":\"{id}\",\"title\":\"T\",\"extra\":1}}"),
            format!("{{\"v\":1,\"id\":\"{id}\",\"title\":\"T\",\"repositories\":[{{\"repo\":\"../etc/passwd\",\"purpose\":\"change\"}}]}}"),
            format!("{{\"v\":1,\"id\":\"{id}\",\"title\":\"T\",\"repositories\":[{{\"repo\":\"C:\\\\x\",\"purpose\":\"change\"}}]}}"),
            format!("{{\"v\":1,\"id\":\"{id}\",\"title\":\"{}\"}}", "x".repeat(300)),
            "{not json".into(),
        ] {
            assert!(body(marker(&bad)).is_none(), "{bad}");
        }
        // Two markers, an oversized marker, an unfinished marker.
        assert!(body(format!("{}\n{}", marker(&ok), marker(&ok))).is_none());
        assert!(body(marker(&format!("{{\"v\":1,\"id\":\"{id}\",\"title\":\"T\",\"description\":\"{}\"}}", "y".repeat(MARKER_MAX)))).is_none());
        assert!(body(format!("{MARKER_START}{ok}")).is_none());
    }

    #[test]
    fn size_is_bounded_and_the_marker_is_kept_whole() {
        let mut t = ticket();
        t.description = "long text ".repeat(2_000);
        t.acceptance = vec!["x".repeat(LINE_MAX); LINES_MAX];
        t.questions = vec!["y".repeat(LINE_MAX); LINES_MAX];
        let issue = to_issue(&t, &options()).unwrap();
        assert!(issue.body.len() <= BODY_MAX, "{}", issue.body.len());
        assert!(from_issue(&as_issue(&issue, 1, "open", None)).is_some());
        assert!(issue.title.chars().count() <= ISSUE_TITLE_MAX);
    }

    #[test]
    fn statuses_labels_and_state() {
        let labels = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(status_from("open", &labels(&["commit-bird", "commit-bird: in progress"])), TicketStatus::InProgress);
        assert_eq!(status_from("open", &labels(&["commit-bird: review"])), TicketStatus::Review);
        assert_eq!(status_from("closed", &labels(&["commit-bird: todo"])), TicketStatus::Done);
        assert_eq!(status_from("open", &labels(&["commit-bird: done"])), TicketStatus::Todo);
        assert_eq!(status_from("open", &labels(&["commit-bird: review", "commit-bird: todo"])), TicketStatus::Todo);
        assert_eq!(status_from("open", &labels(&["bug"])), TicketStatus::Todo);
        // Exactly one status label is written, the labels of others are kept.
        let after = labels_after(&labels(&["bug", "commit-bird: todo", "commit-bird: review", "commit-bird"]), TicketStatus::Done);
        assert_eq!(after, ["bug", "commit-bird", "commit-bird: done"]);
        assert!(!is_open_for(TicketStatus::Done) && is_open_for(TicketStatus::Review) && is_open_for(TicketStatus::Todo));
        for s in TicketStatus::ALL {
            assert_eq!(labels_after(&[], s).iter().filter(|l| l.starts_with("commit-bird: ")).count(), 1);
        }
    }

    #[test]
    fn the_merge_rules() {
        let base = ticket().synced();
        let mut edited = base.clone();
        edited.title = "Mine".into();
        let mut theirs = base.clone();
        theirs.status = TicketStatus::InProgress;
        assert_eq!(merge(&base, &base, &base), Merge::InSync);
        assert_eq!(merge(&base, &base, &theirs), Merge::TakeRemote);
        assert_eq!(merge(&edited, &base, &base), Merge::OfferSave);
        assert_eq!(merge(&edited, &base, &theirs), Merge::Conflict);
        assert_eq!(merge(&edited, &base, &edited), Merge::TakeRemote);
        let diffs = field_diffs(&edited, &theirs);
        assert_eq!(diffs.iter().map(|d| d.field).collect::<Vec<_>>(), ["Title", "Column"]);
        assert_eq!(diffs[1].theirs, "IN PROGRESS");
    }

    // ---- the store side ----
    use crate::workbench::tickets::{MeetingRef, NewShared, RemoteTicket, TicketStore};

    fn store_with_draft() -> (tempfile::TempDir, TicketStore, Ticket) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = TicketStore::new(dir.path());
        let meeting = MeetingRef { id: crate::workbench::new_id(), title: "M".into() };
        let draft = crate::workbench::DraftTicket { title: "Draft".into(), description: "Body".into(), acceptance: vec![], questions: vec![], excerpt: String::new(), repository_ids: vec![crate::workbench::new_id()], owner: None };
        let ticket = store.add_drafts(&meeting, None, &[draft]).unwrap().remove(0);
        (dir, store, ticket)
    }

    #[test]
    fn linking_keeps_the_revision_and_the_approval_and_old_files_load() {
        let (dir, mut store, ticket) = store_with_draft();
        // A file written before `remote` existed has none and loads.
        assert!(store.get(&ticket.id).unwrap().remote.is_none());
        let text = std::fs::read_to_string(dir.path().join("tickets").join(format!("{}.json", ticket.id))).unwrap();
        assert!(!text.contains("remote"));
        store.approve(&ticket.id).unwrap();
        let linked = store.link(&ticket.id, "acme/board", 12, "t1", None).unwrap();
        assert!(linked.approved() && linked.revision == 1 && !linked.changed_here());
        assert_eq!(linked.remote.as_ref().unwrap().base.as_ref().unwrap(), &linked.synced());
        let mut again = TicketStore::new(dir.path());
        again.load().unwrap();
        assert_eq!(again.get(&ticket.id).unwrap().remote.unwrap().number, 12);
    }

    #[test]
    fn a_change_from_github_is_a_new_revision_and_loses_the_approval() {
        let (_dir, mut store, ticket) = store_with_draft();
        store.approve(&ticket.id).unwrap();
        store.link(&ticket.id, "acme/board", 3, "t1", None).unwrap();
        let mut theirs = store.get(&ticket.id).unwrap().synced();
        theirs.title = "Renamed there".into();
        theirs.status = TicketStatus::InProgress;
        let after = store.apply_remote(&ticket.id, &theirs, "t2", Some("bob".into())).unwrap();
        assert_eq!((after.title.as_str(), after.status, after.revision), ("Renamed there", TicketStatus::InProgress, 2));
        assert!(!after.approved(), "the person who runs the code approves again");
        let remote = after.remote.unwrap();
        assert_eq!((remote.owner.as_deref(), remote.synced_revision, remote.updated_at.as_str()), (Some("bob"), 2, "t2"));
        assert!(!store.get(&ticket.id).unwrap().changed_here());
        // A local edit makes it differ from the last state in step.
        let edited = store.edit(&ticket.id, crate::workbench::TicketEdit { title: Some("Mine".into()), ..Default::default() }).unwrap();
        assert!(edited.changed_here());
        // The person's own move written to GitHub keeps the approval.
        store.approve(&ticket.id).unwrap();
        let moved = store.after_move(&ticket.id, TicketStatus::Review, "t3", Some("alice".into())).unwrap();
        assert!(moved.approved() && moved.status == TicketStatus::Review && moved.changed_here() /* the title edit is still unsaved */);
        let saved = store.after_save(&ticket.id, "t4", None).unwrap();
        assert!(!saved.changed_here());
    }

    #[test]
    fn shared_tickets_are_numbered_here_and_start_unapproved() {
        let (_dir, mut store, first) = store_with_draft();
        let synced = Synced { title: "From others".into(), description: String::new(), acceptance: vec![], questions: vec![], status: TicketStatus::Review };
        let remote = RemoteTicket { repository: "acme/board".into(), number: 9, updated_at: "t".into(), synced_revision: 1, owner: Some("bob".into()), base: None, theirs: None, gone: false, hidden: false };
        let shared = store.add_shared(NewShared { synced, workspace: "personal".into(), project_id: None, repositories: vec![], remote }).unwrap();
        assert_eq!(shared.number, first.number + 1);
        assert!(!shared.approved() && shared.is_shared() && !shared.changed_here());
        let bad = RemoteTicket { repository: "../x".into(), number: 1, updated_at: String::new(), synced_revision: 1, owner: None, base: None, theirs: None, gone: false, hidden: false };
        let synced = Synced { title: "x".into(), description: String::new(), acceptance: vec![], questions: vec![], status: TicketStatus::Todo };
        assert!(store.add_shared(NewShared { synced, workspace: "personal".into(), project_id: None, repositories: vec![], remote: bad }).is_err());
        // Unlinking leaves a local draft.
        let local = store.unlink(&shared.id).unwrap();
        assert!(local.remote.is_none());
    }

    #[test]
    fn stopped_issues_are_remembered_without_case() {
        let dir = tempfile::tempdir().unwrap();
        let mut ignored = IgnoredIssues::new(dir.path());
        ignored.load();
        assert!(!ignored.contains("acme/board", 3));
        ignored.add("Acme/Board", 3).unwrap();
        assert!(ignored.contains("acme/BOARD", 3) && !ignored.contains("acme/board", 4));
        let mut again = IgnoredIssues::new(dir.path());
        again.load();
        assert!(again.contains("acme/board", 3));
    }
}
