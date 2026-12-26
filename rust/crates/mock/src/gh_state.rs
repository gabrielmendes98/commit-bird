//! Stateful mode of `commit-bird-fake-gh` (on with `FAKE_GH_STATE=<json file>`): issues here,
//! people in `gh_people`, pull requests in `gh_pulls`; the
//! format is documented in the module doc of [`crate::gh`]. Every call takes a lock file,
//! reads the whole state, acts, writes it back through a temp file and unlocks. A change that
//! cannot be saved is answered with a 500, never with success.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::{gh_people, gh_pulls};

pub type Headers = Vec<(String, String)>;
pub(crate) type Resp = (u64, Headers, String);
pub(crate) type Query = Vec<(String, String)>;

/// What a stateful call ends in. `Slow`, `Unreachable` and `Hang` are shown by the caller after
/// the lock is released.
pub enum Outcome {
    Resp(u64, Headers, String),
    /// The answer, after a few seconds.
    Slow(u64, Headers, String),
    Unreachable,
    Hang,
}

pub const ACCEPT: &str = "Accept: application/vnd.github+json";
pub(crate) const ROLES: [&str; 5] = ["read", "triage", "write", "maintain", "admin"];

/// A write in the exact shape the app sends. A delete has no body.
pub struct WriteCall {
    pub method: String,
    pub path: String,
    pub has_body: bool,
}

impl WriteCall {
    /// Whether the body is one the app may send: checked for the writes about people and pull
    /// requests.
    pub fn body_ok(&self, body: Option<&Value>) -> bool {
        match (self.has_body, body) {
            (true, Some(body)) => gh_people::body_ok(&self.method, &self.path, body) && gh_pulls::body_ok(&self.method, &self.path, body),
            (has_body, _) => !has_body,
        }
    }

    /// Whether this updates an issue that is a pull request in the state file. The app has no
    /// write that changes a pull request, so this one is refused too.
    pub fn changes_a_pull(&self, state_file: &str) -> bool {
        let state = std::fs::read_to_string(state_file).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).unwrap_or(Value::Null);
        self.method == "PATCH" && gh_pulls::is_pull(&state, &self.path)
    }
}

/// The write these arguments are, in the exact shape the app sends, else `None`.
pub fn parse_write(args: &[String]) -> Option<WriteCall> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let (m, path, has_body) = match a.as_slice() {
        ["api", "--method", m, "-i", "-H", ACCEPT, "--input", "-", path] => (*m, *path, true),
        ["api", "--method", "DELETE", "-i", "-H", ACCEPT, path] => ("DELETE", *path, false),
        _ => return None,
    };
    let seg: Vec<&str> = path.split('/').collect();
    let id = |s: &str| digits(s) && s.trim_start_matches('0').len() == s.len();
    let login = |s: &str| !s.is_empty() && !s.starts_with('-') && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    let repo = |o: &str, n: &str| !o.is_empty() && !n.is_empty();
    let ok = match (m, has_body, seg.as_slice()) {
        ("POST", true, ["repos", o, n, "issues" | "labels"]) => repo(o, n),
        ("PATCH", true, ["repos", o, n, "issues", number]) => repo(o, n) && digits(number),
        ("POST", true, ["orgs", org, "invitations"]) => login(org),
        ("DELETE", false, ["orgs", org, "invitations", number]) => login(org) && id(number),
        ("PUT", true, ["repos", o, n, "collaborators", who]) => repo(o, n) && login(who),
        ("DELETE", false, ["repos", o, n, "invitations", number]) => repo(o, n) && id(number),
        ("POST", true, ["repos", o, n, "pulls"]) => repo(o, n),
        ("POST", true, ["repos", o, n, "pulls", number, "reviews"]) => repo(o, n) && id(number),
        _ => false,
    };
    ok.then(|| WriteCall { method: m.to_string(), path: path.to_string(), has_body })
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// A seed state for tests: `acme/board` (private) and `acme/open` (public).
pub fn example() -> Value {
    let t = stamp(0);
    json!({
        "clock": 0,
        "repos": {
            "acme/board": {
                "private": true,
                "permissions": {"alice": "write", "bob": "write", "carol": "read"},
                "labels": [{"name": "bug", "color": "d73a4a", "description": "Something is broken"}],
                "issues": [{"number": 1, "title": "First issue", "body": "", "state": "open", "labels": [],
                            "assignees": [], "user": {"login": "alice"}, "created_at": t, "updated_at": t, "seq": 1}],
                "next_number": 2, "seq": 1, "branches": ["main"]
            },
            "acme/open": {
                "private": false, "permissions": {"alice": "admin"}, "labels": [], "issues": [],
                "next_number": 1, "seq": 0, "branches": ["main"]
            }
        },
        "faults": [], "hooks": []
    })
}

