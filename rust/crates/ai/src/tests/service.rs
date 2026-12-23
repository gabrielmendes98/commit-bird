//! `AgentService` and the factory, from `tests/providers.test.cjs`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::future::BoxFuture;
use serde_json::json;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::request::AgentRequest;
use crate::service::*;

#[derive(Clone, Default)]
struct Counters {
    creates: Arc<AtomicUsize>,
    warms: Arc<AtomicUsize>,
    disposes: Arc<AtomicUsize>,
}

impl Counters {
    fn get(counter: &AtomicUsize) -> usize {
        counter.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
struct Fake {
    counters: Counters,
    fail_warm: bool,
    gate: Option<Arc<Notify>>,
    forbid_answer: bool,
    expected: Option<AgentRequest>,
}

impl AgentProvider for Fake {
    fn warm(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            self.counters.warms.fetch_add(1, Ordering::SeqCst);
            if let Some(gate) = &self.gate {
                gate.notified().await;
            }
            if self.fail_warm { Err("unavailable".into()) } else { Ok(()) }
        })
    }

    fn answer<'a>(
        &'a self,
        request: &'a AgentRequest,
        on_text: &'a mut (dyn FnMut(&str) + Send),
        _cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            assert!(!self.forbid_answer, "must not answer after shutdown");
            if let Some(expected) = &self.expected {
                assert_eq!(request, expected);
            }
            on_text("Answer");
            Ok("Answer".into())
        })
    }

    fn dispose(&self) -> BoxFuture<'_, ()> {
        self.counters.disposes.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {})
    }
}

fn request() -> AgentRequest {
    AgentRequest { instructions: "summary".into(), text: Some("call".into()), images: Vec::new() }
}

// 'service shares initialization and forwards provider-independent requests'
#[tokio::test]
async fn shares_initialization_and_forwards_requests() {
    let counters = Counters::default();
    let made = counters.clone();
    let service = AgentService::new(move || {
        made.creates.fetch_add(1, Ordering::SeqCst);
        let provider: Arc<dyn AgentProvider> =
            Arc::new(Fake { counters: made.clone(), expected: Some(request()), ..Fake::default() });
        async move { Ok(provider) }
    });
    let (first, second) = tokio::join!(service.warm(), service.warm());
    first.unwrap();
    second.unwrap();
    let mut updates = Vec::new();
    let answer = service.answer(&request(), &mut |text| updates.push(text.to_string()), CancellationToken::new()).await;
    assert_eq!(answer.unwrap(), "Answer");
    assert_eq!(updates, vec!["Answer"]);
    assert_eq!(Counters::get(&counters.creates), 1);
    assert_eq!(Counters::get(&counters.warms), 1);
    service.dispose().await;
    service.dispose().await;
    assert_eq!(Counters::get(&counters.disposes), 1);
    assert!(service.warm().await.unwrap_err().contains("disposed"));
    assert_eq!(service.warm().await.unwrap_err(), DISPOSED_MESSAGE);
}

// 'service cleans up a failed warm-up and retries initialization'
#[tokio::test]
async fn cleans_up_a_failed_warm_up_and_retries() {
    let counters = Counters::default();
    let made = counters.clone();
    let service = AgentService::new(move || {
        let attempt = made.creates.fetch_add(1, Ordering::SeqCst) + 1;
        let provider: Arc<dyn AgentProvider> =
            Arc::new(Fake { counters: made.clone(), fail_warm: attempt == 1, ..Fake::default() });
        async move { Ok(provider) }
    });
    assert_eq!(service.warm().await.unwrap_err(), "unavailable");
    service.warm().await.unwrap();
    assert_eq!(Counters::get(&counters.creates), 2);
    assert_eq!(Counters::get(&counters.disposes), 1);
    service.dispose().await;
    assert_eq!(Counters::get(&counters.disposes), 2);
}

#[tokio::test]
async fn retries_a_failed_creation() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let counted = attempts.clone();
    let service = AgentService::new(move || {
        let attempt = counted.fetch_add(1, Ordering::SeqCst) + 1;
        async move {
            if attempt == 1 {
                return Err("offline".to_string());
            }
            Ok(Arc::new(Fake::default()) as Arc<dyn AgentProvider>)
        }
    });
    assert_eq!(service.warm().await.unwrap_err(), "offline");
    service.warm().await.unwrap();
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

// 'shutdown during initialization closes the eventual provider'
#[tokio::test]
async fn shutdown_during_initialization_closes_the_eventual_provider() {
    let counters = Counters::default();
    let gate = Arc::new(Notify::new());
    let made = counters.clone();
    let warm_gate = gate.clone();
    let service = Arc::new(AgentService::new(move || {
        let provider: Arc<dyn AgentProvider> = Arc::new(Fake {
            counters: made.clone(),
            gate: Some(warm_gate.clone()),
            forbid_answer: true,
            ..Fake::default()
        });
        async move { Ok(provider) }
    }));
    let answering = {
        let service = service.clone();
        tokio::spawn(async move {
            let request = AgentRequest { instructions: "test".into(), ..AgentRequest::default() };
            service.answer(&request, &mut |_| {}, CancellationToken::new()).await
        })
    };
    while Counters::get(&counters.warms) == 0 {
        tokio::task::yield_now().await;
    }
    let closing = {
        let service = service.clone();
        tokio::spawn(async move { service.dispose().await })
    };
    tokio::task::yield_now().await;
    gate.notify_one();
    closing.await.unwrap();
    assert!(answering.await.unwrap().unwrap_err().contains("disposed"));
    assert_eq!(Counters::get(&counters.disposes), 1);
}

#[tokio::test]
async fn a_cancelled_request_never_reaches_the_provider() {
    let service = AgentService::new(|| async {
        Ok(Arc::new(Fake { forbid_answer: true, ..Fake::default() }) as Arc<dyn AgentProvider>)
    });
    let cancel = CancellationToken::new();
    cancel.cancel();
    let error = service.answer(&request(), &mut |_| {}, cancel).await.unwrap_err();
    assert_eq!(error, crate::openai::ABORTED_MESSAGE);
}

// 'factory rejects missing credentials before loading an adapter'
#[tokio::test]
async fn factory_rejects_missing_credentials() {
    let missing = AgentTarget { provider: "openai".into(), model: "gpt-4.1-mini".into(), ..AgentTarget::default() };
    assert!(create_agent_provider(&missing).err().unwrap().contains("AGENT_API_KEY is not set"));
    let service = AgentService::for_target(missing);
    assert_eq!(service.warm().await.unwrap_err(), "AGENT_API_KEY is not set. See .env.example.");
    let cursor = AgentTarget { provider: "cursor".into(), api_key: "key".into(), ..AgentTarget::default() };
    assert!(create_agent_provider(&cursor).is_ok());
}

#[tokio::test]
async fn service_over_the_openai_adapter() {
    use axum::routing::post;
    let body = format!("data: {}\n\ndata: [DONE]\n\n", json!({ "choices": [{ "delta": { "content": "Hi" } }] }));
    let router = axum::Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let body = body.clone();
            async move { ([(axum::http::header::CONTENT_TYPE, "text/event-stream")], body) }
        }),
    );
    let url = format!("{}/v1", super::serve(router).await);
    let service = AgentService::for_target(AgentTarget {
        provider: "openai".into(),
        api_key: "key".into(),
        model: "gpt-4.1-mini".into(),
        service_tier: None,
        base_url: url,
    });
    assert_eq!(service.answer(&request(), &mut |_| {}, CancellationToken::new()).await.unwrap(), "Hi");
    service.dispose().await;
}
