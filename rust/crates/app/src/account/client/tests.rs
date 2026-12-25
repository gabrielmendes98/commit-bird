use super::*;
use commit_bird_ai::live::Transcribe;
use commit_bird_core::MemorySecretStore;
use tokio_util::sync::CancellationToken;

fn login() -> Login {
    Login {
        id: Uuid::new_v4(),
        refresh: "secret-refresh".into(),
        token: "secret-access".into(),
        expires: Utc::now(),
        pending_save: false,
    }
}
#[derive(Default)]
struct Lockable {
    open: std::sync::atomic::AtomicBool,
    data: MemorySecretStore,
}

impl Lockable {
    fn unlock(&self) {
        self.open.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    fn lock(&self) {
        self.open.store(false, std::sync::atomic::Ordering::SeqCst);
    }
    fn check(&self) -> Result<(), String> {
        if self.open.load(std::sync::atomic::Ordering::SeqCst) {
            Ok(())
        } else {
            Err("private-vault-marker".into())
        }
    }
}
impl SecretStore for Lockable {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        self.check()?;
        self.data.get(key)
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.check()?;
        self.data.set(key, value)
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        self.check()?;
        self.data.delete(key)
    }
}

#[test]
fn locked_vault_cannot_claim_a_profile_or_disclose_its_error() {
    let root = tempfile::tempdir().unwrap();
    let vault = Arc::new(Lockable::default());
    let boot = || open(root.path().to_owned(), vault.clone());
    assert_eq!(boot().err().unwrap(), VAULT);
    vault.unlock();
    let profile = boot().unwrap();
    let history = root.path().join("history");
    std::fs::write(&history, b"local marker").unwrap();
    vault.lock();
    assert_eq!(profile.client.activate(&login(), true).unwrap_err(), VAULT);
    assert!(!root.path().join("account-binding.json").exists());
    vault.unlock();
    let guest = boot().unwrap();
    assert!(!guest.client.signed_in);
    assert_eq!(guest.dir, root.path());
    assert_eq!(std::fs::read(&history).unwrap(), b"local marker");
}

#[tokio::test]
async fn interrupted_rotation_must_finish_saving_after_unlock() {
    let root = tempfile::tempdir().unwrap();
    let vault = Arc::new(Lockable::default());
    vault.unlock();
    let client = open(root.path().to_owned(), vault.clone()).unwrap().client;
    let mut rotated = login();
    rotated.expires = Utc::now() + chrono::Duration::minutes(10);
    rotated.pending_save = true;
    let id = rotated.id;
    *client.current.lock().await = Some(rotated);
    vault.lock();
    for _ in 0..2 {
        assert_eq!(client.token().await.unwrap_err(), VAULT);
    }
    vault.unlock();
    assert_eq!(client.token().await.unwrap().0, id);
    let restored = open(root.path().to_owned(), vault.clone()).unwrap();
    assert!(restored.client.signed_in);
    assert_eq!(
        restored.client.current.lock().await.as_ref().unwrap().id,
        id
    );
    let saved = vault.get(&client.key).unwrap().unwrap();
    assert!(!saved.contains("secret-access"));
    assert!(!saved.contains("pending_save"));
}

#[tokio::test]
async fn cancelled_attempt_releases_its_port_and_cannot_complete_another_attempt() {
    let root = tempfile::tempdir().unwrap();
    let client = open(
        root.path().to_owned(),
        Arc::new(MemorySecretStore::default()),
    )
    .unwrap()
    .client;
    let (first, _) = Attempt::start(&client).unwrap();
    let (second, _) = Attempt::start(&client).unwrap();
    let addr = first.listener.local_addr().unwrap();
    assert_ne!(addr, second.listener.local_addr().unwrap());
    assert_ne!(first.state, second.state);
    let path = format!("code={}&state={}", random().unwrap(), first.state);
    assert!(parse_callback(&path, &second.state).is_none());
    assert!(
        tokio::time::timeout(Duration::from_millis(30), first.finish(&client))
            .await
            .is_err()
    );
    let _reopened = TcpListener::bind(addr).await.unwrap();
    assert!(client.current.lock().await.is_none());
    assert!(!root.path().join("account-binding.json").exists());
}

