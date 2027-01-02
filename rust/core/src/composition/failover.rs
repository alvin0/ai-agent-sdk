//! Stream admission for a shared failover route. Providers never run under the cooldown lock.
mod controls;
mod members;
pub mod plugin;
mod search;
use crate::{
    composition::registry::metadata::{ModelDiscovery, ResolvedModelInfo},
    run_engine::agent::{Cancel, PreparedAdapterCall},
};
pub use controls::{default_failover_cooldown, default_should_failover};
pub use members::FailoverMember;
pub(crate) mod member;
use crate::{
    routing::{FailoverRoutes, Failures},
    run_engine::agent::{Chunk, Error, Model, ModelRequest, ModelStream},
    runtime::cooldown,
};
pub use controls::{FailoverEvent, FailoverPolicy};
use futures_util::stream;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

/// A physical provider and model behind a logical route.
pub struct Candidate {
    /// Route to attribute to the provider.
    pub provider: String,
    /// Physical model identifier sent on the wire.
    pub model: String,
    /// Provider shared with other agents and routes.
    pub client: Arc<dyn Model>,
}

/// Models tried in registration order, with shared, generation-safe cooldowns.
pub struct Failover(Arc<Group>);

struct Group {
    candidates: Vec<FailoverMember>,
    now: Box<dyn Fn() -> Duration + Send + Sync>,
    policy: FailoverPolicy,
    routes: Mutex<FailoverRoutes>,
}

impl Failover {
    /// Register candidates once. The host supplies elapsed time since an arbitrary epoch.
    pub fn new(candidates: Vec<Candidate>, now: impl Fn() -> Duration + Send + Sync + 'static) -> Result<Self, Error> {
        Self::configured(
            candidates.into_iter().map(Into::into).collect(),
            now,
            FailoverPolicy::default(),
        )
    }

    /// Register candidates with custom switch policy and distinct member ids.
    pub fn with_policy(
        candidates: Vec<Candidate>,
        now: impl Fn() -> Duration + Send + Sync + 'static,
        policy: FailoverPolicy,
    ) -> Result<Self, Error> {
        let candidates: Vec<_> = candidates.into_iter().map(Into::into).collect();
        policy.validate(&candidates)?;
        Self::configured(candidates, now, policy)
    }

    fn configured(
        candidates: Vec<FailoverMember>,
        now: impl Fn() -> Duration + Send + Sync + 'static,
        mut policy: FailoverPolicy,
    ) -> Result<Self, Error> {
        let count = u32::try_from(candidates.len()).map_err(|_| Error::config("too many failover candidates"))?;
        if count == 0 {
            return Err(Error::config("failover requires at least one model"));
        }
        if candidates
            .iter()
            .flat_map(|candidate| std::iter::once(&candidate.provider).chain(candidate.model.iter()))
            .any(|value| value.is_empty() || value.trim() != value)
        {
            return Err(Error::config("invalid failover model identifier"));
        }
        Ok(Self(Arc::new(Group {
            candidates,
            now: policy.clock.take().unwrap_or_else(|| Box::new(now)),
            policy,
            routes: Mutex::new(FailoverRoutes::new(count)),
        })))
    }
}

impl Model for Failover {
    fn list_models(&self, provider: String, cancel: Cancel) -> ModelDiscovery<Vec<ResolvedModelInfo>> {
        self.list(provider, cancel)
    }

    fn resolve_model(&self, provider: String, id: String, cancel: Cancel) -> ModelDiscovery<ResolvedModelInfo> {
        self.resolve(provider, id, cancel)
    }

    fn prepare_call(
        self: Arc<Self>,
        provider: String,
        id: String,
        _cancel: Cancel,
    ) -> ModelDiscovery<PreparedAdapterCall> {
        // A pinned runtime route implements direct stream dispatch. Select and prepare
        // its first physical member once, on the first read.
        let model = ResolvedModelInfo::new(provider, id);
        Box::pin(async move { Ok(PreparedAdapterCall::new(model, move |request| self.stream(request))) })
    }

    fn input_modalities(&self, model: &str) -> Option<&[crate::run_engine::agent::InputModality]> {
        let now = self.0.now();
        let index = self.0.routes().order(now).into_iter().next()?;
        let candidate = self.0.candidates.get(usize::try_from(index).ok()?)?;
        candidate.client.input_modalities(candidate.physical(model))
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        self.begin(request, None)
    }
}

