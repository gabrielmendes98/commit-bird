//! People in the stateful mode of `commit-bird-fake-gh` (see [`crate::gh`] for the format):
//! organizations with members, teams, a plan and invitations, the users that exist, and the
//! collaborators and invitations of a repository. Only the four writes the app has are
//! answered; every other shape or body is refused before it gets here.

use serde_json::{Value, json};

use crate::gh_state::{Ctx, Resp, ROLES, eq_ci, js, level, msg, paginate, parse_query, qget, repo_key, tick};

/// Whether the people part answers this call.
pub(crate) fn owns(st: &Value, method: &str, seg: &[&str]) -> bool {
    match (method, seg) {
        ("GET", ["users", _]) => st["users"].is_object(),
        ("GET", ["user", "memberships", "orgs", _]) => st["orgs"].is_object(),
        ("GET", ["orgs", org] | ["orgs", org, "members" | "invitations" | "teams"] | ["orgs", org, "members", _]) => org_key(st, org).is_some(),
        ("POST", ["orgs", _, "invitations"]) | ("DELETE", ["orgs", _, "invitations", _]) => true,
        ("GET", ["repos", _, _, "collaborators" | "invitations"]) => true,
        ("PUT", ["repos", _, _, "collaborators", _]) | ("DELETE", ["repos", _, _, "invitations", _]) => true,
        _ => false,
    }
}

/// Whether the JSON body of a people write is exactly what the app may send. Anything else
/// (another role, a permission above Write, a field more) is refused and logged.
pub(crate) fn body_ok(method: &str, path: &str, body: &Value) -> bool {
    let Some(map) = body.as_object() else { return false };
    let seg: Vec<&str> = path.split('/').collect();
    let keys = |allowed: &[&str]| map.keys().all(|k| allowed.contains(&k.as_str())) && map.len() == allowed.len();
    let positive = |v: &Value| v.as_u64().is_some_and(|n| n > 0);
    match (method, seg.as_slice()) {
        ("POST", ["orgs", _, "invitations"]) => {
            let who = (keys(&["invitee_id", "role", "team_ids"]) && positive(&body["invitee_id"])) || (keys(&["email", "role", "team_ids"]) && body["email"].as_str().is_some_and(|e| e.contains('@')));
            who && body["role"] == "direct_member" && body["team_ids"].as_array().is_some_and(|t| t.len() <= 1 && t.iter().all(positive))
        }
        ("PUT", ["repos", _, _, "collaborators", _]) => keys(&["permission"]) && matches!(body["permission"].as_str(), Some("pull" | "triage" | "push")),
        _ => true,
    }
}

fn org_key(st: &Value, org: &str) -> Option<String> {
    st["orgs"].as_object()?.keys().find(|k| k.eq_ignore_ascii_case(org)).cloned()
}

/// The entry of a JSON object under a key without case: its own spelling and value.
fn entry<'a>(map: &'a Value, key: &str) -> Option<(&'a String, &'a Value)> {
    map.as_object()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(key))
}

fn user_id(st: &Value, login: &str) -> Value {
    entry(&st["users"], login).map_or(json!(0), |(_, u)| u["id"].clone())
}

/// 403 with the headers GitHub sends when the sign-in lacks a scope.
pub(crate) fn scope_missing(granted: &str) -> Resp {
    let headers = vec![("X-OAuth-Scopes".into(), granted.into()), ("X-Accepted-OAuth-Scopes".into(), "admin:org".into())];
    (403, headers, json!({"message": "You must be an admin of this organization with the right scope."}).to_string())
}

/// 422 as GitHub answers an invitation of a member.
pub(crate) fn already_member() -> Resp {
    js(422, json!({"message": "Validation Failed", "errors": [{"resource": "OrganizationInvitation", "code": "unprocessable", "field": "data", "message": "Invitee is already a part of this organization"}]}))
}

fn no_content() -> Resp {
    (204, vec![], String::new())
}

/// Read and write of one organization: `None` when the account may not do it.
fn scope_of(st: &Value, account: &str) -> Option<String> {
    let granted = st["scopes"][account].as_str()?;
    (!granted.split(',').any(|s| s.trim() == "admin:org")).then(|| granted.to_string())
}

fn org_invitation_json(i: &Value) -> Value {
    json!({"id": i["id"], "login": i["login"], "email": i["email"], "role": i["role"], "created_at": i["created_at"], "inviter": {"login": i["inviter"]}, "team_count": i["team_ids"].as_array().map_or(0, Vec::len)})
}

fn repo_invitation_json(key: &str, i: &Value) -> Value {
    json!({"id": i["id"], "repository": {"full_name": key}, "invitee": if i["login"].is_null() { Value::Null } else { json!({"login": i["login"]}) }, "inviter": {"login": i["inviter"]}, "permissions": i["role"], "created_at": i["created_at"], "expired": i["expired"].as_bool().unwrap_or(false)})
}

