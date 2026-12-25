//! `commit-bird-fake-gh`: a stand-in for the GitHub CLI used by tests. The real `gh` is never
//! started by any test.
//!
//! It answers `--version`, `auth status [--json hosts]`, `auth token --hostname github.com
//! --user <login>` and `api --method GET -i <path>` from the JSON scenario named in
//! `FAKE_GH_SCENARIO` (or `fake-gh-scenario.json` next to the program), and appends one JSON line per call to the file in `FAKE_GH_LOG`:
//! the arguments, whether `GH_TOKEN` was set (never its value), which scenario account that
//! token belongs to, and whether the process has a console window. Any other command is
//! refused (exit 2) and logged with `"refused": true`.
//!
//! Scenario format (see [`scenarios`]):
//! `{ version, auth: { mode, accounts: [{login, active, state}] }, tokens: {login: token},
//!    routes: [{ account?, path, query?, status, headers?, body? | body_text?, delay_ms?,
//!    huge_bytes?, hang_with_child?, endless_pages? }] }`.
//! `mode` is `json`, `text`, `old_text`, `none` (JSON form, nobody signed in) or `none_text`.
//! A route matches on the exact `path`, the exact `query` when given, and the owner of the
//! token when `account` is given; the first match wins. `{TOKEN}` in a body is replaced by
//! the caller's token, to test that errors never echo it.
//!
//! # Stateful mode (`FAKE_GH_STATE=<json file>`, see [`gh_state`])
//! Other routes still come from the scenario; accounts and tokens too. Every call locks
//! `<state>.lock`, reads the file, acts and writes it back (temp file + rename). Besides
//! reads, `api --method GET -i [-H "If-None-Match: <etag>"] <path>`, it accepts only
//! `api --method POST|PATCH|PUT -i -H "Accept: application/vnd.github+json" --input - <path>`
//! (JSON object on stdin) for `repos/o/n/issues`, `repos/o/n/labels`, `repos/o/n/issues/N`
//! (PATCH), `orgs/o/invitations`, `repos/o/n/collaborators/LOGIN` (PUT), `repos/o/n/pulls` and
//! `repos/o/n/pulls/N/reviews`, and the same shape
//! without `--input -` for DELETE of `orgs/o/invitations/N` and `repos/o/n/invitations/N`. The
//! body of an invitation must be `{invitee_id | email, role: direct_member, team_ids: [at most
//! one]}`, of a collaborator `{permission: pull|triage|push}`, of a pull request `{title, body,
//! head: ticket-<number>[-<slug>], base, draft: true}`, of a review `{body, event: COMMENT,
//! commit_id}`. A PATCH of an issue that is a pull request is refused as well. Anything else is
//! refused (exit 2, `"refused": true`, no state change). The log gets `method`, `path`, `account`
//! and, for writes, `body`. `--dump-state-example` prints a seed:
//! ```text
//! { clock: int (+1 per change; updated_at = 2026-01-01T00:00:00Z + clock s),
//!   repos: { "o/n": { private, permissions: {login: read|triage|write|maintain|admin},
//!       labels: [{name,color,description}], issues: [{number,title,body,state,labels:[names],
//!       assignees:[logins],user:{login},created_at,updated_at,seq,pull_request?}],
//!       next_number, seq (any issue change; list ETag), branches: [names],
//!       invitations: [{id, login|null, role, inviter, created_at, expired?}],
//!       heads?: {branch: sha},  // pushed branches; one that is only in `branches` has a
//!       git?: "<bare repository>",  // made-up commit; with `git` they are read from there
//!       no_drafts?: true,  // opening one answers 422, as in a plan without drafts
//!       pulls?: [{number,title,body,draft,state,merged_at,head,head_sha,shas,base,user,
//!           created_at,updated_at,reviews:[{id,user:{login},body,state,commit_id}]}],
//!       files?: {branch: [{filename,status,additions,deletions,patch?,previous_filename?}]},
//!       checks?: {sha: {check_runs: [{name,status,conclusion}], statuses: [{context,state}]}} } },
//!   orgs?: { "o": { members: {login: admin|member}, teams: [{id,name,slug}],
//!       plan: {name, seats, filled_seats} | null,
//!       invitations: [{id, login|null, email|null, role, inviter, created_at, team_ids}] } },
//!   users?: { login: {id, type?} },  // who exists; an organization has type Organization
//!   scopes?: { login: "gist, read:org, repo" },  // without admin:org the organization
//!       // invitations answer 403 with the scope headers; no entry means every scope
//!   next_invitation: id,
//!   faults: [{method,path,account?,phase: before|after,kind: unreachable|hang|http500|
//!       rate_limit|scope|http403|http422|restricted|slow,times}],  // first match fires,
//!       // times-1; "after": the write is applied first; "slow": the true answer after 4 s
//!   hooks: [{method:GET,path,nth,mutate:{repo,number,set:{title?,body?,state?,labels?,
//!       assignees?}},fired}],  // after the nth matching GET, the issue changes (a race);
//!       // with `pull: number` instead of `number` the pull request does:
//!       // set {merged: true | state, draft?, head_sha?, title?, body?}
//!   rate_limit?: {remaining, retry_after} }  // at 0 every call answers 403 + Retry-After
//! ```
//! Without an entry a public repository reads as `read`, a private one answers 404. `read`
//! drops labels and assignees of a new issue; `triage` and up may create labels.

