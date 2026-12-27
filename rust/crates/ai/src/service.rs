//! The agent provider contract (`src/providers/types.ts`), the composition root
//! (`src/providers/index.ts`) and `AgentService` (`src/providers/service.ts`), which owns
//! lazy initialization and shutdown so the application only sees the shared contract.

use std::sync::{Arc, Mutex};

use futures_util::FutureExt;
pub use futures_util::future::BoxFuture;
use futures_util::future::Shared;
use tokio_util::sync::CancellationToken;

use crate::openai::{ABORTED_MESSAGE, OpenAiProvider};
use crate::request::AgentRequest;

/// Error of every call on a disposed [`AgentService`].
pub const DISPOSED_MESSAGE: &str = "The agent service has been disposed.";

/// At the end of an answer that reached the longest length its provider allows.
pub const CUT_NOTE: &str = "\n\n_This answer was cut off at its length limit._";

/// An agent backend. Adapters normalize provider streams into accumulated text:
/// `on_text` receives the whole answer so far after every delta.
pub trait AgentProvider: Send + Sync {
    /// Prepares the provider (the HTTP client has no remote session to initialize).
    fn warm(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    fn answer<'a>(
        &'a self,
        request: &'a AgentRequest,
        on_text: &'a mut (dyn FnMut(&str) + Send),
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<String, String>>;

    /// Asked before several requests for one result. A limit that ends in between would waste
    /// the earlier ones.
    fn enough_for(&self, _requests: usize, _cancel: CancellationToken) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    /// Cancels active requests.
    fn dispose(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

/// Which agent to build; mirrors core's `AgentConfig` until it lands.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct AgentTarget {
    /// `openai` or `cursor`.
    pub provider: String,
    pub api_key: String,
    pub model: String,
    /// Processing tier of the model, from core's `AgentConfig`.
    pub service_tier: Option<commit_bird_core::config::ServiceTier>,
    /// API base URL; empty for `https://api.openai.com/v1`.
    pub base_url: String,
}

private_debug!(AgentTarget);

/// `createAgentProvider` (`src/providers/index.ts`): rejects a missing key before building an adapter.
/// The app chooses between these and a
/// CLI (`build_provider` in `app/src/services.rs`).
pub fn create_agent_provider(target: &AgentTarget) -> Result<Arc<dyn AgentProvider>, String> {
    if target.api_key.is_empty() {
        return Err("AGENT_API_KEY is not set. See .env.example.".into());
    }
    match target.provider.as_str() {
        "openai" => Ok(Arc::new(OpenAiProvider::new(&target.api_key, &target.model, &target.base_url).with_service_tier(target.service_tier))),
        "cursor" => Ok(Arc::new(crate::cursor::CursorProvider::new(&target.api_key, &target.model))),
        other => Err(format!("The {other} agent provider is not available in this version. Choose openai or cursor.")),
    }
}

type ProviderResult = Result<Arc<dyn AgentProvider>, String>;
type Factory = dyn Fn() -> BoxFuture<'static, ProviderResult> + Send + Sync;
type Initialization = Shared<BoxFuture<'static, ProviderResult>>;

#[derive(Default)]
struct ServiceState {
    provider: Option<Initialization>,
    disposed: bool,
}

/// Owns one provider: created on first use, shared by concurrent callers, recreated
/// after a failed creation or warm-up (whose provider is disposed), and disposed once.
pub struct AgentService {
    create: Box<Factory>,
    state: Mutex<ServiceState>,
}

impl AgentService {
    pub fn new<F, Fut>(create: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ProviderResult> + Send + 'static,
    {
        Self {
            create: Box::new(move || create().boxed()),
            state: Mutex::new(ServiceState::default()),
        }
    }

    /// A service over [`create_agent_provider`].
    pub fn for_target(target: AgentTarget) -> Self {
        Self::new(move || {
            let created = create_agent_provider(&target);
            async move { created }
        })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, ServiceState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn initialization(&self) -> Result<Initialization, String> {
        let mut state = self.state();
        if state.disposed {
            return Err(DISPOSED_MESSAGE.into());
        }
        let create = &self.create;
        let pending = state.provider.get_or_insert_with(|| {
            let created = create();
            async move {
                let provider = created.await?;
                if let Err(error) = provider.warm().await {
                    provider.dispose().await;
                    return Err(error);
                }
                Ok(provider)
            }
            .boxed()
            .shared()
        });
        Ok(pending.clone())
    }

    async fn provider(&self) -> ProviderResult {
        let pending = self.initialization()?;
        let result = pending.clone().await;
        if result.is_err() {
            let mut state = self.state();
            if state.provider.as_ref().is_some_and(|current| current.ptr_eq(&pending)) {
                state.provider = None;
            }
        }
        result
    }

    pub async fn warm(&self) -> Result<(), String> {
        self.provider().await.map(|_| ())
    }

    pub async fn answer(
        &self,
        request: &AgentRequest,
        on_text: &mut (dyn FnMut(&str) + Send),
        cancel: CancellationToken,
    ) -> Result<String, String> {
        if cancel.is_cancelled() {
            return Err(ABORTED_MESSAGE.into());
        }
        let provider = self.provider().await?;
        if cancel.is_cancelled() {
            return Err(ABORTED_MESSAGE.into());
        }
        if self.state().disposed {
            return Err(DISPOSED_MESSAGE.into());
        }
        provider.answer(request, on_text, cancel).await
    }

    /// Disposes the provider, waiting for a pending initialization first.
    pub async fn dispose(&self) {
        let pending = {
            let mut state = self.state();
            state.disposed = true;
            state.provider.take()
        };
        if let Some(pending) = pending
            && let Ok(provider) = pending.await
        {
            provider.dispose().await;
        }
    }
}

impl AgentProvider for AgentService {
    fn warm(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(AgentService::warm(self))
    }

    fn answer<'a>(
        &'a self,
        request: &'a AgentRequest,
        on_text: &'a mut (dyn FnMut(&str) + Send),
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(AgentService::answer(self, request, on_text, cancel))
    }

    fn enough_for(&self, requests: usize, cancel: CancellationToken) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move { self.provider().await?.enough_for(requests, cancel).await })
    }

    fn dispose(&self) -> BoxFuture<'_, ()> {
        Box::pin(AgentService::dispose(self))
    }
}
