//! Runtime-wide admission, provider ownership and best-effort observation.
mod credential;
mod gate;
#[cfg(any(
    feature = "wire-responses",
    feature = "wire-openai-chat-completions",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub mod http;
mod observer;
mod provider;
mod retry;
pub use retry::{RetryAttempt, RetryModel, RetryPolicy};
pub(crate) mod slot;
/// OpenAI Responses model and its transport settings.
#[cfg(feature = "wire-responses")]
pub mod responses {
    pub use super::http::{Retry, SseLimits};
    /// Streaming OpenAI Responses provider with a bearer credential.
    pub type ResponsesModel = super::http::HttpModel;
}

use crate::{Agent, EmbeddingProvider, Error, Model, SessionBuilder};
pub(crate) use gate::{Gate, Permit};
use observer::Observers;
use provider::{Providers, SharedEmbedding};
use std::{sync::Arc, time::Duration};

pub use crate::core::composition::{CloseReport, RuntimeUsage};
pub use crate::core::observation::{CallKind, CallSpan, RunStatus};
pub use credential::{AccessToken, CredentialSource, Credentials};
pub use observer::{Correlation, ObservationEvent, ObservationPhase, Observer};
pub use provider::RuntimeEmbedding;

/// A set of reusable providers and observers. Routes are fixed at build time.
#[derive(Default)]
pub struct RuntimeBuilder {
    models: Providers<Arc<dyn Model>>,
    embeddings: Providers<SharedEmbedding>,
    groups: Vec<provider::Group>,
    observers: Vec<Box<dyn Observer>>,
    calls: bool,
    failure: Option<Error>,
}

impl RuntimeBuilder {
    /// Register a model provider for every agent using this route.
    pub fn model_provider(mut self, route: impl Into<String>, model: impl Model + 'static) -> Self {
        if let Err(error) = self.models.register(route.into(), Arc::new(model)) {
            self.failure.get_or_insert(error);
        }
        self
    }

    /// Register one provider shared by all embedding models on a route.
    pub fn embedding_provider(mut self, route: impl Into<String>, provider: impl EmbeddingProvider) -> Self {
        if let Err(error) = self.embeddings.register(route.into(), SharedEmbedding::new(provider)) {
            self.failure.get_or_insert(error);
        }
        self
    }

    /// Register a logical provider backed by ordered (provider, model) pairs.
    /// Each candidate names a registered provider. The pair overrides the agent's
    /// logical model for dispatch. Cooldowns are shared across runtime sessions.
    /// Provisional usage does not commit the route. The next kind of output does.
    pub fn failover<P: Into<String>, M: Into<String>>(
        mut self,
        route: impl Into<String>,
        candidates: impl IntoIterator<Item = (P, M)>,
    ) -> Self {
        self.groups.push(provider::Group {
            route: route.into(),
            candidates: candidates.into_iter().map(|(p, m)| (p.into(), m.into())).collect(),
        });
        self
    }

    /// Include model and tool spans in all observer streams. By default
    /// observers receive just the enclosing run and embedding spans.
    pub fn observe_calls(mut self) -> Self {
        self.calls = true;
        self
    }

    /// Add an independent, best-effort observer of span events.
    pub fn observer(mut self, observer: impl Observer) -> Self {
        self.observers.push(Box::new(observer));
        self
    }

    /// Validate all routes before starting the observer workers.
    pub fn build(mut self) -> Result<Runtime, Error> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        let groups = self
            .groups
            .into_iter()
            .map(|group| group.resolve(&self.models))
            .collect::<Result<Vec<_>, _>>()?;
        for (route, model) in groups {
            self.models.register(route, Arc::new(model))?;
        }
        let inner = Inner {
            models: self.models,
            embeddings: self.embeddings,
            gate: Arc::new(Gate::new(Observers::start(self.observers, self.calls)?)),
        };
        Ok(Runtime { inner: Arc::new(inner) })
    }
}

struct Inner {
    models: Providers<Arc<dyn Model>>,
    embeddings: Providers<SharedEmbedding>,
    gate: Arc<Gate>,
}

/// A cloneable owner of provider registrations and the shared close deadline.
#[derive(Clone)]
pub struct Runtime {
    inner: Arc<Inner>,
}

impl Runtime {
    /// Begin collecting providers and observers.
    pub fn builder() -> RuntimeBuilder {
        RuntimeBuilder::default()
    }

    /// Configure a normal session with this runtime's provider and admission gate.
    /// A session opened after the runtime has started closing is rejected.
    pub fn session(&self, agent: &Agent) -> SessionBuilder {
        agent.session().managed(self.inner.gate.clone(), self.clone())
    }

    pub(crate) fn resolve_model(&self, route: &str) -> Option<Arc<dyn Model>> {
        self.inner.models.resolve(route).cloned()
    }

    /// Number of events refused by full or disconnected observer mailboxes.
    /// An event refused by two sinks counts twice.
    pub fn lost_observations(&self) -> u64 {
        self.inner.gate.lost()
    }

    /// Sum of the session reports received so far, including incomplete runs.
    pub fn usage(&self) -> RuntimeUsage {
        self.inner.gate.usage()
    }

    /// Stop admission, allow ongoing work to finish, then signal cancellation.
    /// The first poll fixes the timeout for every caller. Interrupted runs may
    /// still publish their terminal report after cancellation has been signalled.
    pub async fn close(&self, limit: Duration) -> CloseReport {
        self.inner.gate.close(limit).await
    }
}
