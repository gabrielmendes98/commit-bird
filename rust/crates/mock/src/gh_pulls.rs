//! Pull requests in the stateful mode of `commit-bird-fake-gh` (see [`crate::gh`] for the format):
//! the six reads and the two writes the app has. A pull request can only be opened as a draft
//! from a ticket branch, and a review can only be a comment; every other shape or body is
//! refused before it gets here. A merge or a close is something the test does, with a hook or in
//! the state file.
//!
//! The shapes are those of docs.github.com/en/rest/pulls/pulls, /pulls/reviews, /checks/runs and
//! /commits/statuses.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use serde_json::{Value, json};

use crate::gh_state::{Ctx, Query, Resp, eq_ci, js, level, msg, paginate, parse_query, qget, repo_key, tick};

/// Whether the pull request part answers this call.
pub(crate) fn owns(method: &str, seg: &[&str]) -> bool {
    matches!(
        (method, seg),
        ("GET" | "POST", ["repos", _, _, "pulls"])
            | ("GET", ["repos", _, _, "pulls", _] | ["repos", _, _, "pulls", _, "files"])
            | ("GET" | "POST", ["repos", _, _, "pulls", _, "reviews"])
            | ("GET", ["repos", _, _, "commits", _, "check-runs" | "status"])
    )
}