struct Lock(PathBuf);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// `<state>.lock` created with `create_new`; a lock older than 10 s is stale.
fn lock(file: &str) -> Option<Lock> {
    let path = PathBuf::from(format!("{file}.lock"));
    let start = Instant::now();
    loop {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Some(Lock(path)),
            Err(e) if matches!(e.kind(), ErrorKind::AlreadyExists | ErrorKind::PermissionDenied) => {
                let age = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
                if age.is_some_and(|a| a > Duration::from_secs(10)) {
                    let _ = std::fs::remove_file(&path);
                } else if start.elapsed() > Duration::from_secs(30) {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return None,
        }
    }
}

/// Replaces the state file. Windows refuses that while a test script has the file open to read it,
/// so it is tried again for two seconds, well below the age at which the lock counts as stale.
/// False when the change is not on the disk.
fn save(file: &str, state: &Value) -> bool {
    let tmp = format!("{file}.{}.tmp", std::process::id());
    let start = Instant::now();
    let mut saved = std::fs::write(&tmp, state.to_string()).is_ok();
    while saved && std::fs::rename(&tmp, file).is_err() {
        saved = start.elapsed() < Duration::from_secs(2);
        std::thread::sleep(Duration::from_millis(5));
    }
    if !saved {
        let _ = std::fs::remove_file(&tmp);
    }
    saved
}

/// `2026-01-01T00:00:00Z` plus `clock` seconds.
pub fn stamp(clock: i64) -> String {
    let t = 1_767_225_600 + clock;
    let (days, secs) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", secs / 3600, secs % 3600 / 60, secs % 60)
}

pub(crate) fn tick(st: &mut Value) -> String {
    let clock = st["clock"].as_i64().unwrap_or(0) + 1;
    st["clock"] = json!(clock);
    stamp(clock)
}

pub(crate) fn eq_ci(v: &Value, s: &str) -> bool {
    v.as_str().is_some_and(|x| x.eq_ignore_ascii_case(s))
}

pub(crate) fn js(status: u64, v: Value) -> Resp {
    (status, vec![], v.to_string())
}

pub(crate) fn msg(status: u64, m: &str) -> Resp {
    js(status, json!({"message": m}))
}

fn rate_limited(retry: i64) -> Resp {
    let headers = vec![("Retry-After".into(), retry.to_string()), ("X-RateLimit-Remaining".into(), "0".into())];
    (403, headers, json!({"message": "You have exceeded a secondary rate limit."}).to_string())
}

fn pct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let hex = if b[i] == b'%' && i + 2 < b.len() {
            std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())
        } else {
            None
        };
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn parse_query(q: &str) -> Query {
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (pct(k), pct(v))
        })
        .collect()
}

pub(crate) fn qget<'a>(q: &'a Query, key: &str) -> Option<&'a str> {
    q.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

pub(crate) fn repo_key(st: &Value, o: &str, n: &str) -> Option<String> {
    let want = format!("{o}/{n}");
    st["repos"].as_object()?.keys().find(|k| k.eq_ignore_ascii_case(&want)).cloned()
}

/// 1 read .. 5 admin; `None` when the repository is private and the caller has no entry.
pub(crate) fn level(repo: &Value, account: &str) -> Option<usize> {
    match repo["permissions"][account].as_str() {
        Some(p) => Some(ROLES.iter().position(|r| *r == p).map_or(1, |i| i + 1)),
        None => (!repo["private"].as_bool().unwrap_or(false)).then_some(1),
    }
}

fn strings(v: &Value) -> Option<Vec<String>> {
    v.as_array()?.iter().map(|x| x.as_str().map(String::from)).collect()
}

/// Names of `names` that end up on an issue; unknown ones are created when `create`.
fn ensure_labels(repo: &mut Value, names: &[String], create: bool) -> Vec<String> {
    if !repo["labels"].is_array() {
        repo["labels"] = json!([]);
    }
    let mut kept: Vec<String> = Vec::new();
    for n in names {
        let known = repo["labels"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|l| l["name"].as_str().filter(|x| x.eq_ignore_ascii_case(n)))
            .map(String::from);
        let name = match known {
            Some(k) => k,
            None if create => {
                repo["labels"].as_array_mut().unwrap().push(json!({"name": n, "color": "ededed", "description": ""}));
                n.clone()
            }
            None => continue,
        };
        if !kept.contains(&name) {
            kept.push(name);
        }
    }
    kept
}