/// The next free invitation id of the whole state.
fn next_id(st: &mut Value) -> i64 {
    let id = st["next_invitation"].as_i64().unwrap_or(9001);
    st["next_invitation"] = json!(id + 1);
    id
}

fn list(v: &mut Value) -> &mut Vec<Value> {
    if !v.is_array() {
        *v = json!([]);
    }
    v.as_array_mut().unwrap()
}

/// Takes the invitation with this id out of a list.
fn remove(v: &mut Value, id: &str) -> bool {
    let before = list(v).len();
    list(v).retain(|i| i["id"].to_string() != id);
    list(v).len() < before
}

pub(crate) fn answer(st: &mut Value, method: &str, seg: &[&str], c: &Ctx) -> Resp {
    match seg {
        ["users", login] => match entry(&st["users"], login) {
            Some((name, u)) => js(200, json!({"login": name, "id": u["id"], "type": u["type"].as_str().unwrap_or("User")})),
            None => msg(404, "Not Found"),
        },
        ["user", "memberships", "orgs", org] => {
            let found = org_key(st, org).and_then(|key| entry(&st["orgs"][key.as_str()]["members"], c.account).map(|(_, role)| (key.clone(), role.clone())));
            match found {
                Some((key, role)) => js(200, json!({"state": "active", "role": role, "organization": {"login": key}, "user": {"login": c.account}})),
                None => msg(404, "Not Found"),
            }
        }
        ["orgs", org, rest @ ..] => organization(st, method, org, rest, c),
        ["repos", owner, name, rest @ ..] => repository(st, method, owner, name, rest, c),
        _ => msg(404, "Not Found"),
    }
}

fn organization(st: &mut Value, method: &str, org: &str, rest: &[&str], c: &Ctx) -> Resp {
    let Some(key) = org_key(st, org) else { return msg(404, "Not Found") };
    let key = key.as_str();
    let role = entry(&st["orgs"][key]["members"], c.account).and_then(|(_, r)| r.as_str()).map(str::to_string);
    let owner = role.as_deref() == Some("admin");
    let q = parse_query(c.query);
    let guard = |st: &Value| -> Option<Resp> {
        match (scope_of(st, c.account), owner) {
            (Some(granted), _) => Some(scope_missing(&granted)),
            (None, false) if role.is_none() => Some(msg(404, "Not Found")),
            (None, false) => Some(msg(403, "You must be an owner of this organization.")),
            _ => None,
        }
    };
    match (method, rest) {
        ("GET", []) => {
            let mut out = json!({"login": key, "id": 1, "type": "Organization"});
            let plan = &st["orgs"][key]["plan"];
            if owner && plan.is_object() {
                out["plan"] = plan.clone();
            }
            js(200, out)
        }
        ("GET", ["members"]) => {
            if role.is_none() {
                return msg(404, "Not Found");
            }
            let want = qget(&q, "role").unwrap_or("all");
            let members: Vec<Value> = st["orgs"][key]["members"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(_, r)| want == "all" || r.as_str() == Some(want))
                .map(|(login, _)| json!({"login": login, "id": user_id(st, login), "type": "User"}))
                .collect();
            paginate(members, &q, "members", vec![])
        }
        ("GET", ["members", login]) => match entry(&st["orgs"][key]["members"], login) {
            Some(_) if role.is_some() => no_content(),
            _ => msg(404, "Not Found"),
        },
        ("GET", ["teams"]) => {
            if role.is_none() {
                return msg(404, "Not Found");
            }
            let teams = st["orgs"][key]["teams"].as_array().cloned().unwrap_or_default();
            paginate(teams, &q, "teams", vec![])
        }
        ("GET", ["invitations"]) => {
            if let Some(refused) = guard(st) {
                return refused;
            }
            let all = st["orgs"][key]["invitations"].as_array().into_iter().flatten().map(org_invitation_json).collect();
            paginate(all, &q, "invitations", vec![])
        }
        ("POST", ["invitations"]) => {
            if let Some(refused) = guard(st) {
                return refused;
            }
            let body = c.body.unwrap();
            let email = body["email"].as_str().map(str::to_string);
            let login = match body["invitee_id"].as_u64() {
                Some(id) => match st["users"].as_object().and_then(|u| u.iter().find(|(_, v)| v["id"].as_u64() == Some(id))).map(|(l, _)| l.clone()) {
                    Some(login) => Some(login),
                    None => return msg(422, "Validation Failed"),
                },
                None => None,
            };
            if login.as_deref().is_some_and(|l| entry(&st["orgs"][key]["members"], l).is_some()) {
                return already_member();
            }
            let pending = st["orgs"][key]["invitations"].as_array().cloned().unwrap_or_default();
            if pending.iter().any(|i| login.as_deref().is_some_and(|l| eq_ci(&i["login"], l)) || email.as_deref().is_some_and(|e| eq_ci(&i["email"], e))) {
                return js(422, json!({"message": "Validation Failed", "errors": [{"message": "An invitation is already pending"}]}));
            }
            let known: Vec<u64> = st["orgs"][key]["teams"].as_array().into_iter().flatten().filter_map(|t| t["id"].as_u64()).collect();
            if body["team_ids"].as_array().into_iter().flatten().any(|t| t.as_u64().is_none_or(|t| !known.contains(&t))) {
                return msg(422, "Validation Failed");
            }
            let (id, now) = (next_id(st), tick(st));
            let made = json!({"id": id, "login": login, "email": email, "role": body["role"], "inviter": c.account, "created_at": now, "team_ids": body["team_ids"]});
            list(&mut st["orgs"][key]["invitations"]).push(made.clone());
            js(201, org_invitation_json(&made))
        }
        ("DELETE", ["invitations", id]) => {
            if let Some(refused) = guard(st) {
                return refused;
            }
            if !remove(&mut st["orgs"][key]["invitations"], id) {
                return msg(404, "Not Found");
            }
            tick(st);
            no_content()
        }
        _ => msg(404, "Not Found"),
    }
}

