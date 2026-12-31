//! Cloud transcription, from the cloud parts of `tests/transcription.test.cjs`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::Multipart;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::serve;
use crate::stt::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Field {
    file_name: Option<String>,
    content_type: Option<String>,
    bytes: Vec<u8>,
}

#[derive(Clone, Default)]
struct Upload {
    hits: Arc<AtomicUsize>,
    auth: Arc<Mutex<Vec<String>>>,
    fields: Arc<Mutex<Vec<BTreeMap<String, Field>>>>,
}

impl Upload {
    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
    fn field(&self, request: usize, name: &str) -> Option<Field> {
        self.fields.lock().unwrap()[request].get(name).cloned()
    }
    fn text(&self, request: usize, name: &str) -> Option<String> {
        self.field(request, name).map(|field| String::from_utf8(field.bytes).unwrap())
    }
}

/// A transcription endpoint answering every upload with `respond()`.
async fn endpoint<F>(respond: F) -> (String, Upload)
where
    F: Fn() -> Response + Clone + Send + Sync + 'static,
{
    let upload = Upload::default();
    let seen = upload.clone();
    let router = Router::new().route(
        "/v1/audio/transcriptions",
        post(move |headers: HeaderMap, mut multipart: Multipart| {
            let respond = respond.clone();
            let seen = seen.clone();
            async move {
                seen.hits.fetch_add(1, Ordering::SeqCst);
                let auth = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or("");
                seen.auth.lock().unwrap().push(auth.to_string());
                let mut fields = BTreeMap::new();
                while let Some(field) = multipart.next_field().await.unwrap() {
                    let name = field.name().unwrap_or_default().to_string();
                    let file_name = field.file_name().map(str::to_string);
                    let content_type = field.content_type().map(str::to_string);
                    let bytes = field.bytes().await.unwrap().to_vec();
                    fields.insert(name, Field { file_name, content_type, bytes });
                }
                seen.fields.lock().unwrap().push(fields);
                respond()
            }
        }),
    );
    (format!("{}/v1/audio/transcriptions", serve(router).await), upload)
}

fn json(body: &'static str) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], body).into_response()
}

fn at(url: &str, target: SttTarget) -> SttTarget {
    SttTarget { url: url.to_string(), ..target }
}

async fn run(transcriber: &CloudTranscriber, wav: Vec<u8>) -> Result<String, String> {
    transcriber.transcribe(wav, "clip.wav", None, false, CancellationToken::new()).await
}

#[test]
fn provider_defaults_match_the_original_configuration() {
    let openai = SttTarget::openai("openai-key");
    assert_eq!(openai.url, "https://api.openai.com/v1/audio/transcriptions");
    assert_eq!(openai.model, "gpt-4o-mini-transcribe");
    let groq = SttTarget::groq("groq-key");
    assert_eq!(groq.url, "https://api.groq.com/openai/v1/audio/transcriptions");
    assert_eq!(groq.model, "whisper-large-v3-turbo");
}

// 'cloud adapter maps both providers to multipart English requests'
#[tokio::test]
async fn maps_both_providers_to_multipart_english_requests() {
    for target in [SttTarget::openai("openai-key"), SttTarget::groq("groq-key")] {
        let (url, upload) = endpoint(|| json("{\"text\":\" Hello meeting. \"}")).await;
        let provider = target.provider.clone();
        let model = target.model.clone();
        let transcriber = CloudTranscriber::new(at(&url, target), "en-US");
        assert_eq!(run(&transcriber, vec![0; 128]).await.unwrap(), "Hello meeting.");
        assert_eq!(upload.auth.lock().unwrap()[0], format!("Bearer {provider}-key"));
        assert_eq!(upload.text(0, "model").unwrap(), model);
        assert_eq!(upload.text(0, "language").unwrap(), "en");
        assert_eq!(upload.text(0, "response_format").unwrap(), "json");
        let file = upload.field(0, "file").unwrap();
        assert_eq!(file.file_name.as_deref(), Some("clip.wav"));
        assert_eq!(file.content_type.as_deref(), Some("audio/wav"));
        assert_eq!(file.bytes.len(), 128);
        assert_eq!(upload.field(0, "prompt"), None);
        transcriber.dispose();
    }
}

#[tokio::test]
async fn sends_an_explicit_prompt_and_the_audio_language() {
    let (url, upload) = endpoint(|| json("{\"text\":\"Olá\"}")).await;
    let transcriber = CloudTranscriber::new(at(&url, SttTarget::openai("key")), "pt-BR");
    assert_eq!(transcriber.language(), "pt");
    let text = transcriber
        .transcribe(vec![0; 128], "0001.wav", Some("the end of what was said"), false, CancellationToken::new())
        .await;
    assert_eq!(text.unwrap(), "Olá");
    assert_eq!(upload.text(0, "language").unwrap(), "pt");
    assert_eq!(upload.text(0, "prompt").unwrap(), "the end of what was said");
    transcriber.transcribe(vec![0; 128], "0002.wav", Some(""), false, CancellationToken::new()).await.unwrap();
    assert_eq!(upload.field(1, "prompt"), None, "an empty prompt is not sent");
    assert_eq!(CloudTranscriber::new(SttTarget::openai("key"), "").language(), "en");
}

