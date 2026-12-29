//! Runtime-wide admission, provider ownership and best-effort observation.
mod gate;
mod observer;
mod provider;

use crate::{
    Agent, EmbeddingProvider, Error, Message, Model, Moment, Report, Response, Session, core::observation::RunStatus,
};
use gate::Gate;
use observer::Observers;
use provider::{Providers, SharedEmbedding, SharedModel};
use std::{sync::Arc, time::Duration};

pub use crate::core::composition::{CloseReport, RuntimeUsage};
pub use observer::{Correlation, ObservationEvent, ObservationPhase, Observer};
pub use provider::RuntimeEmbedding;

/// A set of reusable providers and observers. Routes are fixed at build time.
#[derive(Default)]
pub struct RuntimeBuilder {
    models: Providers<SharedModel>,
    embeddings: Providers<SharedEmbedding>,
    observers: Vec<Box<dyn Observer>>,
    failure: Option<Error>,
}

impl RuntimeBuilder {
    /// Register a model provider for every agent using this route.
    pub fn model_provider(mut self, route: impl Into<String>, model: impl Model + 'static) -> Self {
        if let Err(error) = self.models.register(route.into(), SharedModel(Arc::new(model))) {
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

    /// Add an independent, best-effort observer of completed run spans.
    pub fn observer(mut self, observer: impl Observer) -> Self {
        self.observers.push(Box::new(observer));
        self
    }

    /// Validate all routes before starting the observer workers.
    pub fn build(self) -> Result<Runtime, Error> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        let inner = Inner {
            models: self.models,
            embeddings: self.embeddings,
            gate: Arc::new(Gate::new(Observers::start(self.observers)?)),
        };
        Ok(Runtime { inner: Arc::new(inner) })
    }
}

struct Inner {
    models: Providers<SharedModel>,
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

    /// Open an independent conversation on an existing route.
    pub fn session(&self, agent: &Agent) -> Result<RuntimeSession, Error> {
        self.inner.gate.check()?;
        let route = agent.provider();
        let mut builder = agent.session();
        if let Some(provider) = self.inner.models.resolve(route) {
            builder = builder.model_provider(route, provider.clone());
        }
        Ok(RuntimeSession {
            inner: self.inner.clone(),
            session: builder.open()?,
        })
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

/// A conversation whose runs participate in the runtime's admission and usage.
pub struct RuntimeSession {
    inner: Arc<Inner>,
    session: Session,
}

impl RuntimeSession {
    /// Run one turn. Dropping the future releases admission and retains its report.
    pub async fn run(&mut self, input: impl Into<String>) -> Result<Response, Error> {
        let permit = self.inner.gate.acquire()?;
        let mut invocation = Invocation {
            previous: self.session.last_report().map(|report| report.run_id.clone()),
            session: &mut self.session,
            owner: &self.inner,
            observed: permit.observers.as_ref().map(|sink| (sink.as_ref(), sink.sample())),
            status: RunStatus::Aborted,
        };
        let result = invocation.session.run_with_cancel(input, permit.signal()).await;
        invocation.status = match &result {
            Ok(_) => RunStatus::Success,
            Err(Error::Cancelled { .. }) => RunStatus::Aborted,
            Err(_) => RunStatus::Error,
        };
        result
    }

    /// Borrow the committed messages between runs.
    pub fn history(&self) -> &[Arc<Message>] {
        self.session.history()
    }

    /// Last settled run, including failure and cancellation.
    pub fn last_report(&self) -> Option<&Report> {
        self.session.last_report()
    }
}

// Session::run_with_cancel drops its Run first. A new interruption report
// therefore participates in exactly the same aggregation as a successful run.
struct Invocation<'a> {
    previous: Option<String>,
    session: &'a mut Session,
    owner: &'a Inner,
    observed: Option<(&'a Observers, Moment)>,
    status: RunStatus,
}

impl Drop for Invocation<'_> {
    fn drop(&mut self) {
        let Some(report) = self.session.last_report() else {
            return;
        };
        if self.previous.as_ref() == Some(&report.run_id) {
            return;
        }
        self.owner.gate.record(report);
        if let Some((sink, start)) = &self.observed {
            sink.publish(report, self.status, start);
        }
    }
}
