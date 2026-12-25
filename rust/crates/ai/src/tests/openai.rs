//! The OpenAI adapter, from `tests/providers.test.cjs`, against an in-process mock.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::serve;
use crate::openai::*;
use crate::request::{AgentRequest, ImageInput};

#[derive(Clone, Default)]
struct Seen {
    hits: Arc<AtomicUsize>,
    bodies: Arc<Mutex<Vec<Value>>>,
    paths: Arc<Mutex<Vec<String>>>,
    auth: Arc<Mutex<Vec<String>>>,
}

impl Seen {
    fn record(&self, path: &str, headers: &HeaderMap, body: &[u8]) -> usize {
        self.paths.lock().unwrap().push(path.to_string());
        self.auth
            .lock()
            .unwrap()
            .push(headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or("").to_string());
        self.bodies.lock().unwrap().push(serde_json::from_slice(body).unwrap_or(Value::Null));
        self.hits.fetch_add(1, Ordering::SeqCst) + 1
    }
    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
    fn body(&self, index: usize) -> Value {
        self.bodies.lock().unwrap()[index].clone()
    }
}

/// `streamingClient` of the original test: every choice as one SSE event, then [DONE].
fn events(choices: &[Value]) -> String {
    let mut out: String = choices.iter().map(|choice| format!("data: {}\n\n", json!({ "choices": [choice] }))).collect();
    out.push_str("data: [DONE]\n\n");
    out
}

fn sse(body: impl Into<Body>) -> Response {
    ([(header::CONTENT_TYPE, "text/event-stream")], body.into()).into_response()
}

/// A mock whose `n`-th request (1-based) is answered by `respond(n)`.
async fn mock<F>(respond: F) -> (String, Seen)
where
    F: Fn(usize) -> Response + Clone + Send + Sync + 'static,
{
    let seen = Seen::default();
    let state = seen.clone();
    let router = Router::new().route(
        "/v1/chat/completions",
        post(move |uri: axum::http::Uri, headers: HeaderMap, body: Bytes| {
            let respond = respond.clone();
            let seen = state.clone();
            async move {
                let hit = seen.record(uri.path(), &headers, &body);
                respond(hit)
            }
        }),
    );
    (format!("{}/v1", serve(router).await), seen)
}

async fn streaming(choices: Vec<Value>) -> (String, Seen) {
    let body = events(&choices);
    mock(move |_| sse(body.clone())).await
}

fn provider(base_url: &str, model: &str) -> OpenAiProvider {
    OpenAiProvider::new("key", model, base_url).with_retry_delay(Duration::from_millis(10))
}

fn text_request(instructions: &str, text: &str) -> AgentRequest {
    AgentRequest { instructions: instructions.into(), text: Some(text.into()), images: Vec::new() }
}

async fn answer(provider: &OpenAiProvider, request: &AgentRequest) -> Result<String, String> {
    provider.answer(request, |_| {}, CancellationToken::new()).await
}