use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

use crate::gh_state;

const HEARTBEAT_ARG: &str = "--heartbeat";

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// The file named by the environment variable `name`; without it, `sibling` next to this
/// program, so a test can give each copy of the program its own files.
fn file_for(name: &str, sibling: &str) -> Option<String> {
    env(name).or_else(|| {
        let beside = std::env::current_exe().ok()?.parent()?.join(sibling);
        (name != "FAKE_GH_SCENARIO" || beside.exists()).then(|| beside.to_string_lossy().into_owned())
    })
}

#[cfg(windows)]
fn has_console_window() -> bool {
    unsafe extern "system" {
        fn GetConsoleWindow() -> *mut std::ffi::c_void;
    }
    // SAFETY: a call without arguments that only reads the process's console state.
    !unsafe { GetConsoleWindow() }.is_null()
}

#[cfg(not(windows))]
fn has_console_window() -> bool {
    false
}

/// A child that proves it is alive by rewriting a file every 50 ms; used to check that a
/// timeout ends the children of the fake as well.
fn heartbeat(file: &str) -> i32 {
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_secs(60) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let _ = std::fs::write(file, nanos.to_string());
        std::thread::sleep(Duration::from_millis(50));
    }
    0
}

fn reason(status: u64) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        301 => "Moved Permanently",
        201 => "Created",
        304 => "Not Modified",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        422 => "Unprocessable Entity",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

fn log_call(args: &[String], token_account: Option<&str>, refused: bool, extra: Value) {
    let Some(file) = file_for("FAKE_GH_LOG", "fake-gh-log.jsonl") else { return };
    let line = json!({
        "args": args,
        "token_set": std::env::var_os("GH_TOKEN").is_some(),
        "token_account": token_account,
        "github_token_set": std::env::var_os("GITHUB_TOKEN").is_some(),
        "gh_debug_set": std::env::var_os("GH_DEBUG").is_some(),
        // Record only the presence of the test marker, never a name or value.
        "private_marker": std::env::vars_os().any(|(_, value)| value == "cb-synthetic-gh-private-marker"),
        "prompt_disabled": std::env::var("GH_PROMPT_DISABLED").ok(),
        "no_update_notifier": std::env::var("GH_NO_UPDATE_NOTIFIER").ok(),
        "no_color": std::env::var("NO_COLOR").ok(),
        "console_window": has_console_window(),
        "refused": refused,
    });
    let mut line = line;
    if let (Some(line), Some(extra)) = (line.as_object_mut(), extra.as_object()) {
        line.extend(extra.clone());
    }
    if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = out.write_all(format!("{line}\n").as_bytes());
    }
}

fn token_account(scenario: &Value) -> Option<String> {
    let token = std::env::var("GH_TOKEN").ok()?;
    scenario
        .get("tokens")?
        .as_object()?
        .iter()
        .find(|(_, value)| value.as_str() == Some(token.as_str()))
        .map(|(login, _)| login.clone())
}

