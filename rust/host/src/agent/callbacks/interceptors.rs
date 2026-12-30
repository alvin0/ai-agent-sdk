//! Host-owned interceptor bodies. The engine returns each selected slot and examines the answer.
use super::{
    Handlers, SessionBuilder, call,
    next::{Handler, Layer, NextDecision, Paused},
};
use crate::core::run_engine::{
    Completion,
    agent::{InterceptorProfile, NextReview, ResultReview},
};
use crate::{Error, PostToolDecision, PostToolReview, ToolDecision, ToolReview};
use std::future::Future;

/// An optional pair of pre- and post-tool handlers. Neither is installed by default.
#[derive(Default)]
pub struct ToolInterceptor {
    before: Option<Handler<ToolReview, ToolDecision>>,
    after: Option<Handler<PostToolReview, PostToolDecision>>,
}

impl ToolInterceptor {
    /// Create an empty interceptor.
    pub fn new() -> Self {
        Self::default()
    }

    /// Review a prepared invocation. Omitted by default.
    pub fn before<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ToolReview) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ToolDecision> + Send + 'static,
    {
        self.before = Some(Box::new(move |input| Layer::plain(Box::pin(callback(input)))));
        self
    }

    /// Review a result before it reaches the model. Omitted by default.
    pub fn after<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(PostToolReview) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = PostToolDecision> + Send + 'static,
    {
        self.after = Some(Box::new(move |input| Layer::plain(Box::pin(callback(input)))));
        self
    }

    /// Review arguments and await the inner decision. Replaces a previous before handler.
    pub fn before_with_next<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ToolReview, NextDecision<ToolDecision>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ToolDecision> + Send + 'static,
    {
        self.before = Some(Layer::wrap(callback));
        self
    }

    /// Review a tool result and optionally change the inner decision. Replaces a previous after handler.
    pub fn after_with_next<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(PostToolReview, NextDecision<PostToolDecision>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = PostToolDecision> + Send + 'static,
    {
        self.after = Some(Layer::wrap(callback));
        self
    }

    pub(super) fn profile(&self) -> InterceptorProfile {
        InterceptorProfile {
            before: self.before.is_some(),
            after: self.after.is_some(),
        }
    }
}

impl SessionBuilder {
    /// Append a review policy. A handler added by before_tool runs first, if present.
    pub fn interceptor(mut self, policy: ToolInterceptor) -> Self {
        self.handlers.interceptors.push(policy);
        self
    }
}

impl Handlers {
    pub(in crate::agent) fn reviews_tools(&self) -> bool {
        self.review.is_some() || !self.interceptors.is_empty()
    }

    fn registered(&self, index: usize) -> Result<&ToolInterceptor, Error> {
        self.interceptors
            .get(index)
            .ok_or_else(|| Error::host("unknown tool interceptor"))
    }

    pub(super) fn pre_tool(&self, index: Option<usize>, input: ToolReview) -> Result<Layer<ToolDecision>, Error> {
        let Some(index) = index else {
            return call(&self.review, input).map(Layer::plain);
        };
        let f = self
            .registered(index)?
            .before
            .as_ref()
            .ok_or_else(|| Error::host("missing before handler"))?;
        Ok(f(input))
    }
}

pub(in crate::agent) struct AfterTool {
    call: ToolReview,
    review: ResultReview,
    pending: Option<Layer<PostToolDecision>>,
    waiting: Vec<Paused<PostToolDecision>>,
}

impl AfterTool {
    pub(super) fn new(call: ToolReview, review: ResultReview) -> Self {
        Self {
            call,
            review,
            pending: None,
            waiting: Vec::new(),
        }
    }

    pub(in crate::agent) async fn finish(&mut self, handlers: &Handlers) -> Result<Completion, Error> {
        loop {
            let decision = match self.pending.as_mut() {
                Some(pending) => match pending.advance().await {
                    Ok(answer) => answer,
                    Err(task) => {
                        self.waiting.push(task);
                        self.review.suspend()
                    }
                },
                None => PostToolDecision::Continue,
            };
            match self.review.advance(&self.call, decision)? {
                NextReview::Complete(receipt) => return Ok(*receipt),
                NextReview::Call(slot, input) => {
                    let f = handlers
                        .registered(slot)?
                        .after
                        .as_ref()
                        .ok_or_else(|| Error::host("missing after handler"))?;
                    self.pending = Some(f(input));
                }
                NextReview::Return(inner) => {
                    let outer = self
                        .waiting
                        .pop()
                        .ok_or_else(|| Error::host("missing after continuation"))?;
                    self.pending = Some(outer.resume(inner));
                }
            }
        }
    }
}
