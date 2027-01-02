//! Only the refresh credential and account identifier cross restarts, via the native vault.
use crate::profile;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use chrono::{DateTime, Utc};
use commit_bird_core::SecretStore;
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Mutex,
};
use uuid::Uuid;

const OFFLINE: &str =
    "Cannot reach Commit Bird. Check your connection and retry. Your local files are unchanged.";
const SIGN_IN: &str = "Sign in again in Settings → Transcription. If your account is still listed, choose Sign out and restart first.";
const VAULT: &str = "Unlock your system credential store and retry.";
const INVALID: &str = "Unexpected account response. Update Commit Bird and retry.";

const NO_ANSWERS: &str =
    "Included AI answers aren't available yet. Choose your own provider in Settings → AI agent.";
const UPDATE: &str = "Update Commit Bird before signing in again.";
const BUSY: &str = "Too many requests. Wait a minute, then retry.";

fn yes() -> bool {
    true
}
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Access {
    pub id: Uuid,
    pub email: String,
    pub plan: String,
    pub state: String,
    pub remaining_seconds: u64,
    pub included_seconds: u64,
    pub resets_at: DateTime<Utc>,
    pub speech_provider: String,
    #[serde(default = "yes")]
    pub billing_owner: bool,
    /// Missing where the service has no AI answers.
    pub included_answers: Option<u64>,
    pub remaining_answers: Option<u64>,
    pub answer_provider: Option<String>,
}
impl Access {
    /// Why included AI answers are not available.
    pub fn answers_blocked(&self) -> Option<String> {
        if self.state != "active" {
            return Some("Included AI answers are turned off for this account.".into());
        }
        match self.included_answers {
            None => Some(NO_ANSWERS.into()),
            Some(0) => Some("Your plan has no AI answers. Choose a paid plan or your own provider in Settings → AI agent.".into()),
            Some(_) if self.remaining_answers.unwrap_or(0) == 0 => Some(format!(
                "Included AI answers are used up. They reset on {}. See your plan or choose your own provider in Settings → AI agent.",
                self.resets()
            )),
            Some(_) => None,
        }
    }
    pub fn resets(&self) -> String {
        self.resets_at.format("%b %-d (UTC)").to_string()
    }
    /// Why included transcription is not available. A failed payment or a
    /// problem with a personal provider is reported elsewhere.
    pub fn blocked(&self) -> Option<String> {
        if self.state != "active" {
            Some("Included transcription is turned off for this account.".into())
        } else if self.remaining_seconds == 0 {
            Some(format!(
                "Included transcription is used up. It resets on {}.",
                self.resets()
            ))
        } else {
            None
        }
    }
}
/// What the account can buy now and the state of its subscription. The service
/// is updated separately, so every field may be missing.
#[derive(Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Billing {
    pub plans: Vec<String>,
    /// Transcription per billing month for each plan on sale.
    #[serde(rename = "includedSeconds")]
    pub included: std::collections::HashMap<String, u64>,
    /// AI answers per billing month. Empty where the service has none.
    #[serde(rename = "includedAnswers")]
    pub answers: std::collections::HashMap<String, u64>,
    pub manage: bool,
    pub status: Option<String>,
    /// At most one of these is set.
    #[serde(rename = "renewsAt", deserialize_with = "date")]
    pub renews: Option<DateTime<Utc>>,
    #[serde(rename = "endsAt", deserialize_with = "date")]
    pub ends: Option<DateTime<Utc>>,
}
/// An odd date must not hide the plans and Manage billing.
fn date<'de, D: serde::Deserializer<'de>>(raw: D) -> Result<Option<DateTime<Utc>>, D::Error> {
    let raw = serde_json::Value::deserialize(raw)?;
    Ok(raw.as_str().and_then(|s| s.parse().ok()))
}
#[derive(Deserialize)]
pub struct Session {
    pub access: Access,
}
#[derive(Deserialize)]
pub struct Login {
    pub id: Uuid,
    refresh: String,
    pub token: String,
    #[serde(rename = "expiresAt")]
    expires: DateTime<Utc>,
    // A rotated credential must reach the vault before callers can use it.
    #[serde(skip)]
    pending_save: bool,
}
#[derive(Serialize, Deserialize)]
struct Saved {
    id: Uuid,
    refresh: String,
}

