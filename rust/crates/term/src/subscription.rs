//! No token files, raw responses or account identifiers leave this probe.
use super::{Cancel, Cli, Job, Running, environment};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

fn claude(value: &Value, now: i64) -> bool {
    let current = match value.get("loginExpiresAt") {
        None | Some(Value::Null) => true,
        Some(Value::String(date)) => chrono::DateTime::parse_from_rfc3339(date)
            .is_ok_and(|expiry| expiry.timestamp_millis() > now),
        Some(n) => n.as_i64().is_some_and(|expiry| expiry > now),
    };
    current
        && value["loggedIn"] == true
        && value["authMethod"] == "claude.ai"
        && matches!(value["subscriptionType"].as_str(), Some("pro" | "max"))
}

fn codex(account: &Value, limits: &Value) -> bool {
    let plan = &account["account"]["planType"];
    account["requiresOpenaiAuth"] == true
        && account["account"]["type"] == "chatgpt"
        && matches!(plan.as_str(), Some("plus" | "pro" | "proLite" | "prolite" | "go"))
        && limits["rateLimits"]["planType"] == *plan
}

// app-server is a persistent JSONL service. Keep stdin open for its replies,
// and drop its entire process group on EOF, timeout or malformed responses.
fn account(job: Job<'_>) -> Option<bool> {
    let mut command = job.command();
    command.stderr(Stdio::null());
    let mut process = Running::start(command).ok()?;
    let mut input = process.child.stdin.take()?;
    let output = process.child.stdout.take()?;
    let (send, recv) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut lines = BufReader::new(output.take(256 * 1024)).lines();
        let mut request = |id: u32, method: &str, params: Value| -> Option<Value> {
            if id == 2 {
                writeln!(input, "{}", json!({"method":"initialized"})).ok()?;
            }
            writeln!(
                input,
                "{}",
                json!({"id":id,"method":method,"params":params})
            )
            .ok()?;
            for line in lines.by_ref() {
                let value: Value = serde_json::from_str(&line.ok()?).ok()?;
                if value["id"] == id {
                    return value.get("result").cloned();
                }
            }
            None
        };
        let ok = (|| {
            request(
                1,
                "initialize",
                json!({"clientInfo":{"name":"commit_bird","version":env!("CARGO_PKG_VERSION")}}),
            )?;
            let user = request(2, "account/read", json!({"refreshToken":true}))?;
            if user["account"]["type"] != "chatgpt" {
                return None;
            }
            let limits = request(3, "account/rateLimits/read", json!({}))?;
            Some(codex(&user, &limits))
        })();
        let _ = send.send(ok);
    });
    recv.recv_timeout(job.timeout).ok().flatten()
}

/// Run on a worker, once per app-initiated coding action, never in the render loop.
pub fn verify_subscription(cli: &Path, kind: Cli, cwd: &Path) -> Result<(), String> {
    let args = match kind {
        Cli::ClaudeCode => vec!["auth", "status"],
        Cli::Codex => vec!["app-server", "--listen", "stdio://"],
    };
    let job = Job {
        cli,
        cwd,
        args: args.into_iter().map(Into::into).collect(),
        timeout: Duration::from_secs(15),
        output_limit: 64 * 1024,
        input: (kind == Cli::Codex).then(Vec::new),
        without: std::env::vars_os()
            .map(|(n, _)| n)
            .filter(|n| environment::alternate_auth(n))
            .collect(),
    };
    let valid = match kind {
        Cli::ClaudeCode => job
            .execute(&Cancel::new())
            .ok()
            .filter(|o| o.success)
            .and_then(|o| serde_json::from_slice(&o.stdout).ok())
            .is_some_and(|v| claude(&v, chrono::Utc::now().timestamp_millis())),
        Cli::Codex => account(job) == Some(true),
    };
    if valid {
        return Ok(());
    }
    let how = match kind {
        Cli::Codex => "Run codex login with your paid ChatGPT account",
        Cli::ClaudeCode => "Run claude auth login with your Claude Pro or Max account",
    };
    Err(format!(
        "Could not verify a personal {} subscription. {how}, check your connection and retry. API keys cannot unlock coding.",
        kind.name()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_accepts_both_pro_lite_spellings_only_with_matching_limits() {
        for plan in ["prolite", "proLite"] {
            let user = json!({"account":{"type":"chatgpt","planType":plan},"requiresOpenaiAuth":true});
            assert!(codex(&user, &json!({"rateLimits":{"planType":plan}})));
            assert!(!codex(&user, &json!({"rateLimits":{"planType":"plus"}})));
            assert!(!codex(&user, &Value::Null));
        }
    }

    #[test]
    fn requires_personal_login_and_current_plan() {
        let mut user =
            json!({"account":{"type":"chatgpt","planType":"plus"},"requiresOpenaiAuth":true});
        let limits = json!({"rateLimits":{"planType":"plus"}});
        assert!(codex(&user, &limits));
        assert!(!codex(&user, &Value::Null));
        user["account"]["type"] = json!("apiKey");
        assert!(!codex(&user, &limits));
        for plan in ["free", "unknown", "enterprise"] {
            user["account"] = json!({"type":"chatgpt","planType":plan});
            assert!(!codex(&user, &json!({"rateLimits":{"planType":plan}})));
        }
        let mut status = json!({"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"max"});
        assert!(claude(&status, 1));
        status["loginExpiresAt"] = json!("2000-01-01T00:00:00Z");
        assert!(!claude(&status, 1700000000000));
        status["loginExpiresAt"] = json!(null);
        status["authMethod"] = json!("api_key");
        assert!(!claude(&status, 1));
        assert!(!claude(&Value::Null, 1));
        for method in ["oauth_token", "api_key_helper", "third_party", "none"] {
            status["authMethod"] = json!(method);
            assert!(!claude(&status, 1));
        }
        status["authMethod"] = json!("claude.ai");
        status["subscriptionType"] = json!("free");
        assert!(!claude(&status, 1));
    }
}