// 'cloud adapter rejects empty audio, malformed output, and HTTP failures'
#[tokio::test]
async fn rejects_empty_audio_malformed_output_and_http_failures() {
    let (url, upload) = endpoint(|| json("{\"text\":\"unused\"}")).await;
    let transcriber = CloudTranscriber::new(at(&url, SttTarget::openai("key")), "en-US");
    let error = run(&transcriber, vec![0; 44]).await.unwrap_err();
    assert!(error.contains("audio is empty"));
    assert_eq!(upload.hits(), 0, "must not upload empty audio");

    type Case = (fn() -> Response, &'static str);
    let cases: [Case; 6] = [
        (|| json("{\"text\":\" \"}"), "Transcription came back empty."),
        (|| json("{\"text\":123}"), "Transcription came back empty."),
        (|| json("null"), "Transcription came back empty."),
        (|| "bad json".into_response(), "The transcription provider returned an invalid response. Try again."),
        (
            || (StatusCode::UNAUTHORIZED, "invalid key").into_response(),
            "Transcription failed (401). Check your transcription key and provider access in Settings.",
        ),
        (
            || (StatusCode::INTERNAL_SERVER_ERROR, "x".repeat(500)).into_response(),
            "Transcription failed (500). The provider is temporarily unavailable. Try again shortly.",
        ),
    ];
    for (respond, expected) in cases {
        let (url, _) = endpoint(respond).await;
        let transcriber = CloudTranscriber::new(at(&url, SttTarget::openai("key")), "en-US");
        let error = run(&transcriber, vec![0; 128]).await.unwrap_err();
        assert_eq!(error, expected);
    }
}

#[tokio::test]
async fn live_requests_allow_empty_text() {
    let (url, _) = endpoint(|| json("{\"text\":\" \"}")).await;
    let transcriber = CloudTranscriber::new(at(&url, SttTarget::groq("key")), "en-US");
    let text = transcriber.transcribe(vec![0; 128], "0001.wav", None, true, CancellationToken::new()).await;
    assert_eq!(text.unwrap(), "");
}

/// An endpoint that announces each upload and never answers.
async fn hanging() -> (String, Arc<Notify>) {
    let started = Arc::new(Notify::new());
    let notify = started.clone();
    let router = Router::new().route(
        "/v1/audio/transcriptions",
        post(move || {
            let notify = notify.clone();
            async move {
                notify.notify_one();
                std::future::pending::<StatusCode>().await
            }
        }),
    );
    (format!("{}/v1/audio/transcriptions", serve(router).await), started)
}

// 'cloud shutdown cancels an in-flight upload'
#[tokio::test]
async fn shutdown_cancels_an_in_flight_upload() {
    let (url, started) = hanging().await;
    let transcriber = Arc::new(CloudTranscriber::new(at(&url, SttTarget::openai("key")), "en-US"));
    let job = {
        let transcriber = transcriber.clone();
        tokio::spawn(async move { run(&transcriber, vec![0; 128]).await })
    };
    started.notified().await;
    transcriber.dispose();
    let error = job.await.unwrap().unwrap_err();
    assert!(error.contains("cancelled or timed out"));
    assert_eq!(error, ABORTED_MESSAGE);
}

#[tokio::test]
async fn cancellation_and_timeout_abort_the_upload() {
    let (url, started) = hanging().await;
    let transcriber = CloudTranscriber::new(at(&url, SttTarget::openai("key")), "en-US");
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        started.notified().await;
        trigger.cancel();
    });
    let error = transcriber.transcribe(vec![0; 128], "clip.wav", None, false, cancel).await.unwrap_err();
    assert_eq!(error, ABORTED_MESSAGE);

    let (url, _) = hanging().await;
    let transcriber =
        CloudTranscriber::new(at(&url, SttTarget::openai("key")), "en-US").with_timeout(Duration::from_millis(100));
    assert_eq!(run(&transcriber, vec![0; 128]).await.unwrap_err(), ABORTED_MESSAGE);
}

// 'disposing during file preparation prevents a later upload'
#[tokio::test]
async fn disposing_prevents_a_later_upload() {
    let (url, upload) = endpoint(|| json("{\"text\":\"unused\"}")).await;
    let transcriber = CloudTranscriber::new(at(&url, SttTarget::openai("key")), "en-US");
    transcriber.dispose();
    let error = run(&transcriber, vec![0; 128]).await.unwrap_err();
    assert!(error.contains("cancelled"));
    assert_eq!(error, CANCELLED_MESSAGE);
    assert_eq!(upload.hits(), 0, "a disposed adapter must not begin an upload");
}