pub struct Client {
    pub http: reqwest::Client,
    pub base: String,
    vault: Arc<dyn SecretStore>,
    root: PathBuf,
    binding: Option<String>,
    key: String,
    current: Mutex<Option<Login>>,
    pub signed_in: bool,
    pub access: RwLock<Option<Access>>,
}
struct Scoped {
    vault: Arc<dyn SecretStore>,
    prefix: String,
}
impl SecretStore for Scoped {
    fn get(&self, k: &str) -> Result<Option<String>, String> {
        self.vault.get(&format!("{}-{k}", self.prefix))
    }
    fn set(&self, k: &str, v: &str) -> Result<(), String> {
        self.vault.set(&format!("{}-{k}", self.prefix), v)
    }
    fn delete(&self, k: &str) -> Result<(), String> {
        self.vault.delete(&format!("{}-{k}", self.prefix))
    }
}
fn tag(raw: &str) -> String {
    B64.encode(digest::digest(&digest::SHA256, raw.as_bytes()).as_ref())
}
fn random() -> Result<String, String> {
    let mut raw = [0; 32];
    SystemRandom::new()
        .fill(&mut raw)
        .map_err(|_| "Unable to start sign-in.")?;
    Ok(B64.encode(raw))
}
fn testing() -> bool {
    cfg!(debug_assertions) && std::env::var_os("COMMIT_BIRD_DATA_DIR").is_some()
}
fn api_origin() -> Result<String, String> {
    let mut base = option_env!("COMMIT_BIRD_API_ORIGIN")
        .unwrap_or("https://api.commitbird.com")
        .to_string();
    let testing = testing();
    if testing && let Ok(url) = std::env::var("COMMIT_BIRD_TEST_API") {
        base = url;
    }
    let url = reqwest::Url::parse(&base).map_err(|_| INVALID)?;
    if url.origin().ascii_serialization() != base
        || !(url.scheme() == "https"
            || testing && url.scheme() == "http" && url.host_str() == Some("127.0.0.1"))
    {
        return Err(INVALID.into());
    }
    Ok(base)
}

pub struct Profile {
    pub client: Arc<Client>,
    pub secrets: Arc<dyn SecretStore>,
    pub dir: PathBuf,
}
fn owner(root: &Path) -> Result<Option<String>, String> {
    let Some(bytes) = profile::read_marker(&root.join("account-binding.json"))
        .map_err(|_| "The local account link is unavailable.")?
    else {
        return Ok(None);
    };
    let label = serde_json::from_slice::<String>(&bytes)
        .ok()
        .filter(|s| B64.decode(s).is_ok_and(|bytes| bytes.len() == 32))
        .ok_or("The local account link is damaged. Restore the profile backup.")?;
    Ok(Some(label))
}

/// Never follow a redirected parent, account directory or guest directory.
fn separate(root: &Path, prefix: &str) -> Result<(PathBuf, bool), String> {
    let parent = root.join("profiles");
    let dir = parent.join(prefix);
    let exists = profile::directory_present(&parent)? && profile::directory_present(&dir)?;
    Ok((dir, exists))
}

pub fn open(root: PathBuf, vault: Arc<dyn SecretStore>) -> Result<Profile, String> {
    let base = api_origin()?;
    let key = format!("SESSION-{}", tag(&base));
    let saved = vault
        .get(&key)
        .map_err(|_| VAULT)?
        // An isolated test keeps its credentials in memory and needs a way in.
        .or_else(|| {
            testing()
                .then(|| std::env::var("COMMIT_BIRD_TEST_SESSION").ok())
                .flatten()
        })
        .map(|s| serde_json::from_str::<Saved>(&s).map_err(|_| VAULT))
        .transpose()?;
    let binding = owner(&root)?;
    let name = saved.as_ref().map(|s| tag(&format!("{base}/{}", s.id)));
    let (dir, secrets): (PathBuf, Arc<dyn SecretStore>) = if name == binding {
        (root.clone(), vault.clone())
    } else {
        let prefix = name.unwrap_or_else(|| "local".into());
        (
            separate(&root, &prefix)?.0,
            Arc::new(Scoped {
                vault: vault.clone(),
                prefix,
            }),
        )
    };
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(46))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| OFFLINE)?;
    let signed_in = saved.is_some();
    let current = Mutex::new(saved.map(|s| Login {
        id: s.id,
        refresh: s.refresh,
        token: String::new(),
        expires: Utc::now(),
        pending_save: false,
    }));
    Ok(Profile {
        client: Arc::new(Client {
            http,
            base,
            vault,
            root,
            binding,
            key,
            current,
            signed_in,
            access: Default::default(),
        }),
        dir,
        secrets,
    })
}

