//! Reading what the GitHub CLI printed. Pure text in, values out.

use serde_json::Value;

use super::Account;
use super::error::{GhError, redact};
use super::validate::Login;

const HOST: &str = "github.com";

/// The accounts of github.com from `gh auth status --json hosts`.
pub(super) fn accounts_from_json(text: &str) -> Result<Vec<Account>, GhError> {
    let value: Value = serde_json::from_str(text.trim()).map_err(|_| GhError::Unreadable)?;
    let hosts = value
        .get("hosts")
        .and_then(Value::as_object)
        .ok_or(GhError::Unreadable)?;
    let Some(list) = hosts.get(HOST).and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    Ok(list
        .iter()
        .filter_map(|entry| {
            let login = entry.get("login").and_then(Value::as_str)?;
            Login::new(login).ok()?;
            Some(Account {
                login: login.to_string(),
                active: entry.get("active").and_then(Value::as_bool).unwrap_or(false),
                usable: entry.get("state").and_then(Value::as_str) == Some("success"),
            })
        })
        .collect())
}

/// The accounts of github.com from the plain text of `gh auth status`, both the newer
/// form ("Logged in to github.com account alice (keyring)" with an "Active account" line)
/// and the older one ("Logged in to github.com as alice (oauth_token)").
pub(super) fn accounts_from_text(text: &str) -> Vec<Account> {
    let mut accounts: Vec<Account> = Vec::new();
    let mut said_active = false;
    for line in text.lines() {
        let line = line.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        // A failed account is marked with a lone X.
        let line = line.strip_prefix("X ").unwrap_or(line);
        let lower = line.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("active account:") {
            if let Some(last) = accounts.last_mut() {
                last.active = value.trim() == "true";
                said_active = true;
            }
            continue;
        }
        let (usable, skip) = if lower.starts_with("logged in to ") {
            (true, "logged in to ".len())
        } else if lower.starts_with("failed to log in to ") {
            (false, "failed to log in to ".len())
        } else {
            continue;
        };
        let mut words = line[skip..].split_whitespace();
        let host = words.next().unwrap_or("");
        let marker = words.next().unwrap_or("");
        let login = words.next().unwrap_or("");
        if host.eq_ignore_ascii_case(HOST) && matches!(marker, "account" | "as") && Login::new(login).is_ok() {
            accounts.push(Account { login: login.to_string(), active: false, usable });
        }
    }
    // The older form has no "Active account" line: a single account is the active one.
    if !said_active && accounts.len() == 1 {
        accounts[0].active = true;
    }
    accounts
}

/// The pieces of `gh api -i` output.
pub(super) struct Http {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Http {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// Splits `HTTP/2.0 200 OK`, the headers, a blank line and the body. `None` when the text
/// does not start with a status line.
pub(super) fn parse_http(text: &str) -> Option<Http> {
    let text = text.trim_start_matches('\u{feff}');
    let (head, body) = match text.find("\r\n\r\n") {
        Some(at) => (&text[..at], &text[at + 4..]),
        None => match text.find("\n\n") {
            Some(at) => (&text[..at], &text[at + 2..]),
            None => (text, ""),
        },
    };
    let mut lines = head.lines();
    let first = lines.next()?;
    let mut words = first.split_whitespace();
    if !words.next()?.starts_with("HTTP/") {
        return None;
    }
    let status: u16 = words.next()?.parse().ok()?;
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.trim().to_string(), value.trim().to_string()))
        .collect();
    Some(Http { status, headers, body: body.to_string() })
}

/// The URL of the `rel="next"` entry of a `Link` header.
pub(super) fn next_link(link: &str) -> Option<&str> {
    link.split(',').find_map(|part| {
        let (url, rel) = part.split_once(';')?;
        let rel = rel.replace(' ', "");
        if !rel.contains("rel=\"next\"") {
            return None;
        }
        url.trim().strip_prefix('<')?.strip_suffix('>')
    })
}