/// `ticket-<number>` or `ticket-<number>-<slug>`, the only branches the app makes.
fn ticket_branch(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("ticket-") else { return false };
    let (number, slug) = rest.split_once('-').unwrap_or((rest, "x"));
    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) && !slug.is_empty() && slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn is_sha(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether the JSON body of a pull request write is exactly what the app may send. Anything else
/// (no draft, another event, a field more) is refused and logged.
pub(crate) fn body_ok(method: &str, path: &str, body: &Value) -> bool {
    let Some(map) = body.as_object() else { return false };
    let keys = |allowed: &[&str]| map.len() == allowed.len() && allowed.iter().all(|k| map.contains_key(*k));
    let text = |key: &str| body[key].as_str().is_some_and(|t| !t.trim().is_empty());
    match (method, path.split('/').collect::<Vec<_>>().as_slice()) {
        ("POST", ["repos", _, _, "pulls"]) => {
            keys(&["title", "body", "head", "base", "draft"]) && body["draft"] == true && text("title") && body["body"].is_string() && text("base") && body["head"].as_str().is_some_and(ticket_branch)
        }
        ("POST", ["repos", _, _, "pulls", _, "reviews"]) => keys(&["body", "event", "commit_id"]) && body["event"] == "COMMENT" && text("body") && body["commit_id"].as_str().is_some_and(is_sha),
        _ => true,
    }
}

/// Whether an update of an issue names a pull request. GitHub takes such an update, because it
/// counts a pull request as an issue; the app must never send one, so the fake refuses it.
pub(crate) fn is_pull(state: &Value, path: &str) -> bool {
    let seg: Vec<&str> = path.split('/').collect();
    let ["repos", owner, name, "issues", number] = seg.as_slice() else { return false };
    let Some(key) = repo_key(state, owner, name) else { return false };
    let repo = &state["repos"][key.as_str()];
    list(repo, "issues").iter().any(|i| numbered(i, number) && !i["pull_request"].is_null()) || list(repo, "pulls").iter().any(|p| numbered(p, number))
}

/// Whether an issue or pull request has the number that stands in a path.
fn numbered(item: &Value, number: &str) -> bool {
    number.parse::<i64>().is_ok_and(|n| item["number"].as_i64() == Some(n))
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}

fn push(v: &mut Value, key: &str, item: Value) {
    if !v[key].is_array() {
        v[key] = json!([]);
    }
    v[key].as_array_mut().unwrap().push(item);
}

fn hash(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// A made-up commit id that is the same in every call.
pub fn made_up_sha(key: &str, branch: &str) -> String {
    let part = |n: u8| hash(&format!("{n} {} {branch}", key.to_lowercase()));
    format!("{:016x}{:016x}{:08x}", part(1), part(2), part(3) as u32)
}

/// The commit of a branch in a bare repository, from its files: no git is started here.
fn git_head(dir: &str, branch: &str) -> Option<String> {
    if branch.split(['/', '\\']).any(|part| part.is_empty() || part.starts_with('.')) || branch.contains(':') {
        return None;
    }
    let dir = Path::new(dir);
    let name = format!("refs/heads/{branch}");
    let loose = std::fs::read_to_string(dir.join(&name)).ok().map(|t| t.trim().to_string());
    loose.or_else(|| std::fs::read_to_string(dir.join("packed-refs")).ok()?.lines().find_map(|line| line.split_once(' ').filter(|(_, r)| *r == name).map(|(sha, _)| sha.to_string()))).filter(|sha| is_sha(sha))
}

/// The commit a branch of a repository is at: from the bare repository in `git`, from `heads`, or
/// made up for a name in `branches`. `None` when there is no such branch.
pub(crate) fn head_of(repo: &Value, key: &str, branch: &str) -> Option<String> {
    let known = || list(repo, "branches").iter().any(|b| b == branch);
    let of_git = repo["git"].as_str().and_then(|dir| git_head(dir, branch));
    of_git.or_else(|| repo["heads"][branch].as_str().map(String::from)).or_else(|| known().then(|| made_up_sha(key, branch)))
}

/// An open pull request follows its branch, as on GitHub.
fn refresh(st: &mut Value, key: &str) {
    let repo = st["repos"][key].clone();
    for pull in st["repos"][key]["pulls"].as_array_mut().into_iter().flatten().filter(|p| p["state"] == "open") {
        if let Some(sha) = pull["head"].as_str().and_then(|branch| head_of(&repo, key, branch)).filter(|sha| pull["head_sha"] != sha.as_str()) {
            pull["head_sha"] = json!(sha);
            push(pull, "shas", json!(sha));
        }
    }
}

/// Changes a pull request as somebody on GitHub would: `state`, `merged`, `draft`, `head_sha`,
/// `title`, `body`. Used by the hooks.
pub(crate) fn mutate(st: &mut Value, key: &str, number: i64, set: &Value) {
    let now = tick(st);
    let closed = {
        let Some(pull) = st["repos"][key]["pulls"].as_array_mut().and_then(|all| all.iter_mut().find(|p| p["number"].as_i64() == Some(number))) else { return };
        for field in ["state", "draft", "title", "body"] {
            if let Some(value) = set.get(field) {
                pull[field] = value.clone();
            }
        }
        if let Some(sha) = set.get("head_sha") {
            pull["head_sha"] = sha.clone();
            push(pull, "shas", sha.clone());
        }
        if set["merged"] == true {
            pull["state"] = json!("closed");
            pull["merged_at"] = json!(now);
        }
        pull["updated_at"] = json!(now);
        pull["state"] == "closed"
    };
    if let Some(sha) = set.get("head_sha") {
        let branch = list(&st["repos"][key], "pulls").iter().find(|p| p["number"].as_i64() == Some(number)).and_then(|p| p["head"].as_str()).unwrap_or("").to_string();
        st["repos"][key]["heads"][branch.as_str()] = sha.clone();
    }
    for issue in st["repos"][key]["issues"].as_array_mut().into_iter().flatten().filter(|i| i["number"].as_i64() == Some(number)) {
        issue["state"] = json!(if closed { "closed" } else { "open" });
    }
}

fn files_of<'a>(repo: &'a Value, pull: &Value) -> &'a [Value] {
    list(&repo["files"], pull["head"].as_str().unwrap_or(""))
}

/// A pull request as the list gives it; `single` adds what only the single answer has.
fn pull_json(repo: &Value, key: &str, pull: &Value, single: bool) -> Value {
    let owner = key.split('/').next().unwrap_or("");
    let side = |branch: &Value, sha: Value| json!({"label": format!("{owner}:{}", branch.as_str().unwrap_or("")), "ref": branch, "sha": sha, "user": {"login": owner}, "repo": {"full_name": key, "private": repo["private"]}});
    let base_sha = pull["base"].as_str().and_then(|b| head_of(repo, key, b));
    let mut out = json!({
        "number": pull["number"], "state": pull["state"], "draft": pull["draft"], "title": pull["title"], "body": pull["body"],
        "user": {"login": pull["user"], "type": "User"}, "merged_at": pull["merged_at"], "created_at": pull["created_at"], "updated_at": pull["updated_at"],
        "html_url": format!("https://github.com/{key}/pull/{}", pull["number"]),
        "head": side(&pull["head"], pull["head_sha"].clone()), "base": side(&pull["base"], json!(base_sha)),
    });
    if single {
        let sum = |field: &str| files_of(repo, pull).iter().filter_map(|f| f[field].as_u64()).sum::<u64>();
        for (field, value) in [
            ("merged", json!(!pull["merged_at"].is_null())),
            ("additions", json!(sum("additions"))),
            ("deletions", json!(sum("deletions"))),
            ("changed_files", json!(files_of(repo, pull).len())),
            ("commits", json!(1)),
        ] {
            out[field] = value;
        }
    }
    out
}