pub async fn response<T: serde::de::DeserializeOwned>(
    req: reqwest::RequestBuilder,
) -> Result<T, String> {
    let res = req
        .header("x-commit-bird-version", "1")
        .send()
        .await
        .map_err(|_| OFFLINE)?;
    match res.status().as_u16(){
        200=>res.json().await.map_err(|_|INVALID.into()),
        401=>Err(SIGN_IN.into()),
        403=>Err("No included transcription time remains for this segment. Check your reset date or choose your own provider in Settings.".into()),
        409=>Err("That audio segment was already submitted.".into()),
        503 => {
            let reply: serde_json::Value = res.json().await.unwrap_or_default();
            if reply["error"] == "included_speech_paused" {
                Err("Commit Bird has paused included transcription. Your minutes are unchanged. Try later or choose another provider in Settings → Transcription.".into())
            } else {
                Err(OFFLINE.into())
            }
        }
        426=>Err(UPDATE.into()),
        429=>Err(BUSY.into()),
        _=>Err(OFFLINE.into()),
    }
}

/// The service names the reason for refusing a purchase.
fn refusal(code: &str) -> &'static str {
    match code {
        "billing_not_enabled" => "Plans aren't available yet.",
        "manage_subscription_first" => {
            "You already have a subscription. Change it in Manage billing."
        }
        "nothing_to_manage" => "There is nothing to manage yet.",
        "owner_only" => "Someone else pays for this account.",
        "purchase_in_progress" => {
            "An earlier payment is still open. Choose the same plan to finish it, or try again later."
        }
        "unknown_plan" => "This plan is no longer offered. Choose Refresh usage.",
        _ => "Payments are unavailable right now. Retry shortly.",
    }
}
/// Only a plain HTTPS address may reach the system browser.
fn safe_link(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.into())
}