fn text_status(scenario: &Value, old: bool) -> String {
    let mut out = String::from("github.com\n");
    for account in scenario["auth"]["accounts"].as_array().cloned().unwrap_or_default() {
        let login = account["login"].as_str().unwrap_or("");
        let ok = account["state"].as_str().unwrap_or("success") == "success";
        let active = account["active"].as_bool().unwrap_or(false);
        if old {
            out.push_str(&format!("  \u{2713} Logged in to github.com as {login} (oauth_token)\n  \u{2713} Git operations for github.com configured to use https protocol.\n  \u{2713} Token: *******************\n"));
        } else if ok {
            out.push_str(&format!("  \u{2713} Logged in to github.com account {login} (keyring)\n  - Active account: {active}\n  - Git operations protocol: https\n  - Token: gho_************************************\n  - Token scopes: 'repo', 'read:org'\n\n"));
        } else {
            out.push_str(&format!("  X Failed to log in to github.com account {login} (keyring)\n  - Active account: {active}\n  - The token in keyring is invalid.\n\n"));
        }
    }
    out
}

fn auth_status(scenario: &Value, args: &[String]) -> i32 {
    let mode = scenario["auth"]["mode"].as_str().unwrap_or("json");
    let json_flag = args.iter().any(|a| a == "--json");
    let json_ok = matches!(mode, "json" | "none");
    if json_flag && !json_ok {
        eprintln!("unknown flag: --json");
        return 1;
    }
    match mode {
        "none" => {
            println!("{}", json!({"hosts": {}}));
            0
        }
        "none_text" => {
            eprintln!("You are not logged into any GitHub hosts. To log in, run: gh auth login");
            1
        }
        "json" => {
            let accounts: Vec<Value> = scenario["auth"]["accounts"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(|a| {
                    json!({
                        "state": a["state"].as_str().unwrap_or("success"),
                        "active": a["active"].as_bool().unwrap_or(false),
                        "host": "github.com",
                        "login": a["login"],
                        "tokenSource": "keyring",
                        "scopes": "repo, read:org",
                        "gitProtocol": "https",
                    })
                })
                .collect();
            println!("{}", json!({"hosts": {"github.com": accounts}}));
            0
        }
        other => {
            // Older versions print the plain text on stderr.
            eprint!("{}", text_status(scenario, other == "old_text"));
            0
        }
    }
}

fn auth_token(scenario: &Value, args: &[String]) -> i32 {
    let user = args
        .iter()
        .position(|a| a == "--user")
        .and_then(|at| args.get(at + 1));
    match user.and_then(|u| scenario["tokens"][u.as_str()].as_str()) {
        Some(token) => {
            println!("{token}");
            0
        }
        None => {
            eprintln!("no oauth token found for github.com account");
            1
        }
    }
}

fn matches_route(route: &Value, path: &str, query: &str, account: Option<&str>) -> bool {
    route["path"].as_str() == Some(path)
        && route.get("query").and_then(Value::as_str).is_none_or(|q| q == query)
        && route
            .get("account")
            .and_then(Value::as_str)
            .is_none_or(|a| Some(a) == account)
}

/// `api --method GET -i ...` with nothing that writes.
fn api_allowed(args: &[String]) -> bool {
    args.windows(2).any(|w| w[0] == "--method" && w[1] == "GET")
        && args.iter().any(|a| a == "-i")
        && !args
            .iter()
            .any(|a| matches!(a.as_str(), "-X" | "-f" | "-F" | "--input" | "--paginate"))
}

fn api(scenario: &Value, args: &[String], write: bool, body: Option<Value>) -> i32 {
    // api --method GET -i -H <header> <path>
    let path_arg = args.last().cloned().unwrap_or_default();
    if !write && !api_allowed(args) {
        eprintln!("fake gh: refused api call");
        return 2;
    }
    let account = token_account(scenario);
    if std::env::var_os("GH_TOKEN").is_none() {
        eprintln!("To get started with GitHub CLI, please run:  gh auth login\nAlternatively, populate the GH_TOKEN environment variable with a GitHub API authentication token.");
        return 4;
    }
    let token = std::env::var("GH_TOKEN").unwrap_or_default();
    if let (Some(file), Some(account)) = (env("FAKE_GH_STATE"), account.as_deref()) {
        let value_of = |flag: &str| args.windows(2).find(|w| w[0] == flag).map(|w| w[1].as_str());
        let inm = args
            .windows(2)
            .filter(|w| w[0] == "-H")
            .find_map(|w| w[1].to_ascii_lowercase().starts_with("if-none-match:").then(|| w[1][14..].trim()));
        match gh_state::handle(&file, account, value_of("--method").unwrap_or("GET"), &path_arg, inm, body.as_ref()) {
            Some(answer @ (gh_state::Outcome::Resp(..) | gh_state::Outcome::Slow(..))) => {
                let (status, headers, text) = match answer {
                    gh_state::Outcome::Slow(status, headers, text) => {
                        std::thread::sleep(Duration::from_secs(4));
                        (status, headers, text)
                    }
                    gh_state::Outcome::Resp(status, headers, text) => (status, headers, text),
                    _ => unreachable!(),
                };
                let message = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["message"].as_str().map(String::from));
                return emit(status, &headers, &text, message.as_deref().unwrap_or("error"));
            }
            Some(gh_state::Outcome::Unreachable) => {
                eprintln!("error connecting to api.github.com: i/o timeout");
                return 1;
            }
            Some(gh_state::Outcome::Hang) => {
                std::thread::sleep(Duration::from_secs(60));
                return 1;
            }
            None => {}
        }
    }
    let (path, query) = path_arg.split_once('?').unwrap_or((path_arg.as_str(), ""));
    let routes = scenario["routes"].as_array().cloned().unwrap_or_default();
    let route = if account.is_none() {
        json!({"status": 401, "body": {"message": "Bad credentials"}})
    } else {
        routes
            .iter()
            .find(|r| matches_route(r, path, query, account.as_deref()))
            .cloned()
            .unwrap_or_else(|| json!({"status": 404, "body": {"message": "Not Found"}}))
    };
    if let Some(ms) = route["delay_ms"].as_u64() {
        std::thread::sleep(Duration::from_millis(ms));
    }
    if route["hang_with_child"].as_bool() == Some(true) {
        std::thread::sleep(Duration::from_millis(300));
        if let (Ok(me), Some(file)) = (std::env::current_exe(), file_for("FAKE_GH_HEARTBEAT", "fake-gh-heartbeat.txt")) {
            // The child shares our pipes, as a real helper process would.
            let _ = std::process::Command::new(me).arg(HEARTBEAT_ARG).arg(file).spawn();
        }
        std::thread::sleep(Duration::from_secs(60));
        return 0;
    }
    let status = route["status"].as_u64().unwrap_or(200);
    let mut headers: Vec<(String, String)> = route["headers"]
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
                .collect()
        })
        .unwrap_or_default();
    let body = if route["endless_pages"].as_bool() == Some(true) {
        let page: u64 = query
            .split('&')
            .find_map(|pair| pair.strip_prefix("page="))
            .and_then(|p| p.parse().ok())
            .unwrap_or(1);
        headers.push((
            "Link".into(),
            format!("<https://api.github.com/{path}?per_page=1&page={}>; rel=\"next\"", page + 1),
        ));
        json!([{ "page": page }]).to_string()
    } else if let Some(bytes) = route["huge_bytes"].as_u64() {
        format!("[\"{}\"]", "x".repeat(bytes as usize))
    } else if let Some(text) = route["body_text"].as_str() {
        text.to_string()
    } else {
        route["body"].to_string()
    }
    .replace("{TOKEN}", &token);
    emit(status, &headers, &body, route["body"]["message"].as_str().unwrap_or("error"))
}