fn issue_json(repo: &Value, key: &str, i: &Value) -> Value {
    let labels: Vec<Value> = i["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|n| {
            let color = repo["labels"].as_array().and_then(|l| l.iter().find(|x| x["name"] == n)).and_then(|x| x["color"].as_str());
            json!({"name": n, "color": color.unwrap_or("ededed")})
        })
        .collect();
    let assignees: Vec<Value> = i["assignees"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|a| json!({"login": a})).collect();
    let mut out = json!({
        "number": i["number"], "title": i["title"], "body": i["body"], "state": i["state"], "labels": labels,
        "assignee": assignees.first().cloned().unwrap_or(Value::Null), "assignees": assignees, "user": i["user"],
        "created_at": i["created_at"], "updated_at": i["updated_at"],
        "html_url": format!("https://github.com/{key}/issues/{}", i["number"]),
    });
    if let Some(p) = i.get("pull_request") {
        out["pull_request"] = p.clone();
    }
    out
}

/// Sets fields of an issue and touches it (issue seq, `updated_at`, repo seq, clock).
fn apply_set(st: &mut Value, key: &str, number: i64, set: &Value, create: bool) -> bool {
    let find = |st: &Value| st["repos"][key]["issues"].as_array().and_then(|a| a.iter().position(|i| i["number"].as_i64() == Some(number)));
    let Some(pos) = find(st) else { return false };
    let now = tick(st);
    let repo = &mut st["repos"][key];
    let labels = set.get("labels").and_then(strings).map(|n| ensure_labels(repo, &n, create));
    repo["seq"] = json!(repo["seq"].as_i64().unwrap_or(0) + 1);
    let issue = &mut repo["issues"][pos];
    for k in ["title", "body", "state"] {
        if let Some(v) = set.get(k).filter(|v| v.is_string()) {
            issue[k] = v.clone();
        }
    }
    if let Some(l) = labels {
        issue["labels"] = json!(l);
    }
    if let Some(a) = set.get("assignees").and_then(strings) {
        issue["assignees"] = json!(a);
    }
    issue["seq"] = json!(issue["seq"].as_i64().unwrap_or(0) + 1);
    issue["updated_at"] = json!(now);
    true
}

pub(crate) fn paginate(items: Vec<Value>, q: &Query, what: &str, mut headers: Headers) -> Resp {
    let num = |k: &str| qget(q, k).and_then(|v| v.parse::<usize>().ok());
    let per = num("per_page").unwrap_or(30).clamp(1, 100);
    let page = num("page").unwrap_or(1).max(1);
    let start = (page - 1) * per;
    let more = items.len() > start + per;
    let slice: Vec<Value> = items.into_iter().skip(start).take(per).collect();
    if more {
        let link = format!("<https://api.github.com/repositories/1/{what}?per_page={per}&page={}>; rel=\"next\"", page + 1);
        headers.push(("Link".into(), link));
    }
    (200, headers, Value::Array(slice).to_string())
}

enum Kind {
    Repo,
    List,
    One(i64),
    Labels,
    Branch(String),
    /// Branches whose name starts with this, as `git/matching-refs/heads/<start>` lists them.
    Branches(String),
    Create,
    NewLabel,
    Patch(i64),
}

pub(crate) struct Ctx<'a> {
    pub(crate) account: &'a str,
    pub(crate) query: &'a str,
    pub(crate) inm: Option<&'a str>,
    pub(crate) body: Option<&'a Value>,
}