impl Client {
    pub fn can_link(&self, id: Uuid) -> bool {
        !self.signed_in
            && self.binding.is_none()
            && matches!(owner(&self.root), Ok(None))
            && separate(&self.root, &tag(&format!("{}/{}", self.base, id)))
                .is_ok_and(|(_, present)| !present)
    }
    fn persist(&self, login: &Login) -> Result<(), String> {
        let data = serde_json::to_string(&Saved {
            id: login.id,
            refresh: login.refresh.clone(),
        })
        .map_err(|_| INVALID)?;
        self.vault
            .set(&self.key, &data)
            .map_err(|_| VAULT.to_owned())
    }
    pub fn activate(&self, login: &Login, link: bool) -> Result<(), String> {
        profile::version_present(&self.root)?;
        if owner(&self.root)? != self.binding {
            return Err(
                "The local account link changed. Restart Commit Bird before signing in.".into(),
            );
        }
        let prefix = tag(&format!("{}/{}", self.base, login.id));
        if link {
            let path = self.root.join("account-binding.json");
            let marker = serde_json::to_vec(&prefix).map_err(|_| INVALID)?;
            if !self.can_link(login.id) || !profile::create_marker(&path, &marker)? {
                return Err(
                    "This profile can no longer be linked. Choose a separate profile.".into(),
                );
            }
            // Leave the ownership marker in place on interruption. If the vault
            // rejects the login, only undo the marker written by this attempt.
            if let Err(reason) = self.persist(login) {
                if owner(&self.root).ok().flatten().as_ref() == Some(&prefix) {
                    let _ = std::fs::remove_file(path);
                }
                return Err(reason);
            }
            return Ok(());
        }
        if self.binding.as_ref() != Some(&prefix) {
            let (dir, exists) = separate(&self.root, &prefix)?;
            if exists {
                profile::version_present(&dir)?;
            }
        }
        self.persist(login)
    }
    pub async fn token(&self) -> Result<(Uuid, String), String> {
        // A single rotation for simultaneous uploads, access queries and revocation.
        let mut lock = self.current.lock().await;
        self.token_locked(lock.as_mut()).await
    }
    async fn token_locked(&self, login: Option<&mut Login>) -> Result<(Uuid, String), String> {
        let login = login.ok_or(SIGN_IN)?;
        if login.expires.timestamp() <= Utc::now().timestamp() + 60 {
            let next: Login = response(
                self.http
                    .post(format!("{}/v1/refresh", self.base))
                    .json(&serde_json::json!({"refresh":login.refresh})),
            )
            .await?;
            if next.id != login.id {
                return Err(INVALID.into());
            }
            *login = next;
            login.pending_save = true;
        }
        if login.pending_save {
            self.persist(login)?;
            login.pending_save = false;
        }
        Ok((login.id, login.token.clone()))
    }
    pub async fn read_access(&self, id: Uuid, token: &str) -> Result<Access, String> {
        let session: Session = response(
            self.http
                .get(format!("{}/v1/session", self.base))
                .bearer_auth(token),
        )
        .await?;
        if session.access.id != id {
            return Err(INVALID.into());
        }
        Ok(session.access)
    }
    // A response may have been in transit during sign-out. Check the login
    // under the same lock as revocation before publishing usage or speech.
    pub(super) async fn accept_access(&self, access: &Access) -> Result<(), String> {
        let lock = self.current.lock().await;
        let login = lock.as_ref().ok_or(SIGN_IN)?;
        if access.id != login.id {
            return Err(INVALID.into());
        }
        *self.access.write().unwrap() = Some(access.clone());
        Ok(())
    }
    /// One included AI answer, and whether it was cut off at the longest length.
    pub(super) async fn answer(
        &self,
        question: &serde_json::Value,
    ) -> Result<(String, bool), String> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Answer {
            text: String,
            cut_off: bool,
            access: Access,
        }
        let (_, token) = self.token().await?;
        let res = self
            .http
            .post(format!("{}/v1/answers", self.base))
            // The service gives up a little earlier and then doesn't count it.
            .timeout(Duration::from_secs(60))
            .bearer_auth(token)
            .header("x-commit-bird-version", "1")
            .header("idempotency-key", Uuid::new_v4().to_string())
            .json(question)
            .send()
            .await
            .map_err(|_| OFFLINE)?;
        let status = res.status().as_u16();
        if status == 200 {
            let answer: Answer = res.json().await.map_err(|_| INVALID)?;
            self.accept_access(&answer.access).await?;
            return Ok((answer.text, answer.cut_off));
        }
        let reply: serde_json::Value = res.json().await.unwrap_or_default();
        Err(match (status, reply["error"].as_str().unwrap_or_default()) {
            (401, _) => SIGN_IN.into(),
            (426, _) => UPDATE.into(),
            (429, _) => BUSY.into(),
            (413, _) => super::answers::TOO_LONG.into(),
            // An older service, or one without an AI provider.
            (404, _) | (_, "answers_not_enabled") => NO_ANSWERS.into(),
            // The plan or another device changed what is left. Show it as it is now.
            (403, _) => {
                let now = self.fetch().await.ok().and_then(|a| a.answers_blocked());
                now.unwrap_or_else(|| "Included AI answers are not available right now. Choose Refresh usage in Settings → AI agent.".into())
            }
            _ => "The included assistant is unavailable right now. Retry shortly.".into(),
        })
    }
    pub(super) async fn fetch(&self) -> Result<Access, String> {
        let (id, token) = self.token().await?;
        let access = self.read_access(id, &token).await?;
        self.accept_access(&access).await?;
        Ok(access)
    }
    /// Checks the plan without withdrawing access when the check fails. A lost
    /// connection after a payment must not stop included transcription.
    pub async fn look(&self) -> Result<Billing, String> {
        self.fetch().await?;
        self.billing().await
    }
    pub async fn billing(&self) -> Result<Billing, String> {
        let (_, token) = self.token().await?;
        let res = self
            .http
            .get(format!("{}/v1/plans", self.base))
            .bearer_auth(token)
            .header("x-commit-bird-version", "1")
            .send()
            .await
            .map_err(|_| OFFLINE)?;
        match res.status().as_u16() {
            200 => res.json().await.map_err(|_| INVALID.into()),
            // An older service sells nothing yet.
            404 => Ok(Billing::default()),
            _ => Err(OFFLINE.into()),
        }
    }
    /// A Stripe page to buy the plan or, without one, to manage billing.
    pub async fn stripe_link(&self, plan: Option<&str>) -> Result<String, String> {
        let (_, token) = self.token().await?;
        let (path, body) = match plan {
            Some(plan) => ("checkout", serde_json::json!({ "plan": plan })),
            None => ("portal", serde_json::json!({})),
        };
        let res = self
            .http
            .post(format!("{}/v1/{path}", self.base))
            .bearer_auth(token)
            .header("x-commit-bird-version", "1")
            .json(&body)
            .send()
            .await
            .map_err(|_| OFFLINE)?;
        let status = res.status().as_u16();
        match status {
            401 => return Err(SIGN_IN.into()),
            426 => return Err(UPDATE.into()),
            429 => return Err(BUSY.into()),
            _ => {}
        }
        let reply: serde_json::Value = res.json().await.unwrap_or_default();
        if status != 200 {
            return Err(refusal(reply["error"].as_str().unwrap_or_default()).into());
        }
        reply["url"]
            .as_str()
            .and_then(safe_link)
            .ok_or_else(|| INVALID.into())
    }
    pub async fn update(&self) -> Result<Access, String> {
        let result = self.fetch().await;
        if result.is_err() {
            *self.access.write().unwrap() = None;
        }
        result
    }
    pub async fn end(&self, delete: bool) -> Result<(), String> {
        // Keep a concurrent refresh from replacing the token sent to logout.
        let mut lock = self.current.lock().await;
        let credentials = self.token_locked(lock.as_mut()).await;
        if delete {
            let (_, token) = credentials?;
            let res = self
                .http
                .delete(format!("{}/v1/account", self.base))
                .bearer_auth(token)
                .header("x-confirm-delete", "delete-my-account")
                .send()
                .await
                .map_err(|_| "Deletion incomplete. Reconnect and retry.")?;
            match res.status().as_u16() {
                204 => {}
                409 => return Err("Manage your subscription or transfer shared billing before deleting this account.".into()),
                _ => return Err("Deletion incomplete. Retry or contact support.".into()),
            }
        } else if let Ok((_, token)) = credentials {
            let _ = self
                .http
                .post(format!("{}/v1/logout", self.base))
                .bearer_auth(token)
                .timeout(Duration::from_secs(6))
                .send()
                .await;
        }
        *lock = None;
        *self.access.write().unwrap() = None;
        self.vault.delete(&self.key).map_err(|_| {
            "Unlock your credential store and choose Sign out and restart again to remove the saved login.".into()
        })
    }
}