/// Status line, headers and body on stdout, like `gh api -i`; exit 1 (and a message on
/// stderr) from status 400.
fn emit(status: u64, headers: &[(String, String)], body: &str, message: &str) -> i32 {
    let mut out = format!("HTTP/2.0 {status} {}\r\n", reason(status));
    for (key, value) in headers {
        out.push_str(&format!("{key}: {value}\r\n"));
    }
    out.push_str("\r\n");
    let stdout = std::io::stdout();
    let mut stdout = stdout.lock();
    let _ = stdout.write_all(out.as_bytes());
    for chunk in body.as_bytes().chunks(64 * 1024) {
        if stdout.write_all(chunk).is_err() {
            break;
        }
    }
    let _ = stdout.flush();
    if status >= 400 {
        eprintln!("gh: {message} (HTTP {status})");
        1
    } else {
        0
    }
}

/// The JSON object on stdin (at most 1 MiB), and its raw text.
fn read_body() -> (Option<String>, Option<Value>) {
    use std::io::Read;
    let mut raw = Vec::new();
    let _ = std::io::stdin().take(1 << 20 | 1).read_to_end(&mut raw);
    let text = (raw.len() <= 1 << 20).then(|| String::from_utf8(raw).ok()).flatten();
    let value = text.as_deref().and_then(|t| serde_json::from_str::<Value>(t).ok()).filter(Value::is_object);
    (text, value)
}

