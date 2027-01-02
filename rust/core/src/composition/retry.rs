//! A retry decorator over owned model streams. Dropping an attempt closes it before notification.
use crate::composition::registry::metadata::{ModelDiscovery, ResolvedModelInfo};
mod policy;
mod request;
mod resolved;
mod teardown;
use teardown::Teardown;
pub(crate) mod schedule;
use crate::{
    run_engine::agent::{Cancel, Chunk, Error, Model, ModelRequest, ModelStream},
    runtime::timer_delay,
};
use futures_util::stream;
pub use policy::RetryPolicy;
pub(crate) use policy::Schedule;
pub use request::{RequestPolicy, RetryCounts};
pub use resolved::{ResolvedRetryBackoff, ResolvedRetryPolicy};
pub use schedule::ProviderRetryScheduledInput;
use std::{
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::Pin,
    sync::Arc,
    time::Duration,
};

/// A retry about to be waited out.
#[non_exhaustive]
pub struct RetryAttempt<'a> {
    /// Route sent to the wrapped model.
    pub provider: &'a str,
    /// One-based retry number.
    pub attempt: u32,
    /// Maximum retries for bounded policies, absent in always mode.
    pub max_retries: Option<u32>,
    /// The model failure that caused this retry.
    pub failure: &'a Error,
    /// Delay including jitter, before timer truncation.
    pub delay: Duration,
}