// 'OpenAI adapter streams full text, maps images, and sends no earlier context or tools'
#[tokio::test]
async fn streams_full_text_maps_images_and_sends_no_earlier_context_or_tools() {
    let (url, seen) = streaming(vec![
        json!({ "delta": { "content": " Hello" }, "index": 0, "finish_reason": null }),
        json!({ "delta": { "content": " world " }, "index": 0, "finish_reason": null }),
        json!({ "delta": {}, "index": 0, "finish_reason": "stop" }),
    ])
    .await;
    let provider = provider(&url, "gpt-4.1-mini");
    let mut updates = Vec::new();
    let result = provider
        .answer(&text_request("Answer", "Transcript"), |text| updates.push(text.to_string()), CancellationToken::new())
        .await;
    assert_eq!(result.unwrap(), "Hello world");
    assert_eq!(updates, vec![" Hello", " Hello world "]);
    let screenshot = AgentRequest {
        instructions: "Screenshot only".into(),
        text: None,
        images: vec![ImageInput { base64: "cG5n".into(), mime: "image/png".into() }],
    };
    answer(&provider, &screenshot).await.unwrap();
    assert_eq!(seen.paths.lock().unwrap()[0], "/v1/chat/completions");
    assert_eq!(seen.auth.lock().unwrap()[0], "Bearer key");
    let first = seen.body(0);
    assert_eq!(
        first["messages"],
        json!([{ "role": "system", "content": "Answer" }, { "role": "user", "content": [{ "type": "text", "text": "Transcript" }] }])
    );
    assert_eq!(
        seen.body(1)["messages"],
        json!([
            { "role": "system", "content": "Screenshot only" },
            { "role": "user", "content": [{ "type": "image_url", "image_url": { "url": "data:image/png;base64,cG5n" } }] },
        ])
    );
    assert_eq!(first["stream"], true);
    assert_eq!(first["model"], "gpt-4.1-mini");
    assert!(first.get("tools").is_none());
    assert!(first.get("reasoning_effort").is_none());
    provider.dispose();
}

#[tokio::test]
async fn empty_text_sends_no_text_part() {
    let (url, seen) = streaming(vec![json!({ "delta": { "content": "ok" } })]).await;
    let provider = provider(&url, "gpt-4.1-mini");
    answer(&provider, &text_request("Answer", "")).await.unwrap();
    assert_eq!(seen.body(0)["messages"][1]["content"], json!([]));
}

// 'OpenAI adapter reports refusals, empty answers, truncated and filtered output'
#[tokio::test]
async fn reports_refusals_empty_answers_truncated_and_filtered_output() {
    for (choice, message) in [
        (json!({ "delta": { "refusal": "No" } }), REFUSAL_MESSAGE),
        (json!({ "delta": {} }), EMPTY_MESSAGE),
        (json!({ "delta": { "content": "partial" }, "finish_reason": "length" }), LENGTH_MESSAGE),
        (json!({ "delta": {}, "finish_reason": "content_filter" }), CONTENT_FILTER_MESSAGE),
    ] {
        let (url, _) = streaming(vec![choice]).await;
        let provider = provider(&url, "gpt-4.1-mini");
        assert_eq!(answer(&provider, &text_request("Answer", "test")).await.unwrap_err(), message);
    }
    assert!(REFUSAL_MESSAGE.contains("declined"));
    assert!(EMPTY_MESSAGE.contains("empty response"));
    assert!(LENGTH_MESSAGE.contains("output limit"));
    assert!(CONTENT_FILTER_MESSAGE.contains("content filter"));
}

#[tokio::test]
async fn partial_text_reaches_on_text_before_a_length_error() {
    let (url, _) = streaming(vec![json!({ "delta": { "content": "partial" }, "finish_reason": "length" })]).await;
    let provider = provider(&url, "gpt-4.1-mini");
    let mut updates = Vec::new();
    let result = provider
        .answer(&text_request("Answer", "test"), |text| updates.push(text.to_string()), CancellationToken::new())
        .await;
    assert_eq!(result.unwrap_err(), LENGTH_MESSAGE);
    assert_eq!(updates, vec!["partial"]);
}

// 'OpenAI adapter surfaces HTTP failures'
#[tokio::test]
async fn surfaces_http_failures_with_their_status() {
    let (url, seen) = mock(|_| {
        (StatusCode::UNAUTHORIZED, json!({ "error": { "message": "Invalid key" } }).to_string()).into_response()
    })
    .await;
    let provider = provider(&url, "gpt-4.1-mini");
    let error = answer(&provider, &text_request("Answer", "test")).await.unwrap_err();
    assert!(error.contains("401"));
    assert_eq!(error, "Assistant request failed (401). Check your assistant key and provider access in Settings.");
    assert_eq!(seen.hits(), 1, "401 is not retried");
}