// 'factory creates the selected adapter and rejects missing cloud keys'
#[test]
fn factory_rejects_missing_cloud_keys() {
    for target in [SttTarget::openai(""), SttTarget::groq("")] {
        let error = CloudTranscriber::create(target, "en-US").err().unwrap();
        assert!(error.contains("STT_PROVIDER_API_KEY is not set"));
    }
    assert!(CloudTranscriber::create(SttTarget::groq("key"), "en-US").is_ok());
}

#[tokio::test]
async fn provider_errors_never_echo_private_fields_or_request_urls() {
    const KEY: &str = "synthetic-key-marker";
    const PROMPT: &str = "synthetic-meeting-prompt";
    const AUDIO: &[u8] = b"synthetic-private-speech-never-from-a-real-microphone";
    const FILE: &str = "synthetic-private-name.wav";
    let (url, upload) = endpoint(|| {
        let echo = format!("{KEY} {PROMPT} {FILE} {}", String::from_utf8_lossy(AUDIO));
        (StatusCode::TOO_MANY_REQUESTS, echo).into_response()
    })
    .await;
    let target = at(&format!("{url}?private=synthetic-query"), SttTarget::openai(KEY));
    assert_eq!(format!("{target:?}"), "SttTarget { configured: true, .. }");
    let cloud = CloudTranscriber::new(target, "en");
    let error =
        cloud.transcribe(AUDIO.to_vec(), FILE, Some(PROMPT), false, CancellationToken::new()).await.unwrap_err();
    assert_eq!(upload.field(0, "file").unwrap().bytes, AUDIO);
    assert_eq!(upload.text(0, "prompt").as_deref(), Some(PROMPT));
    assert_eq!(error, "Transcription failed (429). Wait a moment before retrying or check your provider quota.");

    let unavailable =
        CloudTranscriber::new(at("invalid://synthetic-host/private-path?secret=value", SttTarget::groq(KEY)), "en");
    let error = run(&unavailable, AUDIO.to_vec()).await.unwrap_err();
    assert_eq!(error, "Could not reach the transcription provider. Check your connection and retry.");
}

#[tokio::test]
async fn redirects_cannot_replay_an_upload_to_a_second_endpoint() {
    let (other, second) = endpoint(|| json(r#"{"text":"unexpected"}"#)).await;
    let (url, first) =
        endpoint(move || (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, other.clone())]).into_response()).await;
    let cloud = CloudTranscriber::new(at(&url, SttTarget::groq("key")), "en");
    let error = run(&cloud, vec![1; 90]).await.unwrap_err();
    assert_eq!(error, "Transcription failed (307). The upload was redirected. Check the provider address.");
    assert_eq!(first.hits(), 1);
    assert_eq!(second.hits(), 0);
}

#[tokio::test]
async fn reply_limit_applies_with_or_without_a_declared_length() {
    use axum::body::Body;
    use futures_util::stream;
    for streamed in [false, true] {
        for extra in [0, 1] {
            let (url, _) = endpoint(move || {
                let mut json = br#"{"text":"bounded"}"#.to_vec();
                json.resize(128 * 1024 + extra, b' ');
                if !streamed {
                    return json.into_response();
                }
                let rest = json.split_off(96 * 1024);
                let parts = [Ok::<_, std::io::Error>(json), Ok(rest)];
                Body::from_stream(stream::iter(parts)).into_response()
            })
            .await;
            let cloud = CloudTranscriber::new(at(&url, SttTarget::groq("key")), "en");
            let result = run(&cloud, vec![1; 90]).await;
            if extra == 0 {
                assert_eq!(result.unwrap(), "bounded");
            } else {
                assert_eq!(
                    result.unwrap_err(),
                    "The transcription provider returned too much data. Try a shorter clip."
                );
            }
        }
    }
}