#[test]
fn linking_is_explicit_and_does_not_expose_history_on_sign_out() {
    let root = tempfile::tempdir().unwrap();
    let store: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::default());
    let boot = || open(root.path().to_owned(), store.clone()).unwrap();
    let local = boot();
    std::fs::write(root.path().join("history"), "local marker").unwrap();
    local.secrets.set("AGENT_API_KEY", "local key").unwrap();
    let a = login();
    let b = login();
    assert!(!boot().client.signed_in);
    local.client.activate(&a, true).unwrap();
    let first = boot();
    assert_eq!(first.dir, local.dir);
    assert_eq!(
        first.secrets.get("AGENT_API_KEY").unwrap().unwrap(),
        "local key"
    );
    assert!(!first.client.can_link(b.id));
    assert!(first.client.activate(&b, true).is_err());
    first.client.vault.delete(&first.client.key).unwrap();
    let guest = boot();
    assert_ne!(guest.dir, local.dir);
    assert!(guest.secrets.get("AGENT_API_KEY").unwrap().is_none());
    guest.client.activate(&b, false).unwrap();
    let second = boot();
    assert_ne!(second.dir, local.dir);
    assert_ne!(second.dir, guest.dir);
    assert!(!second.dir.join("history").exists());
    assert!(second.secrets.get("AGENT_API_KEY").unwrap().is_none());
    second.secrets.set("AGENT_API_KEY", "different").unwrap();
    second.client.activate(&a, false).unwrap();
    assert_eq!(boot().dir, local.dir);
    assert_eq!(
        std::fs::read_to_string(local.dir.join("history")).unwrap(),
        "local marker"
    );
    let marker = std::fs::read_to_string(local.dir.join("account-binding.json")).unwrap();
    assert!(!marker.contains("secret"));
    std::fs::write(local.dir.join("account-binding.json"), "{").unwrap();
    assert!(open(root.path().to_owned(), store).is_err());
}
#[test]
fn login_callback_requires_the_exact_initiating_state() {
    let state = random().unwrap();
    let code = random().unwrap();
    let path = format!("code={code}&state={state}");
    assert_eq!(parse_callback(&path, &state), Some(code));
    assert!(parse_callback(&path, &random().unwrap()).is_none());
    assert!(parse_callback(&(path + "&code=x"), &state).is_none());
    assert!(parse_callback("code=&state=", &state).is_none());
}
#[test]
fn separate_profile_cannot_be_overwritten_by_later_link() {
    let root = tempfile::tempdir().unwrap();
    let store: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::default());
    let local = open(root.path().to_owned(), store.clone()).unwrap();
    let a = login();
    local.client.activate(&a, false).unwrap();
    let account = open(root.path().to_owned(), store.clone()).unwrap();
    assert_ne!(local.dir, account.dir);
    std::fs::create_dir_all(&account.dir).unwrap();
    assert!(!local.client.can_link(a.id));
    account.client.vault.delete(&account.client.key).unwrap();
    assert_eq!(open(root.path().to_owned(), store).unwrap().dir, local.dir);
}

#[tokio::test]
#[ignore = "Run via service/tests/contract.py with the local API fixture"]
async fn desktop_session() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::default());
    let boot = || open(dir.path().to_owned(), store.clone()).unwrap();
    let client = boot().client;
    assert!(client.base.starts_with("http://127.0.0.1:"));
    let (attempt, url) = Attempt::start(&client).unwrap();
    let url = reqwest::Url::parse(&url).unwrap();
    let params: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    let reply:serde_json::Value=response(client.http.post(format!("{}/v1/identity",client.base))
        .header("origin",&client.base).json(&serde_json::json!({"email":"desktop@example.test","password":"password-marker","action":"login","challenge":params["challenge"]}))).await.unwrap();
    let code = reply["code"].as_str().unwrap();
    let callback = format!(
        "http://127.0.0.1:{}/callback?code={code}&state={}",
        params["port"], params["state"]
    );
    let (result, web) = tokio::join!(attempt.finish(&client), client.http.get(callback).send());
    assert!(web.unwrap().status().is_success());
    let (login, access) = result.unwrap();
    assert_eq!(access.remaining_seconds, 2);
    client.activate(&login, false).unwrap();
    let client = boot().client;
    let (one, two) = tokio::join!(client.token(), client.token());
    assert!(one.unwrap().1 == two.unwrap().1);
    let speech = crate::account::Speech {
        account: client.clone(),
        language: "en-US".into(),
    };
    speech.prepare(CancellationToken::new()).await.unwrap();
    let mut wav = commit_bird_ai::audio::wav_bytes(&[1000; 16000], 16000, 1);
    wav[44..59].copy_from_slice(b"expected-marker");
    let text = speech
        .transcribe(
            wav,
            "private.wav",
            Some("private-prompt"),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(text, "local sample");
    assert_eq!(client.update().await.unwrap().remaining_seconds, 1);
    client.end(false).await.unwrap();
    assert!(!boot().client.signed_in);
}