#[tokio::test]
async fn provider_errors_never_repeat_meeting_data() {
    for (status, body, expected) in [
        (500, "synthetic-private-meeting", "Assistant request failed (500). The provider is temporarily unavailable. Try again shortly."),
        (500, "", "Assistant request failed (500). The provider is temporarily unavailable. Try again shortly."),
        (400, r#"{"error":"synthetic-prompt"}"#, "Assistant request failed (400). Check the selected model and request settings."),
        (422, r#"{"detail":"synthetic-screen"}"#, "Assistant request failed (422). Check the selected model and request settings."),
        (403, r#"{"error":{"message":"synthetic-key"}}"#, "Assistant request failed (403). Check your assistant key and provider access in Settings."),
    ] {
        let (url, _) = mock(move |_| {
            (StatusCode::from_u16(status).unwrap(), [("x-should-retry", "false")], body).into_response()
        })
        .await;
        let error = answer(&provider(&url, "m"), &text_request("Answer", "test")).await.unwrap_err();
        assert_eq!(error, expected);
    }
}

#[tokio::test]
async fn prompts_and_images_are_never_replayed_at_a_redirect() {
    let (other, second) = mock(|_| sse("data: [DONE]\n\n")).await;
    let (url, first) = mock(move |_| {
        let destination = format!("{other}/chat/completions");
        (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, destination)]).into_response()
    }).await;
    let mut request = text_request("instructions", "synthetic prompt");
    request.images.push(ImageInput::png(b"synthetic screen"));
    let error = answer(&provider(&url, "m"), &request).await.unwrap_err();
    assert_eq!(error, "Assistant request failed (307). The request was redirected. Check the provider address.");
    assert_eq!(first.hits(), 1);
    assert_eq!(second.hits(), 0);
}

#[tokio::test]
async fn stream_errors_hide_echoed_prompts_and_data() {
    for body in [
        "data: {\"error\":{\"message\":\"synthetic-secret\"}}\n\n",
        "data: {\"type\":\"error\",\"message\":\"synthetic-prompt\"}\n\n",
        "event: error\ndata: {\"choices\":[{\"delta\":{\"content\":\"synthetic-transcript\"}}]}\n\n",
    ] {
        let (url, _) = mock(move |_| sse(body)).await;
        let error = answer(&provider(&url, "m"), &text_request("A", "t")).await.unwrap_err();
        assert_eq!(error, "The assistant returned a stream error. Try again.");
    }
}

// maxRetries: 1
#[tokio::test]
async fn retries_server_errors_once() {
    let body = events(&[json!({ "delta": { "content": "Recovered" } })]);
    let (url, seen) = mock(move |hit| {
        if hit == 1 { (StatusCode::INTERNAL_SERVER_ERROR, "busy").into_response() } else { sse(body.clone()) }
    })
    .await;
    assert_eq!(answer(&provider(&url, "m"), &text_request("Answer", "test")).await.unwrap(), "Recovered");
    assert_eq!(seen.hits(), 2);

    let (url, seen) = mock(|_| (StatusCode::SERVICE_UNAVAILABLE, "down").into_response()).await;
    assert_eq!(answer(&provider(&url, "m"), &text_request("Answer", "test")).await.unwrap_err(), "Assistant request failed (503). The provider is temporarily unavailable. Try again shortly.");
    assert_eq!(seen.hits(), 2, "one retry, then the error");

    let (url, seen) = mock(|hit| {
        if hit == 1 {
            (StatusCode::BAD_REQUEST, [("x-should-retry", "true"), ("retry-after-ms", "5")], "again").into_response()
        } else {
            (StatusCode::TOO_MANY_REQUESTS, "slow down").into_response()
        }
    })
    .await;
    assert_eq!(answer(&provider(&url, "m"), &text_request("Answer", "test")).await.unwrap_err(), "Assistant request failed (429). Wait a moment before retrying or check your provider quota.");
    assert_eq!(seen.hits(), 2);
}

#[tokio::test]
async fn times_out_waiting_for_headers_then_retries_once() {
    let seen = Seen::default();
    let counter = seen.clone();
    let router = Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let counter = counter.clone();
            async move {
                counter.hits.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_secs(30)).await;
                StatusCode::OK
            }
        }),
    );
    let url = format!("{}/v1", serve(router).await);
    let provider = provider(&url, "m").with_timeout(Duration::from_millis(150));
    let started = std::time::Instant::now();
    assert_eq!(answer(&provider, &text_request("Answer", "test")).await.unwrap_err(), TIMEOUT_MESSAGE);
    assert_eq!(seen.hits(), 2);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn connection_failures_are_connection_errors() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let provider = provider(&format!("http://{address}/v1"), "m");
    assert_eq!(answer(&provider, &text_request("Answer", "test")).await.unwrap_err(), CONNECTION_MESSAGE);
}