fn repository(st: &mut Value, method: &str, owner: &str, name: &str, rest: &[&str], c: &Ctx) -> Resp {
    let Some(key) = repo_key(st, owner, name) else { return msg(404, "Not Found") };
    let key = key.as_str();
    let Some(lvl) = level(&st["repos"][key], c.account) else { return msg(404, "Not Found") };
    let q = parse_query(c.query);
    let admin = lvl >= 5;
    match (method, rest) {
        ("GET", ["collaborators"]) => {
            if lvl < 3 {
                return msg(403, "Must have push access to view repository collaborators.");
            }
            let people = st["repos"][key]["permissions"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(login, role)| {
                    let at = ROLES.iter().position(|r| Some(*r) == role.as_str()).map_or(1, |i| i + 1);
                    json!({"login": login, "id": user_id(st, login), "type": "User", "role_name": role,
                        "permissions": {"admin": at >= 5, "maintain": at >= 4, "push": at >= 3, "triage": at >= 2, "pull": true}})
                })
                .collect();
            paginate(people, &q, "collaborators", vec![])
        }
        ("GET", ["invitations"]) => {
            if !admin {
                return msg(403, "Must have admin rights to Repository.");
            }
            let all = st["repos"][key]["invitations"].as_array().into_iter().flatten().map(|i| repo_invitation_json(key, i)).collect();
            paginate(all, &q, "invitations", vec![])
        }
        ("PUT", ["collaborators", login]) => {
            if !admin {
                return msg(403, "Must have admin rights to Repository.");
            }
            let login = match entry(&st["users"], login) {
                Some((name, _)) => name.clone(),
                None if st["users"].is_object() => return msg(404, "Not Found"),
                None => login.to_string(),
            };
            if login.eq_ignore_ascii_case(key.split('/').next().unwrap_or("")) {
                return msg(422, "Repository owner cannot be a collaborator");
            }
            let role = match c.body.unwrap()["permission"].as_str() {
                Some("triage") => "triage",
                Some("push") => "write",
                _ => "read",
            };
            let now = tick(st);
            // On someone who has access this changes their permission, as GitHub does.
            let known = entry(&st["repos"][key]["permissions"], &login).map(|(name, _)| name.clone());
            let member = org_key(st, owner).is_some_and(|org| entry(&st["orgs"][org.as_str()]["members"], &login).is_some());
            if let Some(name) = known.or(member.then(|| login.clone())) {
                st["repos"][key]["permissions"][name.as_str()] = json!(role);
                return no_content();
            }
            if let Some(i) = list(&mut st["repos"][key]["invitations"]).iter_mut().find(|i| eq_ci(&i["login"], &login)) {
                i["role"] = json!(role);
                let i = i.clone();
                return js(201, repo_invitation_json(key, &i));
            }
            let made = json!({"id": next_id(st), "login": login, "role": role, "inviter": c.account, "created_at": now});
            list(&mut st["repos"][key]["invitations"]).push(made.clone());
            js(201, repo_invitation_json(key, &made))
        }
        ("DELETE", ["invitations", id]) => {
            if !admin {
                return msg(403, "Must have admin rights to Repository.");
            }
            if !remove(&mut st["repos"][key]["invitations"], id) {
                return msg(404, "Not Found");
            }
            tick(st);
            no_content()
        }
        _ => msg(404, "Not Found"),
    }
}
