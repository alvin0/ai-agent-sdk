//! Runtime-wide admission, provider ownership and best-effort observation.
mod credential;
mod environment;
pub use environment::{ApiKeyRejection, EnvCredential, assert_usable_api_key, normalize_api_key};
mod gate;
pub use crate::core::composition::{ComponentCloseError, ComponentCloseReport, ComponentCloseStatus};
#[cfg(any(
    feature = "wire-responses",
    feature = "wire-openai-chat-completions",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub mod http;
mod observer;
pub(crate) use observer::draw;
mod failover;
mod provider;
pub use crate::core::composition::registry::metadata::{
    ContextWindow, ModelDiscovery, PricingWarning, Reasoning, ReasoningEffortId, ReasoningEffortInfo, ResolvedModelInfo,
};
pub use crate::core::{
    composition::{FailoverMember, default_failover_cooldown, default_should_failover},
    routing::constants::FAILOVER_POLICY,
    run_engine::agent::PreparedAdapterCall,
};
pub use failover::{FailoverModel, FailoverProvider, FailoverProviderMember};
mod registry;
pub use crate::core::composition::registry::normalize::ModelDefaults;
pub use registry::{
    AdapterRegistration, CatalogLimits, CatalogSnapshot, CatalogState, ModelInfo, ModelRegistry, PluginError,
    PluginRegistration, ProviderInfo, ProviderPlugin, Refresh, Registrar, RegistryError, Staged, Subscription,
};
mod retry;
pub use retry::{
    ProviderRetryScheduledInput, RequestRetryHook, ResolvedRetryBackoff, ResolvedRetryPolicy, RetryAttempt,
    RetryCounts, RetryModel, RetryPolicy,
};
pub(crate) mod slot;
/// OpenAI Responses model and its transport settings.
#[cfg(feature = "wire-responses")]
pub mod responses {
    pub use super::http::{Retry, SseLimits};
    /// Streaming OpenAI Responses provider with a bearer credential.
    pub type ResponsesModel = super::http::HttpModel;
}

use crate::embedding::SharedEmbedding;
use crate::{Agent, EmbeddingProvider, Error, Model, SessionBuilder};
pub(crate) use gate::{Gate, Permit};
use observer::Observers;
use provider::Providers;
use std::{sync::Arc, time::Duration};

pub use crate::core::composition::{CloseReport, FailoverEvent, FailoverPolicy, ModelTarget, RuntimeUsage};
pub use crate::core::observation::{CallKind, CallSpan, RunStatus};
pub use credential::{AccessToken, CredentialSource, Credentials};
pub use observer::{Correlation, ObservationEvent, ObservationPhase, Observer};
pub use provider::RuntimeEmbedding;

/// A set of reusable providers and observers. Explicit routes and failover groups are fixed at build time.
#[derive(Default)]
pub struct RuntimeBuilder {
    program: Option<crate::code_mode::AgentProgram>,
    logger: Option<crate::observability::Logger>,
    registry: Option<ModelRegistry>,
    models: Providers<Arc<dyn Model>>,
    embeddings: Providers<SharedEmbedding>,
    groups: Vec<provider::Group>,
    failovers: Vec<FailoverProvider>,
    default_provider: Option<String>,
    defaults: Vec<ModelTarget>,
    observers: Vec<Box<dyn Observer>>,
    calls: bool,
    failure: Option<Error>,
}

impl RuntimeBuilder {
    /// Supply the default program for agents that request code mode. No default is installed initially.
    /// Pass a program built with [crate::code_mode::CodeModeBuilder::code_mode].
    /// The caller retains ownership of the executor, including its shutdown.
    pub fn code_mode(mut self, program: crate::code_mode::AgentProgram) -> Self {
        self.program = Some(program);
        self
    }

    /// Supply the scoped logger for linked team operations. Disabled by default.
    pub fn logger(mut self, logger: crate::observability::Logger) -> Self {
        self.logger = Some(logger);
        self
    }