#[test]
fn local_speech_keeps_text_and_recognized_instructions_but_hides_diagnostic_details() {
    assert_eq!(local_reply(r#"{"ok":true,"text":" hello "}"#), Ok("hello".into()));
    assert_eq!(local_reply(r#"{"ok":true,"text":""}"#), Ok(String::new()));
    assert!(local_reply("READY").is_err());
    let helper = include_str!("../../../../../native/speech-transcribe/main.swift");
    for instruction in [
        "Speech Recognition was denied. In System Settings, allow Commit Bird Speech.",
        "SpeechAnalyzer transcription for this language is unavailable on this Mac. macOS 26+ is required.",
        "Could not download the on-device speech model. Check the network and try again.",
    ] {
        assert!(helper.contains(instruction));
        let response = serde_json::json!({ "ok": false, "error": instruction });
        assert_eq!(local_reply(&response.to_string()).unwrap_err(), instruction);
    }
    let reply = r#"{"ok":false,"error":"Speech Recognition was denied. /private/marker/meeting.wav"}"#;
    assert_eq!(
        local_reply(reply).unwrap_err(),
        "On-device transcription failed. Check Speech Recognition access and the selected language."
    );
}

#[tokio::test]
async fn distinguish_exhausted_credit_from_throttling_without_echoing_provider_text() {
    for (status, code, expected) in [
        (429, "insufficient_quota", "quota exhausted"),
        (429, "credit_balance_exhausted", "quota exhausted"),
        (429, "rate_limit_exceeded", "Too many requests"),
        (403, "insufficient_permissions", "create audio transcriptions"),
        (404, "model_not_found", "cannot access"),
        (429, "private-echo", "provider quota"),
    ] {
        let (url, _) = endpoint(move || {
            let error = serde_json::json!({"error":{"code":code, "message":"private-echo"}});
            (StatusCode::from_u16(status).unwrap(), error.to_string()).into_response()
        }).await;
        let cloud = CloudTranscriber::new(at(&url, SttTarget::openai("key")), "pt-BR");
        let error = run(&cloud, vec![0; 128]).await.unwrap_err();
        assert!(error.contains(expected));
        assert!(!error.contains("private-echo"));
        assert_eq!(cloud_diagnostic(&error).as_ref(), Some(&error));
        assert_eq!(cloud_diagnostic(&format!("{error} private-echo")), None);
    }
    assert_eq!(cloud_diagnostic("private-echo"), None);
}

const KEY: &str = "synthetic-connection-check";

#[tokio::test]
async fn connection_is_a_bodyless_metadata_get_and_sample_is_only_generated_silence() {
    for target in [SttTarget::openai(KEY), SttTarget::groq(KEY)] {
        let model = target.model.clone();
        let router = Router::new().route(&format!("/v1/models/{model}"),
            axum::routing::get(move |headers: HeaderMap, body: String| async move {
                assert!(body.is_empty());
                assert_eq!(headers[header::AUTHORIZATION], format!("Bearer {KEY}"));
                axum::Json(serde_json::json!({"id": model}))
            }));
        let url = format!("{}/v1/audio/transcriptions",serve(router).await);
        let t = CloudTranscriber::new(at(&url,target.clone()),"en");
        t.check(false,CancellationToken::new()).await.unwrap();

        let (url, upload) = endpoint(|| json(r#"{"text":"ignored"}"#)).await;
        let t = CloudTranscriber::new(at(&url,target),"en");
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(t.check(true,cancelled).await.is_err());
        assert_eq!(upload.hits(),0);
        t.check(true,CancellationToken::new()).await.unwrap();
        assert_eq!(upload.hits(),1);
        assert_eq!(upload.field(0,"file").unwrap().bytes,crate::audio::wav_bytes(&[0;16_000],16_000,1));
        assert_eq!(upload.field(0,"prompt"),None);
    }
}

#[tokio::test]
async fn check_returns_only_known_categories_and_rejects_bad_envelopes() {
    for (status, code, hint) in [
        (401,"invalid_api_key","Key rejected"), (403,"insufficient_permissions","lookup denied"),
        (404,"model_not_found","unavailable"), (429,"rate_limit_exceeded","Rate limit"),
        (429,"insufficient_quota","quota exhausted"), (503,"","temporarily"), (302,"","Redirect"),
        (200,"","Unexpected"),
    ] {
        let target = SttTarget::groq(KEY);
        let router = Router::new().route(&format!("/v1/models/{}",target.model),
            axum::routing::get(move || async move {
                (StatusCode::from_u16(status).unwrap(),
                    axum::Json(serde_json::json!({"error":{"code":code,"message":KEY}})))
            }));
        let url = format!("{}/v1/audio/transcriptions",serve(router).await);
        let error = CloudTranscriber::new(at(&url,target),"en").check(false,CancellationToken::new()).await.unwrap_err();
        assert!(error.contains(hint) && !error.contains(KEY),"{error}");
    }
    let (url,_) = endpoint(|| json("{}")).await;
    assert!(CloudTranscriber::new(at(&url,SttTarget::openai(KEY)),"en")
        .check(true,CancellationToken::new()).await.is_err());
    let router = Router::new().fallback(|| async { std::future::pending::<String>().await });
    let url = format!("{}/v1/audio/transcriptions",serve(router).await);
    let t = CloudTranscriber::new(at(&url,SttTarget::openai(KEY)),"en").with_timeout(Duration::from_millis(50));
    assert!(t.check(false,CancellationToken::new()).await.unwrap_err().contains("timed out"));
}