fn message_of(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_default()
}

fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The error for a response that is not a success. `secret` is the token that was used.
pub(super) fn error_for(http: &Http, secret: &str) -> Option<GhError> {
    let status = http.status;
    if (200..300).contains(&status) {
        return None;
    }
    let message = message_of(&http.body);
    let lower = message.to_ascii_lowercase();
    let limited = http.header("x-ratelimit-remaining") == Some("0")
        || http.header("retry-after").is_some()
        || lower.contains("rate limit");
    Some(match status {
        401 => GhError::Expired,
        429 => rate_limited(http),
        403 if limited => rate_limited(http),
        403 if ["restrict", "saml", "sso", "single sign", "third-party", "enforce", "authorize"]
            .iter()
            .any(|word| lower.contains(word)) =>
        {
            GhError::Restricted { message: redact(&message, &[secret]) }
        }
        403 | 404 => GhError::NoAccess,
        500..=599 => GhError::Unreachable,
        _ => GhError::Unreadable,
    })
}

fn rate_limited(http: &Http) -> GhError {
    let retry = http.header("retry-after").and_then(|v| v.trim().parse::<u64>().ok());
    let reset = http
        .header("x-ratelimit-reset")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|at| at.saturating_sub(now_seconds()));
    GhError::RateLimited { seconds: retry.or(reset).unwrap_or(60).clamp(1, 3600) }
}