fn dispatch(st: &mut Value, key: Option<String>, kind: Kind, c: &Ctx) -> Resp {
    let not_found = || msg(404, "Not Found");
    let Some(key) = key else { return not_found() };
    let Some(lvl) = level(&st["repos"][key.as_str()], c.account) else { return not_found() };
    let q = parse_query(c.query);
    let invalid = || msg(422, "Validation Failed");
    let triage = lvl >= 2;
    let find = |st: &Value, n: i64| {
        st["repos"][key.as_str()]["issues"].as_array().and_then(|a| a.iter().find(|i| i["number"].as_i64() == Some(n)).cloned())
    };
    match kind {
        Kind::Repo => {
            let (owner, name) = key.split_once('/').unwrap_or((&key, ""));
            let private = st["repos"][key.as_str()]["private"].as_bool().unwrap_or(false);
            let organization = st["orgs"].as_object().is_some_and(|o| o.keys().any(|k| k.eq_ignore_ascii_case(owner)));
            let owner_type = if organization { "Organization" } else { "User" };
            js(200, json!({
                "full_name": key, "name": name, "owner": {"login": owner, "type": owner_type}, "private": private,
                "visibility": if private { "private" } else { "public" }, "role_name": ROLES[lvl - 1],
                "permissions": {"admin": lvl >= 5, "maintain": lvl >= 4, "push": lvl >= 3, "triage": lvl >= 2, "pull": true},
                "default_branch": "main"
            }))
        }
        Kind::List => {
            let repo = &st["repos"][key.as_str()];
            let etag = format!("W/\"i-{key}-{}-{}\"", repo["seq"].as_i64().unwrap_or(0), c.query);
            let headers = vec![("ETag".to_string(), etag.clone())];
            if c.inm == Some(etag.as_str()) {
                return (304, headers, String::new());
            }
            let state = qget(&q, "state").unwrap_or("open");
            let want: Vec<&str> = qget(&q, "labels").map(|l| l.split(',').filter(|x| !x.is_empty()).collect()).unwrap_or_default();
            let since = qget(&q, "since");
            let mut items: Vec<&Value> = repo["issues"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|i| state == "all" || i["state"].as_str() == Some(if state == "closed" { "closed" } else { "open" }))
                .filter(|i| want.iter().all(|w| i["labels"].as_array().is_some_and(|l| l.iter().any(|x| eq_ci(x, w)))))
                .filter(|i| since.is_none_or(|s| i["updated_at"].as_str().unwrap_or("") >= s))
                .collect();
            let order = |i: &Value| (i["updated_at"].as_str().unwrap_or("").to_string(), i["number"].as_i64().unwrap_or(0));
            items.sort_by_key(|i| std::cmp::Reverse(order(i)));
            let items = items.into_iter().map(|i| issue_json(repo, &key, i)).collect();
            paginate(items, &q, "issues", headers)
        }
        Kind::One(n) => {
            let Some(issue) = find(st, n) else { return not_found() };
            let etag = format!("W/\"issue-{key}-{n}-{}\"", issue["seq"].as_i64().unwrap_or(0));
            let headers = vec![("ETag".to_string(), etag.clone())];
            if c.inm == Some(etag.as_str()) {
                return (304, headers, String::new());
            }
            (200, headers, issue_json(&st["repos"][key.as_str()], &key, &issue).to_string())
        }
        Kind::Labels => {
            let labels = st["repos"][key.as_str()]["labels"].as_array().cloned().unwrap_or_default();
            paginate(labels, &q, "labels", vec![])
        }
        Kind::Branches(start) => {
            let names = st["repos"][key.as_str()]["branches"].as_array().cloned().unwrap_or_default();
            let found = names.iter().filter_map(Value::as_str).filter(|n| n.starts_with(&start)).map(|n| json!({"ref": format!("refs/heads/{n}")}));
            js(200, Value::Array(found.collect()))
        }
        Kind::Branch(name) => {
            match gh_pulls::head_of(&st["repos"][key.as_str()], &key, &name) {
                Some(sha) => js(200, json!({"name": name, "commit": {"sha": sha}})),
                None => not_found(),
            }
        }
        Kind::Create => {
            let b = c.body.unwrap();
            let title = b.get("title").and_then(Value::as_str).filter(|t| !t.trim().is_empty() && t.chars().count() <= 256);
            let text = match b.get("body") {
                None | Some(Value::Null) => Some(""),
                Some(Value::String(s)) if s.chars().count() <= 65_536 => Some(s.as_str()),
                _ => None,
            };
            let list = |k: &str| match b.get(k) {
                None | Some(Value::Null) => Some(vec![]),
                Some(v) => strings(v),
            };
            let (Some(title), Some(text), Some(labels), Some(assignees)) = (title, text, list("labels"), list("assignees")) else {
                return invalid();
            };
            let now = tick(st);
            let repo = &mut st["repos"][key.as_str()];
            let labels = if triage { ensure_labels(repo, &labels, true) } else { vec![] };
            let assignees = if triage { assignees } else { vec![] };
            let fallback = repo["issues"].as_array().into_iter().flatten().filter_map(|i| i["number"].as_i64()).max().unwrap_or(0) + 1;
            let number = repo["next_number"].as_i64().unwrap_or(fallback);
            repo["next_number"] = json!(number + 1);
            repo["seq"] = json!(repo["seq"].as_i64().unwrap_or(0) + 1);
            let issue = json!({"number": number, "title": title, "body": text, "state": "open", "labels": labels,
                "assignees": assignees, "user": {"login": c.account}, "created_at": now, "updated_at": now, "seq": 1});
            if !repo["issues"].is_array() {
                repo["issues"] = json!([]);
            }
            repo["issues"].as_array_mut().unwrap().push(issue.clone());
            js(201, issue_json(repo, &key, &issue))
        }
        Kind::NewLabel => {
            if !triage {
                return msg(403, "Must have triage access");
            }
            let b = c.body.unwrap();
            let name = b.get("name").and_then(Value::as_str).filter(|n| !n.trim().is_empty());
            let text = |k: &str, d: &str| match b.get(k) {
                None | Some(Value::Null) => Some(d.to_string()),
                Some(Value::String(s)) => Some(s.trim_start_matches('#').to_string()),
                _ => None,
            };
            let (Some(name), Some(color), Some(desc)) = (name, text("color", "ededed"), text("description", "")) else {
                return invalid();
            };
            let exists = st["repos"][key.as_str()]["labels"].as_array().is_some_and(|l| l.iter().any(|x| eq_ci(&x["name"], name)));
            if exists {
                return invalid();
            }
            tick(st);
            let label = json!({"name": name, "color": color, "description": desc});
            let repo = &mut st["repos"][key.as_str()];
            if !repo["labels"].is_array() {
                repo["labels"] = json!([]);
            }
            repo["labels"].as_array_mut().unwrap().push(label.clone());
            js(201, label)
        }
        Kind::Patch(n) => {
            if find(st, n).is_none() {
                return not_found();
            }
            if !triage {
                return msg(403, "Must have triage access");
            }
            let b = c.body.unwrap();
            let mut set = json!({});
            for (k, v) in b.as_object().unwrap() {
                let ok = match (k.as_str(), v) {
                    ("title", Value::String(t)) => !t.trim().is_empty() && t.chars().count() <= 256,
                    ("body", Value::String(t)) => t.chars().count() <= 65_536,
                    ("body", Value::Null) => {
                        set["body"] = json!("");
                        continue;
                    }
                    ("state", Value::String(s)) => s == "open" || s == "closed",
                    ("labels" | "assignees", v) => strings(v).is_some(),
                    ("title" | "body" | "state", _) => false,
                    _ => continue,
                };
                if !ok {
                    return invalid();
                }
                set[k] = v.clone();
            }
            apply_set(st, &key, n, &set, true);
            let issue = find(st, n).unwrap();
            js(200, issue_json(&st["repos"][key.as_str()], &key, &issue))
        }
    }
}