/// Cancellable sleep supplied by the runtime.
pub type Wait = Pin<Box<dyn Future<Output = Result<(), Error>> + Send>>;
type Notify = dyn Fn(RetryAttempt<'_>) -> Result<(), String> + Send + Sync;

/// Portable stream driver. The host supplies randomness and a timer.
#[derive(Clone)]
pub struct Retrying {
    model: Arc<dyn Model>,
    policy: Arc<RetryPolicy>,
    random: Arc<dyn Fn() -> Result<f64, Error> + Send + Sync>,
    notify: Option<Arc<Notify>>,
    teardown_timeout: Duration,
    sleep: fn(Cancel, Duration) -> Wait,
}

impl Retrying {
    /// Validate the retry policy before opening a model.
    pub fn new(
        model: impl Model + 'static,
        policy: RetryPolicy,
        random: fn() -> Result<f64, Error>,
        sleep: fn(Cancel, Duration) -> Wait,
    ) -> Result<Self, Error> {
        policy.validate()?;
        Ok(Self {
            model: Arc::new(model),
            policy: Arc::new(policy),
            random: Arc::new(random),
            notify: None,
            teardown_timeout: Duration::from_millis(schedule::DEFAULT_TEARDOWN_MS),
            sleep,
        })
    }

    /// Bound asynchronous cleanup of each failed attempt. Defaults to 30 seconds.
    pub fn teardown_timeout(mut self, timeout: Duration) -> Result<Self, Error> {
        if timeout.is_zero() {
            return Err(Error::config(
                "withRetry teardownTimeoutMs must be a positive finite number",
            ));
        }
        self.teardown_timeout = timeout;
        Ok(self)
    }

    /// Replace the local jitter sampler.
    pub fn random(mut self, sample: impl Fn() -> f64 + Send + Sync + 'static) -> Self {
        self.random = Arc::new(move || Ok(sample()));
        self
    }

    /// Observe each scheduled retry. Callback failures are isolated.
    pub fn on_retry(mut self, notify: impl Fn(RetryAttempt<'_>) -> Result<(), String> + Send + Sync + 'static) -> Self {
        self.notify = Some(Arc::new(notify));
        self
    }
}

impl Model for Retrying {
    fn list_models(&self, provider: String, cancel: Cancel) -> ModelDiscovery<Vec<ResolvedModelInfo>> {
        self.model.list_models(provider, cancel)
    }

    fn resolve_model(&self, provider: String, id: String, cancel: Cancel) -> ModelDiscovery<ResolvedModelInfo> {
        self.model.resolve_model(provider, id, cancel)
    }

    fn input_modalities(&self, model: &str) -> Option<&[crate::run_engine::agent::InputModality]> {
        self.model.input_modalities(model)
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        let closing = Arc::new(Teardown::new(self, request.cancel.clone()));
        let probe = Probe {
            closing: closing.clone(),
            owner: self.clone(),
            request,
            retries: 0.0,
            current: None,
            held: VecDeque::new(),
            prefix: prefix(self.policy.reasoning),
        };
        ModelStream::new(stream::unfold(State::Open(Box::new(probe)), State::next))
            .with_close(async move { closing.finish().await })
    }
}

enum State {
    Open(Box<Probe>),
    Forward(Option<ModelStream>, VecDeque<Chunk>, Arc<Teardown>),
    Done,
}
struct Probe {
    closing: Arc<Teardown>,
    owner: Retrying,
    request: ModelRequest,
    retries: f64,
    current: Option<ModelStream>,
    held: VecDeque<Chunk>,
    prefix: Option<ReasoningPrefix>,
}

use crate::retry_stream::{EMPTY_CODE, EMPTY_MESSAGE, PrefixFacts, ReasoningPrefix};

fn prefix(cap: u32) -> Option<ReasoningPrefix> {
    (cap > 0).then(|| ReasoningPrefix::new(f64::from(cap)))
}

fn end_index(chunk: &Chunk) -> Option<u64> {
    match chunk {
        Chunk::ReasoningEnd { index, .. }
        | Chunk::TextEnd { index, .. }
        | Chunk::ToolCall { index, .. }
        | Chunk::RawToolCall { index, .. }
        | Chunk::Image { index, .. } => Some(*index),
        _ => None,
    }
}

fn hold(state: &mut ReasoningPrefix, chunk: &Chunk) -> bool {
    let end = end_index(chunk);
    state.hold_facts(PrefixFacts {
        delta: matches!(chunk, Chunk::ReasoningDelta { .. }),
        start: matches!(chunk, Chunk::ReasoningStart(_)),
        end: end.is_some(),
        ends_reasoning: matches!(chunk, Chunk::ReasoningEnd { .. }),
        block: match chunk {
            Chunk::ReasoningStart(index) => *index,
            _ => end.unwrap_or_default(),
        },
    })
}

impl State {
    async fn next(self) -> Option<(Result<Chunk, Error>, Self)> {
        match self {
            Self::Done => None,
            Self::Forward(mut stream, mut held, closing) => {
                let item = if let Some(chunk) = held.pop_front() {
                    Ok(chunk)
                } else {
                    stream.as_mut()?.next().await?
                };
                if let Err(error) = item {
                    drop(stream);
                    return Some((Err(closing.finish().await.err().unwrap_or(error)), Self::Done));
                }
                Some((item, Self::Forward(stream, held, closing)))
            }
            Self::Open(probe) => match probe.next().await {
                Ok(value) => value,
                Err(error) => Some((Err(error), Self::Done)),
            },
        }
    }
}

impl Probe {
    fn check(&self) -> Result<(), Error> {
        if let Some(reason) = self.request.cancel.reason() {
            return Err(Error::Cancelled {
                reason: reason.to_owned(),
            });
        }
        Ok(())
    }

    fn release(mut self, stream: Option<ModelStream>) -> Option<(Result<Chunk, Error>, State)> {
        let first = self.held.pop_front()?;
        Some((Ok(first), State::Forward(stream, self.held, self.closing)))
    }

    async fn next(mut self: Box<Self>) -> Result<Option<(Result<Chunk, Error>, State)>, Error> {
        loop {
            self.check()?;
            let mut stream = self.current.take().unwrap_or_else(|| {
                let mut stream = self.owner.model.stream(self.request.clone());
                self.closing.attach(&mut stream);
                stream
            });
            let item = stream.next().await;
            if item.is_none() {
                self.closing.exhausted();
            }
            self.check()?;
            let error = match item {
                Some(Ok(chunk @ Chunk::UsageProgress(_))) => {
                    self.current = Some(stream);
                    return Ok(Some((Ok(chunk), State::Open(self))));
                }
                Some(Ok(chunk)) if self.prefix.as_mut().is_some_and(|prefix| hold(prefix, &chunk)) => {
                    self.held.push_back(chunk);
                    self.current = Some(stream);
                    continue;
                }
                Some(Ok(chunk)) => {
                    self.held.push_back(chunk);
                    return Ok(self.release(Some(stream)));
                }
                Some(Err(error)) => error,
                None if self.held.is_empty() => Error::model(EMPTY_CODE, EMPTY_MESSAGE),
                None => return Ok(self.release(None)),
            };
            drop(stream);
            self.closing.finish().await?;
            self.check()?;
            self.held.clear();
            let Some(delay) = self.plan(&error)? else {
                return Err(error);
            };
            (self.owner.sleep)(self.request.cancel.clone(), delay).await?;
            self.request.attempts.select_route();
            self.prefix = prefix(self.owner.policy.reasoning);
        }
    }

    fn plan(&mut self, error: &Error) -> Result<Option<Duration>, Error> {
        let Error::Model { code, retry_after, .. } = error else {
            return Ok(None);
        };
        let policy = &self.owner.policy;
        let suggested = retry_after.map_or(0.0, policy::ms);
        let plan = policy.schedule.step((code, suggested), false, self.retries);
        let schedule::Step::Retry { attempt, next, delay } = plan else {
            return Ok(None);
        };
        let delay = match delay {
            Some(ms) => ms,
            None => policy
                .schedule
                .backoff
                .delay(attempt, (self.owner.random)()?)
                .map_err(|error| Error::host(error.to_string()))?,
        };
        self.retries = attempt;
        let duration = policy::duration(delay)?;
        self.request.record_provider_retry(ProviderRetryScheduledInput {
            next_attempt_number: ordinal(next),
            delay: duration,
            failure_code: code,
        });
        if let Some(notify) = &self.owner.notify {
            let event = RetryAttempt {
                provider: &self.request.provider,
                attempt: ordinal(attempt),
                max_retries: policy.limit,
                failure: error,
                delay: duration,
            };
            let _ignored = catch_unwind(AssertUnwindSafe(|| notify(event)));
        }
        Ok(Some(Duration::from_millis(timer_delay(delay))))
    }
}

fn ordinal(value: f64) -> u32 {
    u32::try_from(super::common::counter(value, 0.0)).unwrap_or(u32::MAX)
}