/// The program: returns the exit code.
pub fn main_exit() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `--dump-scenario <name>` prints a ready-made scenario, so a test script can write it.
    if args.first().map(String::as_str) == Some("--dump-scenario") {
        return match args.get(1).and_then(|name| scenarios::named(name)) {
            Some(scenario) => {
                println!("{scenario}");
                0
            }
            None => 2,
        };
    }
    if args.first().map(String::as_str) == Some("--dump-state-example") {
        println!("{}", gh_state::example());
        return 0;
    }
    if args.first().map(String::as_str) == Some(HEARTBEAT_ARG) {
        return args.get(1).map_or(2, |file| heartbeat(file));
    }
    let scenario: Value = file_for("FAKE_GH_SCENARIO", "fake-gh-scenario.json")
        .and_then(|file| std::fs::read_to_string(PathBuf::from(file)).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null);
    let strs: Vec<&str> = args.iter().map(String::as_str).collect();
    // A write needs the stateful mode, the exact command shape and a JSON object on stdin.
    let call = env("FAKE_GH_STATE").and_then(|_| gh_state::parse_write(&args));
    let (body_text, body) = if call.as_ref().is_some_and(|c| c.has_body) { read_body() } else { (None, None) };
    let write = call.as_ref().is_some_and(|c| c.body_ok(body.as_ref()) && !env("FAKE_GH_STATE").is_some_and(|file| c.changes_a_pull(&file)));
    let known = matches!(
        strs.as_slice(),
        ["--version"] | ["auth", "status", ..] | ["auth", "token", ..]
    ) || (strs.first() == Some(&"api") && (api_allowed(&args) || write));
    let mut extra = json!({});
    if strs.first() == Some(&"api") {
        let method = args.windows(2).find(|w| w[0] == "--method").map(|w| w[1].clone());
        extra = json!({"method": method, "path": args.last(), "account": token_account(&scenario)});
        if call.is_some() {
            extra["body"] = json!(body_text);
        }
    }
    log_call(&args, token_account(&scenario).as_deref(), !known, extra);
    if scenario.is_null() {
        eprintln!("fake gh: FAKE_GH_SCENARIO is missing or unreadable");
        return 3;
    }
    match strs.as_slice() {
        ["--version"] => {
            println!(
                "{}\nhttps://github.com/cli/cli/releases/tag/v2.62.0",
                scenario["version"].as_str().unwrap_or("gh version 2.62.0 (2025-01-01)")
            );
            0
        }
        ["auth", "status", ..] => auth_status(&scenario, &args),
        ["auth", "token", ..] => auth_token(&scenario, &args),
        ["api", ..] => api(&scenario, &args, write, body),
        _ => {
            eprintln!("fake gh: refused command");
            2
        }
    }
}

/// Ready-made scenarios. Tokens are made-up strings.
pub mod scenarios {
    use serde_json::{Value, json};

    pub const ALICE_TOKEN: &str = "ghp_alice_fake_token_0001";
    pub const BOB_TOKEN: &str = "ghp_bob_fake_token_0002";

    fn perms(admin: bool, maintain: bool, push: bool, triage: bool) -> Value {
        json!({"admin": admin, "maintain": maintain, "push": push, "triage": triage, "pull": true})
    }

    fn repo(full: &str, private: bool, role: &str, permissions: Value) -> Value {
        let (owner, name) = full.split_once('/').unwrap();
        json!({
            "full_name": full, "name": name, "owner": {"login": owner},
            "private": private, "visibility": if private { "private" } else { "public" },
            "role_name": role, "permissions": permissions, "default_branch": "main"
        })
    }

    pub fn alice_repos() -> Vec<Value> {
        vec![
            repo("alice/notes", false, "admin", perms(true, true, true, true)),
            repo("acme/api", true, "admin", perms(true, true, true, true)),
            repo("acme/web", true, "write", perms(false, false, true, true)),
            repo("globex/docs", true, "triage", perms(false, false, false, true)),
            repo("other/lib", false, "read", perms(false, false, false, false)),
        ]
    }

    fn route(path: &str, status: u64, body: Value) -> Value {
        json!({"path": path, "status": status, "body": body})
    }

    fn error(name: &str, status: u64, message: &str) -> Value {
        route(&format!("repos/e/{name}"), status, json!({"message": message}))
    }