fn failure(kind: &str, retry: i64) -> Outcome {
    match kind {
        "unreachable" => Outcome::Unreachable,
        "hang" => Outcome::Hang,
        "rate_limit" => {
            let (s, h, b) = rate_limited(retry);
            Outcome::Resp(s, h, b)
        }
        "scope" | "http403" | "http422" | "restricted" => {
            let (s, h, b) = match kind {
                "scope" => gh_people::scope_missing("gist, read:org, repo"),
                "http422" => gh_people::already_member(),
                "restricted" => msg(403, "Although you appear to have the correct authorization credentials, the organization has enabled OAuth App access restrictions."),
                _ => msg(403, "Must have admin rights."),
            };
            Outcome::Resp(s, h, b)
        }
        _ => {
            let (s, h, b) = msg(500, "Server Error");
            Outcome::Resp(s, h, b)
        }
    }
}

fn run(st: &mut Value, c: &Ctx, method: &str, target: &str) -> Option<Outcome> {
    let mut retry = 30;
    if let Some(rl) = st.get_mut("rate_limit").and_then(Value::as_object_mut) {
        retry = rl.get("retry_after").and_then(Value::as_i64).unwrap_or(30);
        let left = rl.get("remaining").and_then(Value::as_i64).unwrap_or(0);
        if left <= 0 {
            return Some(failure("rate_limit", retry));
        }
        rl.insert("remaining".into(), json!(left - 1));
    }
    let path = target.split_once('?').map_or(target, |(p, _)| p);
    let seg: Vec<&str> = path.split('/').collect();
    let issue_no = |n: &str| if digits(n) { n.parse::<i64>().ok() } else { None };
    let people = gh_people::owns(st, method, &seg);
    let pulls = gh_pulls::owns(method, &seg);
    let kind = match (method, seg.as_slice()) {
        _ if people || pulls => None,
        ("GET", ["repos", _, _]) => Some(Kind::Repo),
        ("GET", ["repos", _, _, "issues"]) => Some(Kind::List),
        ("GET", ["repos", _, _, "issues", n]) => Some(Kind::One(issue_no(n)?)),
        ("GET", ["repos", _, _, "labels"]) => Some(Kind::Labels),
        ("GET", ["repos", _, _, "branches", rest @ ..]) if !rest.is_empty() => Some(Kind::Branch(pct(&rest.join("/")))),
        ("GET", ["repos", _, _, "git", "matching-refs", "heads", rest @ ..]) if !rest.is_empty() => Some(Kind::Branches(pct(&rest.join("/")))),
        ("POST", ["repos", _, _, "issues"]) => Some(Kind::Create),
        ("POST", ["repos", _, _, "labels"]) => Some(Kind::NewLabel),
        ("PATCH", ["repos", _, _, "issues", n]) => Some(Kind::Patch(issue_no(n)?)),
        _ => return None,
    };
    let mut fault = None;
    for f in st["faults"].as_array_mut().into_iter().flatten() {
        let times = f["times"].as_i64().unwrap_or(0);
        let hit = times > 0
            && eq_ci(&f["method"], method)
            && eq_ci(&f["path"], path)
            && f.get("account").and_then(Value::as_str).is_none_or(|a| a == c.account);
        if hit {
            f["times"] = json!(times - 1);
            fault = Some((f["kind"].as_str().unwrap_or("http500").to_string(), f["phase"].as_str() == Some("after")));
            break;
        }
    }
    if let Some((kind, false)) = &fault
        && kind != "slow"
    {
        return Some(failure(kind, retry));
    }
    let (status, headers, body) = match kind {
        Some(kind) => {
            let key = repo_key(st, seg[1], seg[2]);
            dispatch(st, key, kind, c)
        }
        None if pulls => gh_pulls::answer(st, method, &seg, c),
        None => gh_people::answer(st, method, &seg, c),
    };
    let slow = fault.as_ref().is_some_and(|(kind, _)| kind == "slow");
    if let Some((kind, _)) = fault.filter(|_| !slow) {
        return Some(failure(&kind, retry));
    }
    {
        let mut fire = Vec::new();
        for h in st["hooks"].as_array_mut().into_iter().flatten() {
            if eq_ci(&h["method"], method) && eq_ci(&h["path"], path) && h["fired"].as_bool() != Some(true) {
                let seen = h["seen"].as_i64().unwrap_or(0) + 1;
                h["seen"] = json!(seen);
                if seen >= h["nth"].as_i64().unwrap_or(1) {
                    h["fired"] = json!(true);
                    fire.push(h["mutate"].clone());
                }
            }
        }
        for m in fire {
            let key = m["repo"].as_str().and_then(|r| r.split_once('/')).and_then(|(o, n)| repo_key(st, o, n));
            match (key, m["number"].as_i64(), m["pull"].as_i64()) {
                (Some(key), _, Some(pull)) => gh_pulls::mutate(st, &key, pull, &m["set"]),
                (Some(key), Some(number), None) => {
                    apply_set(st, &key, number, &m["set"], true);
                }
                _ => {}
            }
        }
    }
    Some(if slow { Outcome::Slow(status, headers, body) } else { Outcome::Resp(status, headers, body) })
}

/// One stateful call. `None` means the path is not a stateful route: use the scenario.
pub fn handle(file: &str, account: &str, method: &str, target: &str, inm: Option<&str>, body: Option<&Value>) -> Option<Outcome> {
    let Some(_lock) = lock(file) else {
        let (s, h, b) = msg(500, "fake gh: state lock timeout");
        return Some(Outcome::Resp(s, h, b));
    };
    let mut st = std::fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let before = st.clone();
    let query = target.split_once('?').map_or("", |(_, q)| q);
    let out = run(&mut st, &Ctx { account, query, inm, body }, method, target);
    // An answer from a state that was not kept would send the caller on as if it had happened.
    if st != before && !save(file, &st) {
        let (s, h, b) = msg(500, "fake gh: the state was not saved");
        return Some(Outcome::Resp(s, h, b));
    }
    out
}
