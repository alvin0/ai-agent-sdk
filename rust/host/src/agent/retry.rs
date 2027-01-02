//! The engine decides whether to offer the failed request for review.
use super::{SessionBuilder, callbacks::deadline, work::Pending};
use crate::core::run_engine::{Completion, Effect, agent::HookFrame};
use crate::{Cancel, Error, RetryDecision};
use std::{future::Future, pin::Pin};

pub(super) type Review = Pin<Box<dyn Future<Output = Result<RetryDecision, Error>> + Send>>;
pub(super) type Handler = Box<dyn Fn(RequestError) -> Review + Send + Sync>;

/// The failure and the counters at a request retry boundary.
#[non_exhaustive]
pub struct RequestError {
    /// Runtime logger, absent if this session has none.
    pub logger: Option<crate::observability::Logger>,
    /// Notifications to publish with the decision. Empty by default.
    pub events: crate::HookEvents,
    /// History committed before the failing request.
    pub snapshot: crate::HookSnapshot,
    /// The model failure, including any suggested delay.
    pub failure: Error,
    /// Step of the failed request.
    pub step: u32,
    /// Turn of the failed request.
    pub turn: u32,
    /// Consecutive failures including this one.
    pub consecutive_failures: u32,
    /// Retries already granted by the engine.
    pub retries: u32,
    /// Cancellation of this invocation.
    pub cancel: Cancel,
}

pub(super) fn review(host: &super::Resources, effect: Effect, frame: HookFrame) -> Result<Pending, Error> {
    let handler = host
        .on_error
        .as_ref()
        .ok_or_else(|| Error::host("missing request error handler"))?;
    let Effect::RequestError {
        id,
        step,
        turn,
        failure,
        consecutive_failures,
        retries,
    } = effect
    else {
        return Err(Error::host("missing request failure"));
    };
    let events = crate::HookEvents::default();
    let reply = handler(RequestError {
        logger: host.owner.as_ref().and_then(|gate| gate.logger.clone()),
        events: events.clone(),
        step,
        turn,
        failure: failure.into(),
        consecutive_failures,
        retries,
        cancel: frame.cancel.clone(),
        snapshot: frame.snapshot.clone(),
    });
    let work = deadline::invoke(frame, reply);
    Ok(Pending::Callback(Box::pin(async move {
        match work.await {
            Ok(decision) => events.finish(Completion::RetryDecision {
                id,
                decision,
                failure: None,
                events: Vec::new(),
            }),
            Err(error) => Completion::hook_failed(id, error),
        }
    })))
}

impl SessionBuilder {
    /// Observe provider waits before the retry decorator calls its on-retry hook.
    /// By default no observer is installed. Each model invocation starts at attempt one.
    pub fn on_provider_retry(
        mut self,
        record: impl Fn(crate::runtime::ProviderRetryScheduledInput<'_>) + Send + Sync + 'static,
    ) -> Self {
        self.handlers.provider_retry = Some(std::sync::Arc::new(record));
        self
    }

    /// Decide whether to retry a failed model request. Without a handler it fails.
    /// The handler can await a delay. Run cancellation and time limits interrupt that wait.
    /// A retry is a new request and the report includes usage from the failed one.
    pub fn on_request_error<F, Fut>(self, review: F) -> Self
    where
        F: Fn(RequestError) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = RetryDecision> + Send + 'static,
    {
        self.try_on_request_error(move |input| {
            let reply = review(input);
            async move { Ok(reply.await) }
        })
    }

    /// Review a failed request and optionally fail the run instead. No review by default.
    pub fn try_on_request_error<F, Fut>(mut self, review: F) -> Self
    where
        F: Fn(RequestError) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<RetryDecision, Error>> + Send + 'static,
    {
        self.on_error = Some(Box::new(move |failure| Box::pin(review(failure))));
        self
    }
}