    /// Two accounts on github.com (alice active, bob not), organizations, repositories with
    /// every role, three pages, and one route per failure under `repos/e/`.
    pub fn standard() -> Value {
        let all = alice_repos();
        let routes = vec![
            json!({"account": "alice", "path": "user", "status": 200,
                   "headers": {"ETag": "W/\"etag-alice\""}, "body": {"login": "alice"}}),
            json!({"account": "bob", "path": "user", "status": 200,
                   "headers": {"ETag": "W/\"etag-bob\""}, "body": {"login": "bob"}}),
            json!({"account": "alice", "path": "user/orgs", "status": 200,
                   "body": [{"login": "acme"}, {"login": "globex"}]}),
            json!({"account": "alice", "path": "user/memberships/orgs", "status": 200, "body": [
                {"role": "admin", "state": "active", "organization": {"login": "acme"}},
                {"role": "member", "state": "active", "organization": {"login": "globex"}}]}),
            json!({"account": "bob", "path": "user/memberships/orgs", "status": 200, "body": []}),
            json!({"account": "alice", "path": "user/repos", "query": "per_page=2", "status": 200,
                   "headers": {"Link": "<https://api.github.com/user/repos?per_page=2&page=2>; rel=\"next\""},
                   "body": all[0..2]}),
            json!({"account": "alice", "path": "user/repos", "query": "per_page=2&page=2", "status": 200,
                   "headers": {"Link": "<https://api.github.com/user/repos?per_page=2&page=3>; rel=\"next\""},
                   "body": all[2..4]}),
            json!({"account": "alice", "path": "user/repos", "query": "per_page=2&page=3", "status": 200,
                   "body": all[4..5]}),
            json!({"account": "alice", "path": "user/repos", "status": 200, "body": all}),
            json!({"account": "alice", "path": "orgs/acme/repos", "query": "per_page=1", "status": 200,
                   "headers": {"Link": "<https://api.github.com/organizations/42/repos?per_page=1&page=2>; rel=\"next\""},
                   "body": [repo("acme/a-admin", true, "admin", perms(true, true, true, true))]}),
            json!({"account": "alice", "path": "orgs/acme/repos", "query": "per_page=1&page=2", "status": 200,
                   "body": [repo("acme/b-write", true, "write", perms(false, false, true, true))]}),
            json!({"path": "repos/e/badnext", "status": 200,
                   "headers": {"Link": "<https://evil.example/x?page=2>; rel=\"next\""}, "body": [1]}),
            json!({"account": "alice", "path": "orgs/acme/repos", "status": 200, "body": [
                repo("acme/a-admin", true, "admin", perms(true, true, true, true)),
                repo("acme/b-write", true, "write", perms(false, false, true, true)),
                repo("acme/c-triage", false, "triage", perms(false, false, false, true)),
                repo("acme/d-read", false, "read", perms(false, false, false, false))]}),
            error("401", 401, "Bad credentials"),
            error("403-oauth", 403, "Although you appear to have the correct authorization credentials, the `acme` organization has enabled OAuth App access restrictions, meaning that data access to third-parties is limited."),
            error("403-sso", 403, "Resource protected by organization SAML enforcement. You must grant your Personal Access token access to this organization."),
            error("403-plain", 403, "Resource not accessible by integration"),
            error("404", 404, "Not Found"),
            error("500", 500, "Server Error"),
            error("503", 503, "Service Unavailable"),
            json!({"path": "repos/e/403-rate", "status": 403, "headers": {"Retry-After": "30"},
                   "body": {"message": "You have exceeded a secondary rate limit."}}),
            json!({"path": "repos/e/403-echo", "status": 403,
                   "body": {"message": "Token {TOKEN} is blocked by the acme OAuth App access restrictions."}}),
            json!({"path": "repos/e/slow", "status": 200, "delay_ms": 3000, "body": {"slow": true}}),
            json!({"path": "repos/e/invalid", "status": 200, "body_text": "{not json"}),
            json!({"path": "repos/e/huge", "status": 200, "huge_bytes": 5_000_000}),
            json!({"path": "repos/e/hang-child", "status": 200, "hang_with_child": true}),
            json!({"path": "repos/e/endless", "status": 200, "endless_pages": true}),
        ];
        json!({
            "version": "gh version 2.62.0 (2025-01-01)",
            "auth": {"mode": "json", "accounts": [
                {"login": "alice", "active": true, "state": "success"},
                {"login": "bob", "active": false, "state": "success"}]},
            "tokens": {"alice": ALICE_TOKEN, "bob": BOB_TOKEN},
            "routes": routes,
        })
    }