pub struct Attempt {
    listener: TcpListener,
    verifier: String,
    state: String,
}
impl Attempt {
    pub fn start(client: &Client) -> Result<(Self, String), String> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")
            .map_err(|_| "Cannot open the sign-in callback.")?;
        listener.set_nonblocking(true).map_err(|_| INVALID)?;
        let port = listener.local_addr().map_err(|_| INVALID)?.port();
        let verifier = random()?;
        let state = random()?;
        let url = format!(
            "{}/authorize?port={port}&state={state}&challenge={}",
            client.base,
            tag(&verifier)
        );
        Ok((
            Self {
                listener: TcpListener::from_std(listener).map_err(|_| INVALID)?,
                verifier,
                state,
            },
            url,
        ))
    }
    async fn callback(&self, mut stream: TcpStream) -> Option<String> {
        let mut buf = [0u8; 4096];
        let mut offset = 0;
        while offset < buf.len() {
            let n = stream.read(&mut buf[offset..]).await.ok()?;
            if n == 0 {
                return None;
            }
            offset += n;
            if buf[..offset].windows(4).any(|v| v == b"\r\n\r\n") {
                break;
            }
        }
        if !buf[..offset].windows(4).any(|v| v == b"\r\n\r\n") {
            return None;
        }
        let raw = std::str::from_utf8(&buf[..offset]).ok()?;
        let path = raw
            .lines()
            .next()?
            .strip_prefix("GET /callback?")?
            .strip_suffix(" HTTP/1.1")?;
        let code = parse_callback(path, &self.state)?;
        let _=stream.write_all(b"HTTP/1.1 200 OK\r\nCache-Control: no-store\r\nContent-Type: text/plain; charset=utf-8\r\nConnection: close\r\n\r\nReturn to Commit Bird to choose your profile. You can close this tab.").await;
        Some(code)
    }
    pub async fn finish(self, client: &Client) -> Result<(Login, Access), String> {
        loop {
            let (stream, _) = self.listener.accept().await.map_err(|_| INVALID)?;
            let Ok(Some(code)) =
                tokio::time::timeout(Duration::from_secs(2), self.callback(stream)).await
            else {
                continue;
            };
            let login: Login = response(
                client
                    .http
                    .post(format!("{}/v1/exchange", client.base))
                    .json(&serde_json::json!({"code":code,"verifier":self.verifier})),
            )
            .await?;
            let access = client.read_access(login.id, &login.token).await?;
            return Ok((login, access));
        }
    }
}
fn parse_callback(path: &str, state: &str) -> Option<String> {
    let (code, returned) = path.strip_prefix("code=")?.split_once("&state=")?;
    (returned == state && code.len() == 43 && B64.decode(code).ok()?.len() == 32)
        .then(|| code.to_owned())
}

#[cfg(test)]
mod tests;
