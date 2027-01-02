use super::*;
use commit_bird_ai::{live::Transcribe, service::AgentProvider};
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
    let (login, access) = browser_login(&client, "desktop@example.test").await;
    assert_eq!(access.remaining_seconds, 25);
    client.activate(&login, false).unwrap();
    let client = boot().client;
    // The account has a paid plan with four answers.
    let answers = crate::account::answers::Answers::new(client.clone());
    let question = commit_bird_ai::request::AgentRequest {
        instructions: "instruction-marker".into(),
        text: Some("question-marker".into()),
        images: vec![commit_bird_ai::request::ImageInput::png(b"\x89PNG\r\n\x1a\n")],
    };
    let mut seen = Vec::new();
    let mut on_text = |text: &str| seen.push(text.to_owned());
    let reply = answers.answer(&question, &mut on_text, CancellationToken::new()).await;
    assert_eq!((reply.unwrap(), seen), ("local answer".into(), vec!["local answer".to_owned()]));
    let left = client.access.read().unwrap().clone().unwrap();
    assert_eq!((left.included_answers, left.remaining_answers), (Some(4), Some(3)));
    answers.enough_for(3, CancellationToken::new()).await.unwrap();
    let short = answers.enough_for(4, CancellationToken::new()).await.unwrap_err();
    assert!(short.contains("needs 4 AI answers and you have 3 left"), "{short}");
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
    assert_eq!(client.update().await.unwrap().remaining_seconds, 20);
    let offer = client.billing().await.unwrap();
    assert_eq!((offer.included["plus"], offer.included["pro"]), (25, 50));
    assert_eq!((offer.answers["plus"], offer.answers["pro"]), (4, 8));
    assert_eq!((offer.plans, offer.manage), (vec!["plus".into(), "pro".into()], false));
    let first = client.stripe_link(Some("plus")).await.unwrap();
    assert_eq!(client.stripe_link(Some("plus")).await.unwrap(), first);
    assert!(client.look().await.unwrap().manage);
    assert_ne!(client.stripe_link(None).await.unwrap(), first);
    let refused = client.stripe_link(Some("unlisted")).await.unwrap_err();
    assert_eq!(refused, refusal("unknown_plan"));
    client.end(false).await.unwrap();
    assert!(!boot().client.signed_in);
}

async fn browser_login(client: &Client, email: &str) -> (Login, Access) {
    assert!(client.base.starts_with("http://127.0.0.1:"));
    let (attempt, url) = Attempt::start(client).unwrap();
    let url = reqwest::Url::parse(&url).unwrap();
    let params: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    let reply:serde_json::Value=response(client.http.post(format!("{}/v1/identity",client.base))
        .header("origin",&client.base).json(&serde_json::json!({"email":email,"password":"password-marker","action":"login","challenge":params["challenge"]}))).await.unwrap();
    let code = reply["code"].as_str().unwrap();
    let callback = format!(
        "http://127.0.0.1:{}/callback?code={code}&state={}",
        params["port"], params["state"]
    );
    let (result, web) = tokio::join!(attempt.finish(client), client.http.get(callback).send());
    assert!(web.unwrap().status().is_success());
    result.unwrap()
}

/// One made-up case of service/tests/quality.py, built with the code the app uses. It is judged there.
#[derive(Deserialize)]
struct Quality {
    kind: String,
    runs: usize,
    language: String,
    #[serde(default)]
    transcript: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    question: String,
    #[serde(default)]
    archive: bool,
    #[serde(default)]
    speakers: Vec<String>,
    #[serde(default)]
    repositories: Vec<Named>,
    #[serde(default)]
    meetings: Vec<Saved>,
    #[serde(default)]
    picture: PathBuf,
}
#[derive(Deserialize)]
struct Named {
    id: String,
    name: String,
}
#[derive(Deserialize)]
struct Saved {
    title: String,
    transcript: String,
}