    /// Nobody signed in, JSON form of `auth status`.
    pub fn not_signed_in() -> Value {
        json!({"auth": {"mode": "none", "accounts": []}, "tokens": {}, "routes": []})
    }

    /// Nobody signed in, from a CLI without `--json` (plain text, exit 1).
    pub fn not_signed_in_text() -> Value {
        json!({"auth": {"mode": "none_text", "accounts": []}, "tokens": {}, "routes": []})
    }

    /// The standard scenario with another `auth status` form (`text` or `old_text`).
    pub fn with_auth_mode(mode: &str) -> Value {
        let mut scenario = standard();
        scenario["auth"]["mode"] = json!(mode);
        scenario
    }

    fn with_routes_first(mut scenario: Value, first: Vec<Value>) -> Value {
        let mut routes = first;
        routes.extend(scenario["routes"].as_array().cloned().unwrap_or_default());
        scenario["routes"] = Value::Array(routes);
        scenario
    }

    fn repo_route(account: &str, full: &str, private: bool, role: &str, permissions: Value) -> Value {
        json!({"account": account, "path": format!("repos/{full}"), "status": 200,
               "body": repo(full, private, role, permissions)})
    }

    /// The standard scenario with what the workbench pages need: organization `acme` with
    /// four repositories of different roles (one public), a single-repository answer for
    /// each, a board repository, an organization `globex` whose list never ends, and
    /// repositories for bob.
    pub fn workbench() -> Value {
        let all = perms(true, true, true, true);
        let acme = vec![
            repo("acme/api", true, "admin", all.clone()),
            repo("acme/web", true, "write", perms(false, false, true, true)),
            repo("acme/handbook", true, "triage", perms(false, false, false, true)),
            repo("acme/oss-site", false, "read", perms(false, false, false, false)),
        ];
        let mut first = vec![json!({"account": "alice", "path": "orgs/acme/repos", "status": 200, "body": acme})];
        first.push(repo_route("alice", "acme/api", true, "admin", all.clone()));
        first.push(repo_route("alice", "acme/web", true, "write", perms(false, false, true, true)));
        first.push(repo_route("alice", "acme/handbook", true, "triage", perms(false, false, false, true)));
        first.push(repo_route("alice", "acme/oss-site", false, "read", perms(false, false, false, false)));
        first.push(repo_route("alice", "acme/board", true, "write", perms(false, false, true, true)));
        first.push(json!({"account": "alice", "path": "orgs/globex/repos", "status": 200, "endless_pages": true}));
        first.push(json!({"account": "bob", "path": "user/repos", "status": 200,
                          "body": [repo("bob/tools", false, "admin", all.clone()), repo("bob/site", true, "admin", all)]}));
        with_routes_first(standard(), first)
    }

    /// `workbench` where an organization restricts the sign-in when its list is asked for.
    pub fn restricted() -> Value {
        with_routes_first(workbench(), vec![error_for("acme")])
    }

    fn error_for(org: &str) -> Value {
        json!({"account": "alice", "path": format!("orgs/{org}/repos"), "status": 403,
               "body": {"message": format!("Although you appear to have the correct authorization credentials, the `{org}` organization has enabled OAuth App access restrictions, meaning that data access to third-parties is limited.")}})
    }

    /// `workbench` where the list of `acme` takes eight seconds.
    pub fn slow() -> Value {
        let mut scenario = workbench();
        let first = scenario["routes"][0].clone();
        let mut slow = first;
        slow["delay_ms"] = json!(8000);
        scenario["routes"][0] = slow;
        scenario
    }

    /// A ready-made scenario by name, for `commit-bird-fake-gh --dump-scenario`.
    pub fn named(name: &str) -> Option<Value> {
        Some(match name {
            "standard" => standard(),
            "workbench" => workbench(),
            "not_signed_in" => not_signed_in(),
            "restricted" => restricted(),
            "slow" => slow(),
            _ => return None,
        })
    }

    /// A second account whose sign-in failed.
    pub fn broken_account() -> Value {
        let mut scenario = standard();
        scenario["auth"]["accounts"][1]["state"] = json!("error");
        scenario
    }
}
