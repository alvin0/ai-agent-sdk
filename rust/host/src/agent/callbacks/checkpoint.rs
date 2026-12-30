//! Pass the final request through an application checkpoint. The engine holds the ticket until dispatch.
use super::{Handlers, Task};
use crate::{
    Cancel, ContextOptimizer, Error, ModelRequest, SessionBuilder, StepAction,
    core::{
        memory::archive::{Projection, ProjectionInput},
        run_engine::{Completion, EffectId},
    },
};
use std::sync::Arc;

impl SessionBuilder {
    /// Apply this optimizer after the application's step hook. No optimizer is installed by default.
    /// To read stored observations, add [ContextOptimizer::retrieval_tool] when building the agent.
    pub fn context_optimizer(mut self, optimizer: ContextOptimizer) -> Self {
        self.handlers.optimizer = Some(optimizer);
        self
    }

    /// Persist or inspect the fully projected request. The default is no callback.
    /// A failure prevents dispatch and leaves observation exposure counts unchanged.
    pub fn before_model_request<F, Fut>(mut self, checkpoint: F) -> Self
    where
        F: Fn(ModelRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.handlers.checkpoint = Some(Box::new(move |request| Box::pin(checkpoint(request))));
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
        step: crate::BeforeStep,
        input: (Option<Arc<ProjectionInput>>, Cancel),
    ) -> Result<Task<Completion>, Error> {
        let (Some(projection), Some(optimizer)) = (input.0, self.optimizer.clone()) else {
            let reply = super::call(&self.step, step)?;
            return Ok(Box::pin(async move { Completion::step_answer(id, reply.await) }));
        };
        let original = step.messages.clone();
        let answer = self.step.as_ref().map(|hook| hook(step));
        Ok(Box::pin(async move {
            let response = match answer {
                Some(call) => call.await,
                None => StepAction::Proceed,
            };
            response
                .projected(id, original, move |messages| async move {
                    optimizer.project(&projection, &messages, input.1).await
                })
                .await
        }))
    }

    pub(in crate::agent) fn persist(&self, id: EffectId, request: &ModelRequest) -> Task<Completion> {
        let reply = self.checkpoint.as_ref().map(|callback| callback(request.clone()));
        let accepted = self
            .optimizer
            .clone()
            .map(|optimizer| (optimizer, request.messages.clone()));
        let commit = move || {
            if let Some((optimizer, messages)) = accepted {
                optimizer.checkpoint(&messages);
            }
        };
        Box::pin(async move {
            let result = match reply {
                Some(pending) => pending.await,
                None => Ok(()),
            };
            Completion::model_checkpoint(id, result, commit).await
        })
    }
}