impl Failover {
    fn begin(&self, request: ModelRequest, prepared: Option<(u32, PreparedAdapterCall)>) -> ModelStream {
        let start = Selection::Probing(Box::new(Probe {
            prepared,
            group: self.0.clone(),
            request,
            remaining: None,
            failures: Failures::new(),
            current: None,
        }));
        ModelStream::new(stream::unfold(start, Selection::next))
    }
}

enum Selection {
    Probing(Box<Probe>),
    Forwarding(ModelStream),
    Done,
}

struct Probe {
    prepared: Option<(u32, PreparedAdapterCall)>,
    group: Arc<Group>,
    request: ModelRequest,
    remaining: Option<std::vec::IntoIter<u32>>,
    failures: Failures<Error>,
    current: Option<(u32, f64, ModelStream)>,
}

impl Selection {
    async fn next(self) -> Option<(Result<Chunk, Error>, Self)> {
        let probe = match self {
            Self::Probing(probe) => probe,
            Self::Forwarding(mut stream) => {
                return stream.next().await.map(|item| (item, Self::Forwarding(stream)));
            }
            Self::Done => return None,
        };
        Some(match probe.next().await {
            Ok((chunk, next)) => (Ok(chunk), next),
            Err(error) => (Err(error), Self::Done),
        })
    }
}

impl Probe {
    async fn next(mut self: Box<Self>) -> Result<(Chunk, Selection), Error> {
        while let Some((index, generation, mut stream)) = self.candidate().await? {
            let item = stream.next().await;
            cancelled(&self.request)?;
            let failure = match item {
                Some(Ok(chunk @ Chunk::UsageProgress(_))) => {
                    self.current = Some((index, generation, stream));
                    return Ok((chunk, Selection::Probing(self)));
                }
                Some(Ok(chunk)) => {
                    self.group.routes().succeed(index, generation);
                    return Ok((chunk, Selection::Forwarding(stream)));
                }
                Some(Err(error)) => error,
                None => Error::model("UNKNOWN", "the adapter produced no chunks"),
            };
            drop(stream);
            if !self.failed(index, failure)? {
                break;
            }
        }
        Err(self
            .failures
            .first()
            .unwrap_or_else(|| Error::host("missing failover route")))
    }

    async fn candidate(&mut self) -> Result<Option<(u32, f64, ModelStream)>, Error> {
        // Sample the route order on first poll, before checking cancellation.
        let remaining = self.remaining.get_or_insert_with(|| {
            let now = self.group.now();
            self.group.routes().order(now).into_iter()
        });
        cancelled(&self.request)?;
        if self.current.is_some() {
            return Ok(self.current.take());
        }
        let Some(index) = remaining.next() else {
            return Ok(None);
        };
        let generation = self.group.routes().generation(index);
        self.request.attempts.select_route();
        let prepared = self.prepared.take_if(|(slot, _)| *slot == index).map(|(_, call)| call);
        let stream = match self.group.open(index, self.request.clone(), prepared).await {
            Ok(stream) => stream,
            Err(error) => ModelStream::new(stream::iter([Err(error)])),
        };
        Ok(Some((index, generation, stream)))
    }

    fn failed(&mut self, index: u32, failure: Error) -> Result<bool, Error> {
        let Some(code) = model_code(&failure) else {
            return Err(failure);
        };
        let eligible = self.group.policy.eligible(code, &failure);
        if eligible {
            let next = self
                .remaining
                .as_ref()
                .and_then(|items| items.as_slice().first())
                .copied();
            self.group.switch(&self.request.provider, (index, next), &failure)?;
        }
        Ok(self.failures.record(failure, eligible))
    }
}

impl Group {
    fn now(&self) -> f64 {
        (self.now)().as_secs_f64() * 1000.0
    }

    fn routes(&self) -> std::sync::MutexGuard<'_, FailoverRoutes> {
        self.routes.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    async fn open(
        &self,
        index: u32,
        mut request: ModelRequest,
        prepared: Option<PreparedAdapterCall>,
    ) -> Result<ModelStream, Error> {
        let candidate = self.candidate(index)?;
        request.provider.clone_from(&candidate.provider);
        request.model = candidate.physical(&request.model).to_owned();
        let call = match prepared {
            Some(call) => call,
            None => {
                candidate
                    .client
                    .clone()
                    .prepare_call(request.provider.clone(), request.model.clone(), request.cancel.clone())
                    .await?
            }
        };
        cancelled(&request)?;
        let owner = self.owner(index);
        member::project(&mut request, &owner);
        let source = call.stream(request);
        Ok(ModelStream::new(stream::unfold(
            (source, owner),
            |(mut source, owner)| async move {
                let chunk = source.next().await?.map(|chunk| member::tag(chunk, &owner));
                Some((chunk, (source, owner)))
            },
        )))
    }
}

