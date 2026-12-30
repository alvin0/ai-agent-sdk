//! Terminal hooks run as ordinary pending application futures.
use super::{Handlers, SessionBuilder, Task, TurnEndContext, TurnEndDecision, call};
use crate::{
    Error,
    core::run_engine::{Completion, EffectId, TerminalHook},
};
use std::future::Future;

impl SessionBuilder {
    /// Review an answer when more work can be admitted. Defaults to accepting the answer.
    pub fn before_completion<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(TurnEndContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = TurnEndDecision> + Send + 'static,
    {
        self.handlers.before_completion = Some(Box::new(move |input| Box::pin(callback(input))));
        self
    }

    /// Inspect the final outcome even when no steps remain. Defaults to ending the turn.
    pub fn on_turn_end<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(TurnEndContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = TurnEndDecision> + Send + 'static,
    {
        self.handlers.on_turn_end = Some(Box::new(move |input| Box::pin(callback(input))));
        self
    }
}

impl Handlers {
    pub(super) fn turn(
        &self,
        id: EffectId,
        hook: TerminalHook,
        context: TurnEndContext,
    ) -> Result<Task<Completion>, Error> {
        let handler = match hook {
            TerminalHook::BeforeCompletion => &self.before_completion,
            TerminalHook::OnTurnEnd => &self.on_turn_end,
        };
        let scope = super::super::lifecycle::Scope(context.cancel.clone());
        let work = call(handler, context)?;
        Ok(Box::pin(async move {
            let result = work.await;
            drop(scope);
            result.complete(id)
        }))
    }
}