    /// Resolve new sessions against a live registry after checking explicit runtime routes.
    /// Defaults to no shared registry. Already open sessions keep their model.
    /// Failover members resolve against one snapshot when building the runtime.
    pub fn model_registry(mut self, registry: ModelRegistry) -> Self {
        self.registry = Some(registry);
        self
    }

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
            policy: None,
            route: route.into(),
            candidates: candidates.into_iter().map(|(p, m)| (p.into(), m.into())).collect(),
        });
        self
    }

    /// Register a failover group with custom eligibility, cooldown or switch notifications.
    /// Supply distinct member ids when several candidates share one physical provider.
    pub fn failover_with<P: Into<String>, M: Into<String>>(
        mut self,
        route: impl Into<String>,
        candidates: impl IntoIterator<Item = (P, M)>,
        policy: FailoverPolicy,
    ) -> Self {
        self.groups.push(provider::Group {
            route: route.into(),
            policy: Some(policy),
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

    /// Select the route used when an agent omits its model. By default a single default model wins.
    pub fn default_provider(mut self, route: impl Into<String>) -> Self {
        self.default_provider = Some(route.into());
        self
    }

    /// Set the default for calls that specify this route alone. No default unless configured.
    pub fn default_model(mut self, provider: impl Into<String>, model: impl Into<String>) -> Self {
        self.defaults.push(ModelTarget::new(provider, model));
        self
    }

    /// Validate all routes before starting the observer workers.
    pub fn build(mut self) -> Result<Runtime, Error> {
        if let Some(error) = self.failure.take() {
            return Err(error);
        }
        let mut installed = failover::Installed::default();
        for plugin in std::mem::take(&mut self.failovers) {
            plugin.install(&mut self, &mut installed)?;
        }
        let snapshot = self
            .registry
            .as_ref()
            .filter(|_| !self.groups.is_empty())
            .map(ModelRegistry::snapshot);
        let groups = self
            .groups
            .into_iter()
            .map(|group| group.resolve(&self.models, snapshot.as_ref()))
            .collect::<Result<Vec<_>, _>>()?;
        for (route, model) in groups {
            self.models.register(route, Arc::new(model))?;
        }
        for target in self.defaults {
            self.models.routes.set_default(&target)?;
        }
        let inner = Inner {
            program: self.program,
            default_provider: self.default_provider,
            registry: self.registry,
            models: self.models,
            embeddings: self.embeddings,
            gate: Arc::new(Gate::new(
                Observers::start(self.observers, self.calls)?,
                self.logger,
                installed,
            )),
        };
        Ok(Runtime { inner: Arc::new(inner) })
    }
}

struct Inner {
    program: Option<crate::code_mode::AgentProgram>,
    default_provider: Option<String>,
    registry: Option<ModelRegistry>,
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
    pub(crate) fn program_default(&self) -> Option<&crate::code_mode::AgentProgram> {
        self.inner.program.as_ref()
    }

    /// Begin collecting providers and observers.
    pub fn builder() -> RuntimeBuilder {
        RuntimeBuilder::default()
    }

    /// Configure a normal session with this runtime's provider and admission gate.
    /// A session opened after the runtime has started closing is rejected.
    pub fn session(&self, agent: &Agent) -> SessionBuilder {
        agent.session().managed(self.inner.gate.clone(), self.clone())
    }

    /// Look up a route's configured default, or return the same error as a provider-only invocation.
    pub fn default_model(&self, route: &str) -> Result<ModelTarget, Error> {
        self.inner.models.routes.target(route)
    }

    pub(crate) fn agent_target(&self, route: Option<&str>, id: Option<&str>) -> Result<ModelTarget, Error> {
        let route = route.or(self.inner.default_provider.as_deref());
        let registered = route
            .and_then(|name| self.inner.registry.as_ref()?.resolve(name))
            .is_some();
        self.inner.models.routes.agent_target(route, id, registered)
    }

    /// List public model routes in registration order. Private failover members are omitted.
    pub fn providers(&self) -> Vec<&str> {
        self.inner.models.names()
    }

    pub(crate) fn model_routes(&self) -> Vec<&str> {
        self.inner.models.names()
    }

    pub(crate) fn resolve_model(&self, route: &str) -> Option<Arc<dyn Model>> {
        self.inner
            .models
            .resolve(route)
            .cloned()
            .or_else(|| self.inner.registry.as_ref()?.resolve(route))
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