/// A mock that announces each request and never answers.
async fn hanging() -> (String, Arc<Notify>) {
    let started = Arc::new(Notify::new());
    let notify = started.clone();
    let router = Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let notify = notify.clone();
            async move {
                notify.notify_one();
                std::future::pending::<StatusCode>().await
            }
        }),
    );
    (format!("{}/v1", serve(router).await), started)
}

// 'OpenAI adapter aborts active requests on shutdown'
#[tokio::test]
async fn aborts_active_requests_on_shutdown() {
    let (url, started) = hanging().await;
    let provider = Arc::new(provider(&url, "m"));
    let answering = {
        let provider = provider.clone();
        tokio::spawn(async move { answer(&provider, &text_request("Answer", "test")).await })
    };
    started.notified().await;
    provider.dispose();
    let error = answering.await.unwrap().unwrap_err();
    assert!(error.to_lowercase().contains("abort"));
    assert_eq!(error, ABORTED_MESSAGE);

    // The adapter still serves later requests, like the original after dispose().
    let (url, _) = streaming(vec![json!({ "delta": { "content": "Again" } })]).await;
    let fresh = OpenAiProvider::new("key", "m", url.as_str());
    fresh.dispose();
    assert_eq!(answer(&fresh, &text_request("Answer", "test")).await.unwrap(), "Again");
}

#[tokio::test]
async fn cancellation_aborts_before_and_during_a_request() {
    let (url, seen) = streaming(vec![json!({ "delta": { "content": "x" } })]).await;
    let cancel = CancellationToken::new();
    cancel.cancel();
    let provider_ = provider(&url, "m");
    let error = provider_.answer(&text_request("Answer", "test"), |_| {}, cancel).await.unwrap_err();
    assert_eq!(error, ABORTED_MESSAGE);
    assert_eq!(seen.hits(), 0, "a cancelled request never reaches the server");

    let (url, started) = hanging().await;
    let provider_ = provider(&url, "m");
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        started.notified().await;
        trigger.cancel();
    });
    let error = provider_.answer(&text_request("Answer", "test"), |_| {}, cancel).await.unwrap_err();
    assert_eq!(error, ABORTED_MESSAGE);
}

#[tokio::test]
async fn cancellation_mid_stream_aborts() {
    let router = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            let first = futures_util::stream::once(async {
                Ok::<_, std::io::Error>(Bytes::from("data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n"))
            });
            let rest = futures_util::stream::once(async {
                tokio::time::sleep(Duration::from_secs(30)).await;
                Ok::<_, std::io::Error>(Bytes::from("data: [DONE]\n\n"))
            });
            sse(Body::from_stream(futures_util::StreamExt::chain(first, rest)))
        }),
    );
    let url = format!("{}/v1", serve(router).await);
    let provider = provider(&url, "m");
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let result = provider
        .answer(
            &text_request("Answer", "test"),
            move |text| {
                assert_eq!(text, "Hi");
                trigger.cancel();
            },
            cancel,
        )
        .await;
    assert_eq!(result.unwrap_err(), ABORTED_MESSAGE);
}