/// What a failed call with no HTTP answer says about the cause, from the CLI's own words.
pub(super) fn error_from_stderr(stderr: &str) -> GhError {
    let lower = stderr.to_ascii_lowercase();
    if lower.contains("gh auth login") || lower.contains("not logged in") || lower.contains("no oauth token") {
        GhError::NotSignedIn
    } else if ["error connecting", "dial tcp", "no such host", "timeout", "connection refused", "network"]
        .iter()
        .any(|word| lower.contains(word))
    {
        GhError::Unreachable
    } else {
        GhError::Unreadable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_accounts() {
        let text = r#"{"hosts":{"github.com":[
            {"state":"success","active":true,"host":"github.com","login":"alice","tokenSource":"keyring"},
            {"state":"error","active":false,"host":"github.com","login":"bob"},
            {"state":"success","active":false,"login":"bad login"}],
          "ghe.example.com":[{"state":"success","active":true,"login":"carol"}]}}"#;
        let accounts = accounts_from_json(text).unwrap();
        assert_eq!(
            accounts,
            vec![
                Account { login: "alice".into(), active: true, usable: true },
                Account { login: "bob".into(), active: false, usable: false },
            ]
        );
        assert!(accounts_from_json(r#"{"hosts":{}}"#).unwrap().is_empty());
        assert_eq!(accounts_from_json("nope"), Err(GhError::Unreadable));
        assert_eq!(accounts_from_json("{}"), Err(GhError::Unreadable));
    }

    #[test]
    fn text_accounts_new_and_old_forms() {
        let new = "github.com\n  \u{2713} Logged in to github.com account alice (keyring)\n  - Active account: true\n  - Git operations protocol: https\n  - Token: gho_************\n\n  \u{2713} Logged in to github.com account bob (keyring)\n  - Active account: false\n\n  X Failed to log in to github.com account carol (keyring)\n  - Active account: false\n";
        let accounts = accounts_from_text(new);
        let summary: Vec<_> = accounts.iter().map(|a| (a.login.as_str(), a.active, a.usable)).collect();
        assert_eq!(summary, [("alice", true, true), ("bob", false, true), ("carol", false, false)]);
        let old = "github.com\n  \u{2713} Logged in to github.com as alice (oauth_token)\n  \u{2713} Git operations for github.com configured to use https protocol.\n  \u{2713} Token: *******************\n";
        let summary: Vec<_> = accounts_from_text(old).iter().map(|a| (a.login.clone(), a.active, a.usable)).collect();
        assert_eq!(summary, [("alice".to_string(), true, true)]);
        let other_host = "ghe.example.com\n  \u{2713} Logged in to ghe.example.com account dan (keyring)\n";
        assert!(accounts_from_text(other_host).is_empty());
        assert!(accounts_from_text("You are not logged into any GitHub hosts. To log in, run: gh auth login").is_empty());
    }

    #[test]
    fn http_split() {
        let text = "HTTP/2.0 200 OK\r\nEtag: W/\"abc\"\r\nLink: <https://api.github.com/user/repos?page=2>; rel=\"next\", <https://api.github.com/user/repos?page=9>; rel=\"last\"\r\n\r\n[1,2]";
        let http = parse_http(text).unwrap();
        assert_eq!(http.status, 200);
        assert_eq!(http.header("ETAG"), Some("W/\"abc\""));
        assert_eq!(http.body, "[1,2]");
        assert_eq!(next_link(http.header("link").unwrap()), Some("https://api.github.com/user/repos?page=2"));
        assert_eq!(next_link("<https://x/y>; rel=\"last\""), None);
        assert_eq!(parse_http("HTTP/1.1 404 Not Found\n\n{}").unwrap().status, 404);
        assert!(parse_http("[1,2]").is_none());
        assert!(parse_http("").is_none());
    }

    fn http(status: u16, headers: &[(&str, &str)], body: &str) -> Http {
        Http {
            status,
            headers: headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            body: body.into(),
        }
    }

    #[test]
    fn statuses_become_errors() {
        assert_eq!(error_for(&http(200, &[], "[]"), "x"), None);
        assert_eq!(error_for(&http(401, &[], r#"{"message":"Bad credentials"}"#), "x"), Some(GhError::Expired));
        assert_eq!(error_for(&http(404, &[], "{}"), "x"), Some(GhError::NoAccess));
        assert_eq!(error_for(&http(403, &[], r#"{"message":"Resource not accessible"}"#), "x"), Some(GhError::NoAccess));
        assert_eq!(error_for(&http(502, &[], ""), "x"), Some(GhError::Unreachable));
        assert_eq!(error_for(&http(301, &[], ""), "x"), Some(GhError::Unreadable));
        let oauth = r#"{"message":"Although you appear to have the correct authorization credentials, the `acme` organization has enabled OAuth App access restrictions."}"#;
        assert!(matches!(error_for(&http(403, &[], oauth), "x"), Some(GhError::Restricted { message }) if message.contains("OAuth App access restrictions")));
        let sso = r#"{"message":"Resource protected by organization SAML enforcement. You must grant your token access."}"#;
        assert!(matches!(error_for(&http(403, &[], sso), "x"), Some(GhError::Restricted { .. })));
        let limit = r#"{"message":"API rate limit exceeded"}"#;
        assert_eq!(error_for(&http(403, &[("Retry-After", "17")], limit), "x"), Some(GhError::RateLimited { seconds: 17 }));
        assert_eq!(error_for(&http(429, &[], "{}"), "x"), Some(GhError::RateLimited { seconds: 60 }));
        assert_eq!(error_for(&http(403, &[("X-RateLimit-Remaining", "0")], "{}"), "x"), Some(GhError::RateLimited { seconds: 60 }));
        let reset = (now_seconds() + 120).to_string();
        let GhError::RateLimited { seconds } = error_for(&http(403, &[("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", &reset)], "{}"), "x").unwrap() else { panic!() };
        assert!((100..=120).contains(&seconds));
    }

    #[test]
    fn stderr_without_an_answer() {
        assert_eq!(error_from_stderr("To get started with GitHub CLI, please run:  gh auth login"), GhError::NotSignedIn);
        assert_eq!(error_from_stderr("error connecting to api.github.com"), GhError::Unreachable);
        assert_eq!(error_from_stderr("something odd"), GhError::Unreadable);
    }
}