async fn local_session(root: &Path, vault: Arc<Lockable>) -> (Arc<Client>, TcpListener, Uuid) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    vault.unlock();
    let mut client = open(root.to_owned(), vault).unwrap().client;
    let setup = Arc::get_mut(&mut client).unwrap();
    setup.base = format!("http://{}", listener.local_addr().unwrap());
    setup.http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let mut saved = login();
    let id = saved.id;
    saved.expires = Utc::now() + chrono::Duration::minutes(10);
    setup.persist(&saved).unwrap();
    *setup.current.get_mut() = Some(saved);
    setup.signed_in = true;
    (client, listener, id)
}

async fn receive(listener: &TcpListener, expected: &str) -> TcpStream {
    tokio::time::timeout(Duration::from_secs(8), async {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut prefix = vec![0; expected.len()];
        socket.read_exact(&mut prefix).await.unwrap();
        assert_eq!(prefix, expected.as_bytes());
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            assert!(request.len() < 8192);
            request.push(socket.read_u8().await.unwrap());
        }
        let headers = String::from_utf8(request).unwrap().to_lowercase();
        if let Some(len) = headers
            .lines()
            .find_map(|l| l.strip_prefix("content-length: "))
        {
            let mut data = vec![0; len.parse().unwrap()];
            socket.read_exact(&mut data).await.unwrap();
        }
        socket
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn late_usage_reply_cannot_restore_access_after_logout() {
    let root = tempfile::tempdir().unwrap();
    let vault = Arc::new(Lockable::default());
    let (client, listener, id) = local_session(root.path(), vault.clone()).await;
    let service = async {
        let mut delayed = receive(&listener, "GET /v1/session ").await;
        let logout = async {
            let mut socket = receive(&listener, "POST /v1/logout ").await;
            socket
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
        };
        let (result, ()) = tokio::join!(client.end(false), logout);
        result.unwrap();
        let body = serde_json::json!({"access":{
            "id":id, "email":"test@example.test", "plan":"free", "state":"active",
            "remainingSeconds":10, "includedSeconds":30, "speechProvider":"fixture",
            "resetsAt":Utc::now()
        }})
        .to_string();
        let response = format!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        delayed.write_all(response.as_bytes()).await.unwrap();
    };
    let (reply, ()) = tokio::join!(client.update(), service);
    assert_eq!(reply.err().as_deref(), Some(SIGN_IN));
    assert!(client.access.read().unwrap().is_none());
    assert!(vault.get(&client.key).unwrap().is_none());
    assert_eq!(client.token().await.unwrap_err(), SIGN_IN);
}

#[tokio::test]
async fn offline_refresh_and_revocation_allow_retrying_locked_vault_cleanup() {
    let root = tempfile::tempdir().unwrap();
    let vault = Arc::new(Lockable::default());
    let (client, listener, _) = local_session(root.path(), vault.clone()).await;
    client.current.lock().await.as_mut().unwrap().expires = Utc::now();
    let service = async {
        drop(receive(&listener, "POST /v1/refresh ").await);
        for _ in 0..2 {
            let mut socket = receive(&listener, "POST /v1/refresh ").await;
            socket
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
                )
                .await
                .unwrap();
        }
    };
    let user = async {
        assert_eq!(client.update().await.err().as_deref(), Some(OFFLINE));
        assert!(vault.get(&client.key).unwrap().is_some());
        assert_eq!(client.update().await.err().as_deref(), Some(SIGN_IN));
        vault.lock();
        let message = client.end(false).await.unwrap_err();
        assert!(message.contains("Sign out and restart"));
        assert!(!message.contains("marker"));
        assert!(client.current.lock().await.is_none());
        vault.unlock();
        assert!(vault.get(&client.key).unwrap().is_some());
        client.end(false).await.unwrap();
        assert!(vault.get(&client.key).unwrap().is_none());
    };
    tokio::join!(user, service);
}