fn model_code(error: &Error) -> Option<&str> {
    match error {
        Error::Model { code, .. } if code != "ABORTED" => Some(code),
        Error::Host { .. } => Some("UNKNOWN"),
        _ => None,
    }
}

fn requested(error: &Error) -> f64 {
    match error {
        Error::Model {
            retry_after: Some(delay),
            ..
        } => delay.as_secs_f64() * 1000.0,
        _ => f64::NAN,
    }
}

fn cancelled(request: &ModelRequest) -> Result<(), Error> {
    if let Some(reason) = request.cancel.reason() {
        return Err(Error::Cancelled {
            reason: reason.to_owned(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;

    fn request() -> ModelRequest {
        ModelRequest::new("logical", "auto")
    }

    fn candidate(model: &'static str, client: impl Model + 'static) -> Candidate {
        Candidate {
            provider: "local".into(),
            model: model.into(),
            client: Arc::new(client),
        }
    }

    fn failure(code: &'static str) -> Candidate {
        candidate(code, move |_: ModelRequest| {
            stream::iter([Err(Error::model(code, code))])
        })
    }

    fn success() -> Candidate {
        candidate("ok", |_: ModelRequest| stream::iter([Ok(Chunk::text_end(0, "ok"))]))
    }

    fn result(candidates: Vec<Candidate>) -> Result<Chunk, Error> {
        let mut output = Failover::new(candidates, || Duration::ZERO)?.stream(request());
        output
            .next()
            .now_or_never()
            .flatten()
            .ok_or_else(|| Error::host("no result"))?
    }

    #[test]
    fn reads_the_route_clock_only_on_first_poll_even_with_usage_progress() -> Result<(), Error> {
        use crate::run_engine::agent::Usage;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let samples = Arc::new(AtomicUsize::default());
        let count = samples.clone();
        let first = candidate("first", |_: ModelRequest| {
            stream::iter([Ok(Chunk::UsageProgress(Usage::new(3, 0))), Ok(Chunk::text_end(0, "ok"))])
        });
        let group = Failover::new(vec![first], move || {
            count.fetch_add(1, Ordering::Relaxed);
            Duration::ZERO
        })?;
        let mut output = group.stream(request());
        assert_eq!(samples.load(Ordering::Relaxed), 0);
        assert!(matches!(
            output.next().now_or_never(),
            Some(Some(Ok(Chunk::UsageProgress(_))))
        ));
        assert_eq!(samples.load(Ordering::Relaxed), 1);
        assert!(matches!(output.next().now_or_never(), Some(Some(Ok(_)))));
        assert_eq!(samples.load(Ordering::Relaxed), 1);
        Ok(())
    }

    #[test]
    fn returns_first_error_unless_cancelled_and_honors_ineligibility() {
        let invalid = || failure("INVALID_REQUEST");
        let transient = || failure("TRANSPORT");
        assert_eq!(
            result(vec![invalid(), success()]).err(),
            Some(Error::model("INVALID_REQUEST", "INVALID_REQUEST"))
        );
        assert_eq!(
            result(vec![transient(), invalid()]).err(),
            Some(Error::model("TRANSPORT", "TRANSPORT"))
        );
        assert_eq!(
            result(vec![transient(), failure("ABORTED")]).err(),
            Some(Error::model("ABORTED", "ABORTED"))
        );
        assert!(result(vec![transient(), invalid(), success()]).is_ok());
    }

    #[test]
    fn a_broken_stream_cannot_bill_a_second_model_after_commitment() -> Result<(), Error> {
        let first = candidate("broken", |_: ModelRequest| {
            stream::iter([Ok(Chunk::usage(3, 2)), Err(Error::model("TRANSPORT", "broken"))])
        });
        let group = Failover::new(vec![first, success()], || Duration::ZERO)?;
        let mut output = group.stream(request());
        assert!(matches!(output.next().now_or_never(), Some(Some(Ok(Chunk::Usage(_))))));
        let error = output.next().now_or_never().flatten().and_then(Result::err);
        assert_eq!(error, Some(Error::model("TRANSPORT", "broken")));
        Ok(())
    }
}
