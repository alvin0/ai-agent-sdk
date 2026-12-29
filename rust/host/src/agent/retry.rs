//! The engine decides whether to offer the failed request for review.
use super::SessionBuilder;
use crate::{Cancel, Error, RetryDecision};
use std::{future::Future, pin::Pin};

pub(super) type Review = Pin<Box<dyn Future<Output = RetryDecision> + Send>>;
pub(super) type Handler = Box<dyn Fn(RequestError) -> Review + Send + Sync>;

/// The failure and the counters at a request retry boundary.
#[non_exhaustive]
pub struct RequestError {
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

impl SessionBuilder {
    /// Decide whether to retry a failed model request. Without a handler it fails.
    /// The handler can await a delay. Run cancellation and time limits interrupt that wait.
    /// A retry is a new request and the report includes usage from the failed one.
    pub fn on_request_error<F, Fut>(mut self, review: F) -> Self
    where
        F: Fn(RequestError) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = RetryDecision> + Send + 'static,
    {
        self.on_error = Some(Box::new(move |failure| Box::pin(review(failure))));
        self
    }
}