impl Quality {
    fn request(&self) -> commit_bird_ai::request::AgentRequest {
        use commit_bird_ai::request::{ArchivedMeeting, AskInput, archive_transcript, ask_with_context_request, full_screenshot_request};
        let mode = commit_bird_core::modes::BUILT_IN_MODES.iter().find(|m| m.id == commit_bird_core::modes::DEFAULT_MODE_ID).unwrap().to_mode();
        if self.kind == "screen" {
            return full_screenshot_request(&std::fs::read(&self.picture).unwrap(), "", Some(&mode.instructions));
        }
        let archive = self.archive || self.kind == "archive";
        let saved: Vec<_> = self.meetings.iter()
            .map(|m| ArchivedMeeting { title: &m.title, started_at_ms: 1_764_316_800_000, transcript: &m.transcript, notes: "" })
            .collect();
        ask_with_context_request(&AskInput {
            question: self.question.clone(),
            transcript: Some(if saved.is_empty() { self.transcript.clone() } else { archive_transcript(&saved) }),
            history: (!archive).then(Vec::new),
            mode: (!archive).then_some(mode.instructions),
            archive,
            language: self.language.clone(),
            ..Default::default()
        })
    }

    async fn run(&self, answers: &crate::account::answers::Answers) -> serde_json::Value {
        use commit_bird_ai::tickets::{RepositoryHint, TicketInput, meeting_tickets};
        let going = CancellationToken::new();
        if self.kind != "meeting" {
            return match answers.answer(&self.request(), &mut |_| {}, going).await {
                Ok(answer) => serde_json::json!({ "answer": answer }),
                Err(error) => serde_json::json!({ "error": error }),
            };
        }
        // Notes first, then tickets from the transcript and these notes, as after a meeting.
        let started_at = 1_764_316_800_000;
        let meeting = commit_bird_core::history::Meeting {
            id: String::new(),
            title: commit_bird_core::history::meeting_title(started_at),
            started_at,
            ended_at: started_at + 3_600_000,
            transcript: self.transcript.clone(),
            notes: String::new(),
        };
        let recap = if self.notes.is_empty() {
            commit_bird_ai::notes::meeting_recap_with_cancel(answers, &meeting, &self.language, going.clone()).await
        } else {
            Ok(commit_bird_ai::notes::Recap { title: None, notes: self.notes.clone() })
        };
        let recap = match recap {
            Ok(recap) => recap,
            Err(error) => return serde_json::json!({ "error": format!("notes: {error}") }),
        };
        let input = TicketInput {
            title: recap.title.clone().unwrap_or(meeting.title),
            transcript: meeting.transcript,
            notes: recap.notes.clone(),
            repositories: self.repositories.iter().map(|r| RepositoryHint { id: r.id.clone(), name: r.name.clone(), github: None }).collect(),
            speakers: self.speakers.clone(),
            language: self.language.clone(),
        };
        let (tickets, error) = match meeting_tickets(answers, &input, going).await {
            Ok(tickets) => (tickets, None),
            Err(error) => (Vec::new(), Some(format!("tickets: {error}"))),
        };
        serde_json::json!({"title":recap.title, "notes":recap.notes, "tickets":tickets, "error":error})
    }
}

