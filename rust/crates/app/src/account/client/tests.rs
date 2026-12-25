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
    }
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
