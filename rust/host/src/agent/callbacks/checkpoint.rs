//! Persist the final request before provider dispatch and calls after authorization.
use super::{Handlers, Task, deadline::invoke};
use crate::{
    Cancel, ContextOptimizer, Error, HookSnapshot, ModelRequest, SessionBuilder, StepAction,
    core::{
        memory::archive::{Projection, ProjectionInput},
        run_engine::{Completion, EffectId, ToolCall, agent::HookFrame},
    },
};
use std::sync::Arc;

/// Work whose journal must be durable before dispatch.
#[non_exhaustive]
pub enum CheckpointRequest {
    /// Final projected model input, including the selected model.
    Model(Box<ModelRequest>),
    /// A pending call as recorded in history.
    Tool(ToolCall),
}

/// The operation blocked on persistence and the corresponding journal.
#[non_exhaustive]
pub struct CheckpointContext {
    /// Pending model or tool call.
    pub request: CheckpointRequest,
    /// Committed history through the pending call, before any result.
    pub snapshot: HookSnapshot,
    /// Interrupts only this checkpoint.
    pub cancel: Cancel,
}

impl CheckpointContext {
    /// Event name as supplied to a TypeScript checkpoint.
    pub fn kind(&self) -> &'static str {
        match self.request {
            CheckpointRequest::Model(_) => "before-model-request",
            CheckpointRequest::Tool(_) => "before-tool-dispatch",
        }
    }
}

impl SessionBuilder {
    /// Apply this optimizer after the application's step hook. No optimizer is installed by default.
    /// To read stored observations, add [ContextOptimizer::retrieval_tool] when building the agent.
    pub fn context_optimizer(mut self, optimizer: ContextOptimizer) -> Self {
        self.handlers.optimizer = Some(optimizer);
        self
    }

    /// Persist or inspect only model requests. The default is no callback.
    /// Replaces `checkpoint`. Failure stops dispatch without marking observations as exposed.
    pub fn before_model_request<F, Fut>(mut self, checkpoint: F) -> Self
    where
        F: Fn(ModelRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.handlers.checkpoint = Some(Box::new(move |input| match input.request {
            CheckpointRequest::Model(request) => Box::pin(checkpoint(*request)),
            CheckpointRequest::Tool(_) => Box::pin(std::future::ready(Err(Error::host("unexpected tool checkpoint")))),
        }));
        self.handlers.checkpoint_tools = false;
        self
    }

    /// Persist model and tool dispatches. Off by default. Replaces `before_model_request`.
    /// A failed checkpoint prevents that operation from starting.
    pub fn checkpoint<F, Fut>(mut self, hook: F) -> Self
    where
        F: Fn(CheckpointContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.handlers.checkpoint = Some(Box::new(move |input| Box::pin(hook(input))));
        self.handlers.checkpoint_tools = true;
        self
    }
}

impl Handlers {
    pub(super) fn projection(&self) -> Projection {
        self.optimizer
            .as_ref()
            .map_or(Projection::Disabled, ContextOptimizer::projection)
    }

    pub(super) fn before(
        &self,
        id: EffectId,
        mut step: crate::BeforeStep,
        input: (Option<Arc<ProjectionInput>>, HookFrame),
    ) -> Result<Task<Completion>, Error> {
        let (projection, frame) = input;
        step.logger.clone_from(&self.logger);
        step.snapshot = frame.snapshot.clone();
        step.finalizing = frame.finalizing;
        step.cancel = frame.cancel.clone();
        let optimizer = self.optimizer.clone();
        let events = step.events.clone();
        let original = step.messages.clone();
        let answer = self.step.as_ref().map(|hook| hook(step));
        if answer.is_none() && optimizer.is_none() {
            return Err(Error::host("missing step handler"));
        }
        let signal = frame.cancel.clone();
        let response = invoke(
            frame,
            Box::pin(async move {
                let action = match answer {
                    Some(call) => call.await?,
                    None => StepAction::Proceed,
                };
                let (Some(projection), Some(optimizer)) = (projection, optimizer) else {
                    return Ok(Completion::step_answer(id, action));
                };
                Ok(action
                    .projected(id, original, move |messages| async move {
                        optimizer.project(&projection, &messages, signal).await
                    })
                    .await)
            }),
        );
        Ok(Box::pin(async move {
            response
                .await
                .map(|answer| events.finish(answer))
                .unwrap_or_else(|err| Completion::hook_failed(id, err))
        }))
    }

    fn save(&self, frame: HookFrame, request: impl FnOnce() -> CheckpointRequest) -> Task<Result<(), Error>> {
        let Some(callback) = self.checkpoint.as_ref() else {
            return Box::pin(std::future::ready(Ok(())));
        };
        let work = callback(CheckpointContext {
            request: request(),
            snapshot: frame.snapshot.clone(),
            cancel: frame.cancel.clone(),
        });
        invoke(frame, work)
    }

    pub(in crate::agent) fn persist(&self, id: EffectId, request: &ModelRequest, frame: HookFrame) -> Task<Completion> {
        let signal = frame.cancel.clone();
        let reply = self.save(frame, || {
            let mut projected = request.clone();
            projected.cancel = signal;
            CheckpointRequest::Model(Box::new(projected))
        });
        let accepted = self
            .optimizer
            .clone()
            .map(|optimizer| (optimizer, request.messages.clone()));
        let commit = move || {
            if let Some((optimizer, messages)) = accepted {
                optimizer.checkpoint(&messages);
            }
        };
        Box::pin(async move { Completion::model_checkpoint(id, reply.await, commit).await })
    }

    pub(in crate::agent) fn persist_call(&self, id: EffectId, call: ToolCall, frame: HookFrame) -> Task<Completion> {
        let reply = self.save(frame, || CheckpointRequest::Tool(call));
        Box::pin(async move { Completion::tool_checkpoint(id, reply.await) })
    }
}