#[tokio::test]
#[ignore = "Run via service/tests/quality.py"]
async fn quality_session() {
    let case: Quality = serde_json::from_slice(&std::fs::read(std::env::var_os("CB_QUALITY_CASE").unwrap()).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::default());
    let client = open(dir.path().to_owned(), store.clone()).unwrap().client;
    let (login, _) = browser_login(&client, "quality@example.test").await;
    client.activate(&login, false).unwrap();
    let client = open(dir.path().to_owned(), store).unwrap().client;
    let answers = crate::account::answers::Answers::new(client);
    // The service answers three requests of one account at a time.
    let runs = futures_util::future::join_all((0..case.runs.min(3)).map(|_| case.run(&answers))).await;
    std::fs::write(std::env::var_os("CB_QUALITY_RESULT").unwrap(), serde_json::to_vec(&runs).unwrap()).unwrap();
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

async fn reply(listener: &TcpListener, expected: &str, status: &str, body: serde_json::Value) {
    let body = body.to_string();
    let mut socket = receive(listener, expected).await;
    let reply = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(reply.as_bytes()).await.unwrap();
}

#[tokio::test]
async fn refused_or_unsafe_purchases_open_nothing_and_say_why() {
    let root = tempfile::tempdir().unwrap();
    let (client, listener, _) = local_session(root.path(), Default::default()).await;
    let json = |raw: &str| serde_json::from_str::<serde_json::Value>(raw).unwrap();
    let paid = r#"{"url":"https://checkout.stripe.test/c/1"}"#;
    for (status, body, expected) in [
        ("200 OK", paid, Ok("https://checkout.stripe.test/c/1")),
        ("200 OK", r#"{"url":"http://checkout.stripe.test/"}"#, Err(INVALID)),
        ("200 OK", r#"{"url":"file:///C:/Windows/notepad.exe"}"#, Err(INVALID)),
        ("200 OK", r#"{"url":"https://stripe.com@evil.test/"}"#, Err(INVALID)),
        ("200 OK", "{}", Err(INVALID)),
        ("401 Unauthorized", r#"{"error":"sign_in_again"}"#, Err(SIGN_IN)),
        ("429 Too Many Requests", "{}", Err(BUSY)),
        (
            "409 Conflict",
            r#"{"error":"purchase_in_progress"}"#,
            Err(refusal("purchase_in_progress")),
        ),
        (
            "403 Forbidden",
            r#"{"error":"owner_only"}"#,
            Err("Someone else pays for this account."),
        ),
        ("503 Service Unavailable", "{}", Err(refusal(""))),
    ] {
        let (got, ()) = tokio::join!(
            client.stripe_link(Some("plus")),
            reply(&listener, "POST /v1/checkout ", status, json(body))
        );
        assert_eq!(got.as_deref().map_err(String::as_str), expected);
    }
    let (portal, ()) = tokio::join!(
        client.stripe_link(None),
        reply(&listener, "POST /v1/portal ", "200 OK", json(paid))
    );
    assert!(portal.is_ok());
}

#[tokio::test]
async fn speech_pause_is_distinct_from_user_limits_and_outages() {
    let root = tempfile::tempdir().unwrap();
    let (client, listener, _) = local_session(root.path(), Default::default()).await;
    for (status, reason, hint) in [
        ("503 Service Unavailable", "included_speech_paused", "Your minutes are unchanged"),
        ("503 Service Unavailable", "temporarily_unavailable", OFFLINE),
        ("403 Forbidden", "allowance_exhausted", "Check your reset date"),
    ] {
        let req = client.http.post(format!("{}/v1/transcriptions", client.base));
        let (result, ()) = tokio::join!(
            response::<serde_json::Value>(req),
            reply(&listener, "POST /v1/transcriptions ", status, serde_json::json!({"error":reason}))
        );
        assert!(result.unwrap_err().contains(hint));
    }
}

#[tokio::test]
async fn refused_answers_say_why_and_are_never_asked_again() {
    use commit_bird_ai::{openai::ABORTED_MESSAGE, request::AgentRequest, service::CUT_NOTE};
    let root = tempfile::tempdir().unwrap();
    let (client, listener, id) = local_session(root.path(), Default::default()).await;
    let answers = crate::account::answers::Answers::new(client.clone());
    let access = |included: u64, left: u64| {
        serde_json::json!({
            "id":id, "email":"test@example.test", "plan":"plus", "state":"active",
            "remainingSeconds":10, "includedSeconds":30, "speechProvider":"fixture",
            "resetsAt":"2027-01-01T00:00:00Z", "includedAnswers":included, "remainingAnswers":left
        })
    };
    let question = |length: usize| AgentRequest {
        instructions: "Answer.".into(),
        text: Some("x".repeat(length)),
        images: Vec::new(),
    };
    let ask = async |length: usize, cancel: &CancellationToken| {
        answers.answer(&question(length), &mut |_| {}, cancel.clone()).await
    };
    let going = CancellationToken::new();
    let error = |code: &str| serde_json::json!({ "error": code });
    for (status, body, now, expected) in [
        ("401 Unauthorized", error("sign_in_again"), None, SIGN_IN),
        ("404 Not Found", error("not_found"), None, NO_ANSWERS),
        ("409 Conflict", error("answers_not_enabled"), None, NO_ANSWERS),
        ("413 Payload Too Large", error("request_too_large"), None, "too long"),
        ("426 Upgrade Required", error("update_required"), None, UPDATE),
        ("429 Too Many Requests", error("retry_later"), None, BUSY),
        ("503 Service Unavailable", error("temporarily_unavailable"), None, "Retry shortly"),
        ("409 Conflict", error("already_submitted"), None, "Retry shortly"),
        ("403 Forbidden", error("allowance_exhausted"), Some(access(4, 0)), "They reset on Jan 1 (UTC)"),
        ("403 Forbidden", error("answers_not_included"), Some(access(0, 0)), "Your plan has no AI answers"),
        ("403 Forbidden", error("allowance_exhausted"), Some(access(4, 4)), "Refresh usage"),
    ] {
        let service = async {
            reply(&listener, "POST /v1/answers ", status, body).await;
            if let Some(access) = now {
                reply(&listener, "GET /v1/session ", "200 OK", serde_json::json!({ "access": access })).await;
            }
        };
        let (got, ()) = tokio::join!(ask(1, &going), service);
        let got = got.unwrap_err();
        assert!(got.contains(expected), "{status}: {got}");
    }
    let whole = serde_json::json!({"text":"Half", "cutOff":true, "access":access(4, 3)});
    let (got, ()) = tokio::join!(ask(1, &going), reply(&listener, "POST /v1/answers ", "200 OK", whole));
    assert_eq!(got.unwrap(), format!("Half{CUT_NOTE}"));
    assert_eq!(client.access.read().unwrap().as_ref().unwrap().remaining_answers, Some(3));
    // A question that is too long, stopped or no longer wanted reaches nobody.
    assert!(ask(240_000, &going).await.unwrap_err().contains("too long"));
    let stopped = CancellationToken::new();
    stopped.cancel();
    assert_eq!(ask(1, &stopped).await.unwrap_err(), ABORTED_MESSAGE);
    answers.dispose().await;
    assert_eq!(ask(1, &going).await.unwrap_err(), ABORTED_MESSAGE);
    let nobody = tokio::time::timeout(Duration::from_millis(200), listener.accept()).await;
    assert!(nobody.is_err());
}

#[tokio::test]
async fn a_failed_look_after_paying_keeps_included_transcription() {
    let root = tempfile::tempdir().unwrap();
    let (client, listener, id) = local_session(root.path(), Default::default()).await;
    // An older service sends neither the billing owner nor a list of plans.
    let session = serde_json::json!({"access":{
        "id":id, "email":"test@example.test", "plan":"free", "state":"active",
        "remainingSeconds":10, "includedSeconds":30, "speechProvider":"fixture",
        "resetsAt":Utc::now()
    }});
    let service = async {
        reply(&listener, "GET /v1/session ", "200 OK", session).await;
        reply(&listener, "GET /v1/plans ", "404 Not Found", ().into()).await;
        reply(&listener, "GET /v1/session ", "429 Too Many", ().into()).await;
    };
    let user = async {
        assert_eq!(client.look().await.unwrap(), Billing::default());
        assert_eq!(client.look().await.unwrap_err(), BUSY);
        assert!(client.access.read().unwrap().as_ref().unwrap().billing_owner);
    };
    tokio::join!(user, service);
}

#[test]
fn unavailable_transcription_names_its_own_cause() {
    let access = |state: &str, left: u64| {
        serde_json::from_value::<Access>(serde_json::json!({
            "id":Uuid::new_v4(), "email":"test@example.test", "plan":"plus", "state":state,
            "remainingSeconds":left, "includedSeconds":30, "speechProvider":"fixture",
            "resetsAt":"2027-01-01T00:00:00Z", "billingOwner":true
        }))
        .unwrap()
    };
    assert_eq!(access("active", 1).blocked(), None);
    let used_up = access("active", 0).blocked().unwrap();
    assert!(used_up.contains("used up") && used_up.contains("Jan 1 (UTC)"));
    assert!(access("disabled", 9).blocked().unwrap().contains("turned off"));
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

#[test]
fn a_changed_or_malformed_binding_cannot_replace_the_profile_during_sign_in() {
    let root = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemorySecretStore::default());
    let boot = || open(root.path().to_owned(), vault.clone());
    let client = boot().unwrap().client;
    let marker = root.path().join("account-binding.json");
    let other = serde_json::to_vec(&tag("another account")).unwrap();
    std::fs::write(&marker, &other).unwrap();
    let attempt = login();
    for link in [true, false] {
        assert!(client.activate(&attempt, link).is_err());
        assert_eq!(std::fs::read(&marker).unwrap(), other);
        assert!(vault.get(&client.key).unwrap().is_none());
    }
    for bad in [r#""""#, r#""invalid""#, "null", "{"] {
        std::fs::write(&marker, bad).unwrap();
        assert!(boot().is_err());
        assert!(!client.can_link(attempt.id));
        assert!(client.activate(&attempt, false).is_err());
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), bad);
    }
}

#[test]
fn incompatible_or_unavailable_account_folders_do_not_change_the_saved_login() {
    let root = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemorySecretStore::default());
    let boot = || open(root.path().to_owned(), vault.clone()).unwrap();
    let client = boot().client;
    let first = login();
    let second = login();
    client.activate(&first, false).unwrap();
    let current = boot();
    let before = vault.get(&client.key).unwrap().unwrap();
    let parent = root.path().join("profiles");
    let dir = parent.join(tag(&format!("{}/{}", client.base, second.id)));
    std::fs::write(&parent, b"existing").unwrap();
    assert!(!client.can_link(second.id));
    assert!(current.client.activate(&second, false).is_err());
    assert_eq!(std::fs::read(&parent).unwrap(), b"existing");
    std::fs::remove_file(&parent).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let marker = dir.join("profile-format");
    std::fs::write(&marker, b"2").unwrap();
    assert!(current.client.activate(&second, false).is_err());
    assert_eq!(std::fs::read(&marker).unwrap(), b"2");
    assert_eq!(vault.get(&client.key).unwrap().as_ref(), Some(&before));
    assert_eq!(boot().dir, current.dir);
    std::fs::write(&marker, b"1").unwrap();
    current.client.activate(&second, false).unwrap();
    assert_eq!(boot().dir, dir);
}

#[cfg(unix)]
#[test]
fn account_selection_rejects_redirected_folders_and_dangling_ownership_files() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemorySecretStore::default());
    let boot = || open(root.path().to_owned(), vault.clone());
    let client = boot().unwrap().client;
    let signed_in = login();
    client.activate(&signed_in, false).unwrap();
    let account = boot().unwrap().dir;
    let parent = root.path().join("profiles");
    let other = tempfile::tempdir().unwrap();
    symlink(other.path(), &parent).unwrap();
    assert!(boot().is_err());
    std::fs::remove_file(&parent).unwrap();
    std::fs::create_dir(&parent).unwrap();
    symlink(other.path(), &account).unwrap();
    assert!(boot().is_err());
    assert!(client.activate(&signed_in, false).is_err());
    vault.delete(&client.key).unwrap();
    symlink(
        other.path().join("missing"),
        root.path().join("account-binding.json"),
    )
    .unwrap();
    assert!(boot().is_err());
    assert_eq!(std::fs::read_dir(other.path()).unwrap().count(), 0);
}