// 'new meeting models stream text and images with supported reasoning effort, without
// changing legacy or custom requests'
#[tokio::test]
async fn reasoning_effort_table() {
    for (model, effort) in [
        ("gpt-6.2-sol", Some("low")),
        ("gpt-6.1-terra", Some("low")),
        ("gpt-6-luna", Some("low")),
        ("gpt-6.2-astra", Some("medium")),
        ("gpt-5.4-mini", Some("none")),
        ("gpt-4.1-mini", None),
        ("custom-model", None),
    ] {
        let (url, seen) =
            streaming(vec![json!({ "delta": { "content": "Answer" }, "finish_reason": "stop" })]).await;
        let provider = OpenAiProvider::new("test-key", model, url.as_str());
        let request = AgentRequest {
            instructions: "Meeting mode".into(),
            text: Some("Transcript".into()),
            images: vec![ImageInput { base64: "cG5n".into(), mime: "image/png".into() }],
        };
        assert_eq!(answer(&provider, &request).await.unwrap(), "Answer");
        let body = seen.body(0);
        assert_eq!(body["model"], model);
        assert_eq!(body.get("reasoning_effort").and_then(Value::as_str), effort);
        assert_eq!(body["messages"][1]["content"][1]["image_url"]["url"], "data:image/png;base64,cG5n");
        assert!(body.get("temperature").is_none());
        assert!(body.get("tools").is_none());
        let keys: Vec<&str> = body.as_object().unwrap().keys().map(String::as_str).collect();
        assert!(keys.iter().all(|key| ["model", "reasoning_effort", "messages", "stream"].contains(key)));
    }
}

#[tokio::test]
async fn stream_errors_and_split_events() {
    let (url, _) = mock(|_| sse("data: {\"error\":{\"message\":\"Overloaded\"}}\n\n")).await;
    assert_eq!(answer(&provider(&url, "m"), &text_request("A", "t")).await.unwrap_err(), "The assistant returned a stream error. Try again.");

    // Events and a multi-byte character split across reads; CRLF line endings.
    let raw = "data: {\"choices\":[{\"delta\":{\"content\":\"Olá \"}}]}\r\n\r\n: keep-alive\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"mundo\"}}]}\r\n\r\ndata: [DONE]\r\n\r\n";
    let bytes = raw.as_bytes().to_vec();
    let router = Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let pieces: Vec<Result<Bytes, std::io::Error>> =
                bytes.chunks(7).map(|piece| Ok(Bytes::copy_from_slice(piece))).collect();
            let stream = futures_util::StreamExt::then(futures_util::stream::iter(pieces), |piece| async move {
                tokio::time::sleep(Duration::from_millis(2)).await;
                piece
            });
            async move { sse(Body::from_stream(stream)) }
        }),
    );
    let url = format!("{}/v1", serve(router).await);
    let mut updates = Vec::new();
    let result =
        provider(&url, "m").answer(&text_request("A", "t"), |t| updates.push(t.to_string()), CancellationToken::new()).await;
    assert_eq!(result.unwrap(), "Olá mundo");
    assert_eq!(updates, vec!["Olá ", "Olá mundo"]);
}

#[test]
fn sse_decoder_handles_every_split_point() {
    let raw = "event: message\ndata: {\"a\":\"é\"}\n\n:comment\ndata: line1\r\ndata:line2\r\rdata: [DONE]\n\n";
    let expected = vec![
        SseEvent { event: Some("message".into()), data: "{\"a\":\"é\"}".into() },
        SseEvent { event: None, data: "line1\nline2".into() },
        SseEvent { event: None, data: "[DONE]".into() },
    ];
    let bytes = raw.as_bytes();
    for split in 0..=bytes.len() {
        let mut decoder = SseDecoder::default();
        let mut events = decoder.push(&bytes[..split]);
        events.extend(decoder.push(&bytes[split..]));
        assert_eq!(events, expected, "split at {split}");
    }
}