/// The answer with an ETag made from its text; 304 when the caller has that one.
fn with_etag(c: &Ctx, answer: Resp) -> Resp {
    let (status, mut headers, body) = answer;
    let etag = format!("W/\"p-{:016x}\"", hash(&body));
    headers.push(("ETag".into(), etag.clone()));
    if status == 200 && c.inm == Some(etag.as_str()) { (304, headers, String::new()) } else { (status, headers, body) }
}

fn invalid(error: Value) -> Resp {
    js(422, json!({"message": "Validation Failed", "errors": [error]}))
}

pub(crate) fn answer(st: &mut Value, method: &str, seg: &[&str], c: &Ctx) -> Resp {
    let ["repos", owner, name, rest @ ..] = seg else { return msg(404, "Not Found") };
    let Some(key) = repo_key(st, owner, name) else { return msg(404, "Not Found") };
    let key = key.as_str();
    let Some(lvl) = level(&st["repos"][key], c.account) else { return msg(404, "Not Found") };
    refresh(st, key);
    let q: Query = parse_query(c.query);
    let repo = &st["repos"][key];
    let find = |number: &str| list(repo, "pulls").iter().find(|p| numbered(p, number)).cloned();
    match (method, rest) {
        ("GET", ["pulls"]) => {
            let state = qget(&q, "state").unwrap_or("open");
            // GitHub ignores a filter without an owner, and then gives every pull request.
            let head = qget(&q, "head").and_then(|h| h.split_once(':'));
            let mut found: Vec<&Value> = list(repo, "pulls")
                .iter()
                .filter(|p| state == "all" || p["state"] == state)
                .filter(|p| head.is_none_or(|(who, branch)| eq_ci(&json!(key.split('/').next()), who) && p["head"] == branch))
                .filter(|p| qget(&q, "base").is_none_or(|b| p["base"] == b))
                .collect();
            found.sort_by_key(|p| std::cmp::Reverse(p["number"].as_i64()));
            let items = found.into_iter().map(|p| pull_json(repo, key, p, false)).collect();
            with_etag(c, paginate(items, &q, "pulls", vec![]))
        }
        ("GET", ["pulls", number]) => match find(number) {
            Some(pull) => with_etag(c, js(200, pull_json(repo, key, &pull, true))),
            None => msg(404, "Not Found"),
        },
        ("GET", ["pulls", number, "files"]) => match find(number) {
            Some(pull) => with_etag(c, paginate(files_of(repo, &pull).to_vec(), &q, "files", vec![])),
            None => msg(404, "Not Found"),
        },
        ("GET", ["pulls", number, "reviews"]) => match find(number) {
            Some(pull) => with_etag(c, paginate(list(&pull, "reviews").to_vec(), &q, "reviews", vec![])),
            None => msg(404, "Not Found"),
        },
        ("GET", ["commits", sha, what]) => {
            let mut all = if *what == "status" { list(&repo["checks"][sha], "statuses") } else { list(&repo["checks"][sha], "check_runs") }.to_vec();
            let total = all.len();
            all.truncate(qget(&q, "per_page").and_then(|p| p.parse().ok()).unwrap_or(30).min(100));
            let body = match *what {
                // "pending" also when there are none, as GitHub does.
                "status" => json!({"state": if total > 0 && all.iter().all(|s| s["state"] == "success") { "success" } else { "pending" }, "sha": sha, "total_count": total, "statuses": all}),
                _ => json!({"total_count": total, "check_runs": all}),
            };
            with_etag(c, js(200, body))
        }
        ("POST", ["pulls"]) => create(st, key, lvl, c),
        ("POST", ["pulls", number, "reviews"]) => match find(number) {
            Some(pull) => review(st, key, &pull, c),
            None => msg(404, "Not Found"),
        },
        _ => msg(404, "Not Found"),
    }
}