#[test]
fn an_unversioned_profile_keeps_local_and_shared_work_across_account_switches() {
    use commit_bird_core::history::MeetingHistory;
    use commit_bird_core::workbench::{
        MeetingWorkspaces, PERSONAL_WORKSPACE, Project, ProjectStore, Repository, TicketEdit,
        TicketStore, WorkbenchSettings, Workspace, WorkspaceKind, WorkspaceStore, new_id,
        sessions::{CodeSession, SessionStore, SessionTree},
        settings::Appearance,
    };
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let vault = Arc::new(MemorySecretStore::default());
    let boot = || {
        profile::check(dir).unwrap();
        let user = open(dir.to_owned(), vault.clone()).unwrap();
        profile::check(&user.dir).unwrap();
        user
    };

    // All records predate the first format marker. Display names deliberately collide.
    let history = MeetingHistory::new(dir);
    let personal = history.add(1000, "Personal discussion").unwrap();
    let mut owners = WorkspaceStore::new(dir);
    let mut projects = ProjectStore::new(dir);
    let mut links = MeetingWorkspaces::new(dir);
    let mut tickets = TicketStore::new(dir);
    let mut sessions = SessionStore::new(dir);
    owners.load().unwrap();
    links.load().unwrap();
    projects.load().unwrap();
    tickets.load().unwrap();
    sessions.load().unwrap();
    let local = projects.save(Project::new("Checkout")).unwrap();
    let mut records = vec![];
    for (account, org) in [("alice", "acme"), ("bob", "orchard")] {
        let owner = owners
            .add(Workspace::new(
                WorkspaceKind::Organization,
                org,
                account,
                org,
            ))
            .unwrap();
        let meeting = history
            .add(2000, &format!("Private discussion at {org}"))
            .unwrap();
        links.set(&meeting.id, &owner.id, &owners).unwrap();
        let mut project = Project::new("Checkout");
        project.workspace = owner.id.clone();
        project.board_repository = Some(format!("{org}/board"));
        let mut repo = Repository::new("api");
        repo.github = Some(format!("{org}/api"));
        repo.path = Some(dir.join("local").join(org));
        project.repositories.push(repo.clone());
        let project = projects.save_in(project, &owners).unwrap();
        let ticket = tickets
            .add_manual(&owner.id, &project.id, "Fix checkout", "", Some(&repo.id))
            .unwrap();
        let ticket = tickets
            .edit(
                &ticket.id,
                TicketEdit {
                    description: Some(format!("Private edit for {org}")),
                    ..Default::default()
                },
            )
            .unwrap();
        let folder = dir.join("work").join(org);
        let session = sessions
            .save(CodeSession {
                id: new_id(),
                ticket_id: ticket.id.clone(),
                ticket_number: ticket.number,
                workspace: owner.id.clone(),
                folder: folder.clone(),
                created_at: 12,
                updated_at: 14,
                display_name: None,
                author_cli: Some("codex".into()),
                shell: None,
                closed: false,
                pair_sent: vec![],
                ticket_file_hash: None,
                findings_hash: None,
                worktrees: vec![SessionTree {
                    repository_id: repo.id,
                    name: repo.name,
                    github: repo.github,
                    original: repo.path.unwrap(),
                    path: folder.join("api"),
                    branch: format!("ticket-{}-checkout", ticket.number),
                    base_branch: "main".into(),
                    base_commit: "a".repeat(40),
                    no_change: false,
                    pull: None,
                }],
            })
            .unwrap();
        records.push((owner, meeting, project, ticket, session));
    }
    let settings = WorkbenchSettings {
        active_workspace: Some(records[1].0.id.clone()),
        appearance: Some(Appearance::White),
        ..Default::default()
    }
    .save(dir, &Default::default())
    .unwrap();
    assert!(!dir.join("profile-format").exists());
    let first = login();
    let second = login();
    let guest = boot();
    assert!(guest.client.can_link(first.id));
    // Abandoning this choice cannot create an ownership marker.
    drop(guest);
    assert!(!dir.join("account-binding.json").exists());
    boot().client.activate(&first, true).unwrap();
    let original = boot();
    assert_eq!(original.dir, dir);
    vault.delete(&original.client.key).unwrap();

    let assert_empty = |path: &Path| {
        assert!(MeetingHistory::new(path).list("").unwrap().is_empty());
        let mut projects = ProjectStore::new(path);
        projects.load().unwrap();
        assert!(projects.list().is_empty());
        let mut sessions = SessionStore::new(path);
        sessions.load().unwrap();
        assert!(sessions.list().is_empty());
        assert_eq!(
            WorkbenchSettings::load(path).unwrap(),
            WorkbenchSettings::default()
        );
    };
    let guest = boot();
    assert_empty(&guest.dir);
    guest.client.activate(&second, false).unwrap();
    let other = boot();
    assert_ne!(other.dir, guest.dir);
    assert_empty(&other.dir);
    let unrelated = ProjectStore::new(&other.dir)
        .save(Project::new("Checkout"))
        .unwrap();
    assert_eq!(boot().dir, other.dir);
    vault.delete(&other.client.key).unwrap();
    boot().client.activate(&first, false).unwrap();
    for _ in 0..2 {
        let restored = boot();
        assert_eq!(restored.dir, dir);
        let history = MeetingHistory::new(&restored.dir);
        let mut owners = WorkspaceStore::new(&restored.dir);
        let mut links = MeetingWorkspaces::new(&restored.dir);
        let mut projects = ProjectStore::new(&restored.dir);
        let mut tickets = TicketStore::new(&restored.dir);
        let mut sessions = SessionStore::new(&restored.dir);
        owners.load().unwrap();
        links.load().unwrap();
        projects.load().unwrap();
        tickets.load().unwrap();
        sessions.load().unwrap();
        assert_eq!(WorkbenchSettings::load(&restored.dir).unwrap(), settings);
        assert_eq!(history.list("").unwrap().len(), 3);
        assert_eq!(projects.list().len(), 3);
        assert_eq!(projects.get(&local.id).unwrap(), local);
        assert!(projects.get(&unrelated.id).is_err());
        assert_eq!(links.workspace_of(&personal.id), PERSONAL_WORKSPACE);
        assert_eq!(tickets.list().len(), 2);
        assert_eq!(sessions.list().len(), 2);
        for (owner, meeting, project, ticket, session) in &records {
            assert_eq!(&owners.get(&owner.id).unwrap(), owner);
            assert!(links.verify_owner(&owners, &meeting.id, &owner.id));
            assert_eq!(
                history.get(&meeting.id).unwrap().transcript,
                meeting.transcript
            );
            assert_eq!(&projects.get(&project.id).unwrap(), project);
            assert_eq!(&tickets.get(&ticket.id).unwrap(), ticket);
            assert_eq!(&sessions.get(&session.id).unwrap(), session);
        }
    }
}
