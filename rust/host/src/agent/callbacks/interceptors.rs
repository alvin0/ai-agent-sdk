//! Host-owned interceptor bodies. The engine returns each selected slot and examines the answer.
use super::{
    Handlers, SessionBuilder, call,
    next::{Handler, Layer, NextDecision, Paused},
};
use crate::core::run_engine::{
    Completion,
    agent::{InterceptorProfile, NextReview, ResultReview},
};
use crate::execution::{LocalTool, ToolExecution};
use crate::{Error, PostToolDecision, PostToolReview, ToolDecision, ToolReview};
use std::future::Future;
use std::sync::Arc;
type Around = Arc<dyn Fn(ToolReview, LocalTool) -> LocalTool + Send + Sync>;

type Rewrites = Box<dyn Fn(&ToolReview) -> bool + Send + Sync>;
type Notice = Arc<dyn Fn(crate::PermissionDenied) -> super::Task<()> + Send + Sync>;
/// Optional handlers for tool review, permission, execution and publication. None is installed by default.
#[derive(Default)]
pub struct ToolInterceptor {
    execution: Option<Around>,
    pub(super) permission: Option<super::Handler<crate::PermissionRequest, crate::PermissionDecision>>,
    pub(super) denied: Option<Notice>,
    pub(super) rewrites: Option<Rewrites>,
    before: Option<Handler<ToolReview, ToolDecision>>,
    after: Option<Handler<PostToolReview, PostToolDecision>>,
}

impl ToolInterceptor {
    /// Create an empty interceptor.
    pub fn new() -> Self {
        Self::default()
    }

    /// Intercept authorized calls. Local execution without a store is the default.
    /// Only the selected backend can start the local continuation.
    pub fn execution(execution: ToolExecution) -> Self {
        Self::new().around(move |input, next| {
            let execution = execution.clone();
            async move { execution.execute(input, next).await }
        })
    }

    /// Wrap the authorized operation. Await the continuation once or supply a result directly.
    /// No wrapper is used by default. The last wrapper on this interceptor replaces the previous one.
    pub fn around<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ToolReview, LocalTool) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<crate::ToolResult, Error>> + Send + 'static,
    {
        self.execution = Some(Arc::new(move |input, next| Box::pin(callback(input, next))));
        self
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
            permission: self.permission.is_some(),
            denied: self.denied.is_some(),
            after: self.after.is_some(),
            around: self.execution.is_some(),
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

    pub(in crate::agent) fn execution(
        &self,
        index: usize,
        call: ToolReview,
        next: LocalTool,
    ) -> Result<LocalTool, Error> {
        let f = self
            .registered(index)?
            .execution
            .clone()
            .ok_or_else(|| Error::host("missing execution backend"))?;
        Ok(Box::pin(async move { f(call, next).await }))
    }

    pub(super) fn registered(&self, index: usize) -> Result<&ToolInterceptor, Error> {
        self.interceptors
            .get(index)
            .ok_or_else(|| Error::host("unknown tool interceptor"))
    }

    pub(super) fn pre_tool(
        &self,
        request: &mut crate::core::run_engine::agent::Interception,
        input: ToolReview,
    ) -> Result<Layer<ToolDecision>, Error> {
        let Some(index) = request.index else {
            return call(&self.review, input).map(Layer::plain);
        };
        let policy = self.registered(index)?;
        request.arguments.check(|| policy.rewrites.as_ref().map(|f| f(&input)));
        let f = policy
            .before
            .as_ref()
            .ok_or_else(|| Error::host("missing before handler"))?;
        Ok(f(input))
    }
}

pub(in crate::agent) struct AfterTool {
    call: ToolReview,
    review: ResultReview,
    notice: Option<super::Task<Completion>>,
    started: Option<tokio::time::Instant>,
    pending: Option<Layer<PostToolDecision>>,
    waiting: Vec<Paused<PostToolDecision>>,
}

impl AfterTool {
    pub(super) fn new(call: ToolReview, review: ResultReview, started: Option<tokio::time::Instant>) -> Self {
        Self {
            call,
            review,
            pending: None,
            started,
            notice: None,
            waiting: Vec::new(),
        }
    }

    pub(in crate::agent) async fn finish(
        &mut self,
        handlers: &Handlers,
        identity: (Option<&str>, Option<&str>),
    ) -> Result<Completion, Error> {
        loop {
            if let Some(task) = &mut self.notice {
                return Ok(task.await);
            }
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
            self.review.elapsed(self.started.map(|time| time.elapsed()));
            match self.review.advance(&self.call, decision)? {
                NextReview::Lifecycle(mut wave) => {
                    wave.identify(identity.0, identity.1);
                    self.notice = Some(handlers.fire(*wave)?);
                }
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