fn create(st: &mut Value, key: &str, lvl: usize, c: &Ctx) -> Resp {
    let repo = &st["repos"][key];
    let body = c.body.unwrap();
    let text = |field: &str| body[field].as_str().unwrap_or("").to_string();
    let (title, head, base) = (text("title"), text("head"), text("base"));
    if lvl < 3 {
        return msg(403, "Must have push access to the repository.");
    }
    if repo["no_drafts"] == true {
        return msg(422, "Draft pull requests are not supported in this repository.");
    }
    let of = |field: &str| json!({"resource": "PullRequest", "field": field, "code": "invalid"});
    let Some(head_sha) = head_of(repo, key, &head) else { return invalid(of("head")) };
    let Some(base_sha) = head_of(repo, key, &base) else { return invalid(of("base")) };
    if title.chars().count() > 256 || text("body").chars().count() > 65_536 {
        return invalid(json!({"resource": "PullRequest", "code": "custom", "message": "body is too long (maximum is 65536 characters)"}));
    }
    if head_sha == base_sha {
        return invalid(json!({"resource": "PullRequest", "code": "custom", "message": format!("No commits between {base} and {head}")}));
    }
    if list(repo, "pulls").iter().any(|p| p["state"] == "open" && p["head"] == head.as_str() && p["base"] == base.as_str()) {
        let owner = key.split('/').next().unwrap_or("");
        return invalid(json!({"resource": "PullRequest", "code": "custom", "message": format!("A pull request already exists for {owner}:{head}.")}));
    }
    let now = tick(st);
    let repo = &mut st["repos"][key];
    // Issues and pull requests share their numbers.
    let highest = list(repo, "issues").iter().chain(list(repo, "pulls")).filter_map(|i| i["number"].as_i64()).max().unwrap_or(0);
    let number = repo["next_number"].as_i64().unwrap_or(0).max(highest + 1);
    repo["next_number"] = json!(number + 1);
    repo["seq"] = json!(repo["seq"].as_i64().unwrap_or(0) + 1);
    let pull = json!({
        "number": number, "title": title, "body": text("body"), "draft": true, "state": "open", "merged_at": null, "head": head, "head_sha": head_sha, "shas": [head_sha],
        "base": base, "user": c.account, "created_at": now, "updated_at": now, "reviews": []
    });
    push(repo, "pulls", pull.clone());
    // GitHub's list of issues has the pull requests as well.
    push(repo, "issues", json!({
        "number": number, "title": title, "body": text("body"), "state": "open", "labels": [], "assignees": [], "user": {"login": c.account}, "created_at": now, "updated_at": now, "seq": 1,
        "pull_request": {"url": format!("https://api.github.com/repos/{key}/pulls/{number}")}
    }));
    js(201, pull_json(&st["repos"][key], key, &pull, true))
}

/// 200 and a review that is a comment (docs.github.com/en/rest/pulls/reviews).
fn review(st: &mut Value, key: &str, pull: &Value, c: &Ctx) -> Resp {
    let body = c.body.unwrap();
    if !list(pull, "shas").iter().chain([&pull["head_sha"]]).any(|sha| *sha == body["commit_id"]) {
        return invalid(json!("commit_id is not part of the pull request"));
    }
    if body["body"].as_str().is_some_and(|t| t.chars().count() > 65_536) {
        return invalid(json!("body is too long"));
    }
    let now = tick(st);
    let id = st["next_review"].as_i64().unwrap_or(8001);
    st["next_review"] = json!(id + 1);
    let made = json!({
        "id": id, "user": {"login": c.account}, "body": body["body"], "state": "COMMENTED", "commit_id": body["commit_id"], "submitted_at": now,
        "html_url": format!("https://github.com/{key}/pull/{}#pullrequestreview-{id}", pull["number"])
    });
    if let Some(stored) = st["repos"][key]["pulls"].as_array_mut().and_then(|all| all.iter_mut().find(|p| p["number"] == pull["number"])) {
        stored["updated_at"] = json!(now);
        push(stored, "reviews", made.clone());
    }
    js(200, made)
}
