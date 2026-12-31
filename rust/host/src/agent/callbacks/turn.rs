//! Terminal hooks run as ordinary pending application futures.
use super::{Handlers, SessionBuilder, Task, TurnEndContext, TurnEndDecision, call};
use crate::{
    Error,
    core::run_engine::{Completion, EffectId, TerminalHook},
};
use std::future::Future;

pub(super) type Formatter = Box<dyn Fn(&crate::TerminalRecoveryContext) -> Result<String, Error> + Send + Sync>;

impl crate::Session {
    /// Read this conversation's terminal facts without advancing it. Use empty text for an unanswered request.
    pub fn terminal_recovery(&self, reason: &crate::EndReason, text: &str) -> crate::TerminalRecovery {
        self.state.terminal_recovery(reason, text)
    }

    /// Give the recovery message a fresh id. None uses the default text. The caller decides whether to append it.
    pub fn create_terminal_recovery_message(
        &self,
        recovery: crate::TerminalRecovery,
        formatted: Option<&str>,
    ) -> Result<crate::Message, Error> {
        Ok(recovery.message(&self.resources.identity::<16>()?, formatted))
    }
}

impl SessionBuilder {
    /// Supply a recovery message without starting another request. Disabled by default.
    /// An empty result or an error selects the engine's default text.
    pub fn on_terminal_recovery<F>(mut self, format: F) -> Self
    where
        F: Fn(&crate::TerminalRecoveryContext) -> Result<String, Error> + Send + Sync + 'static,
    {
        self.handlers.recovery = Some(Box::new(format));
        self
    }

    /// Review an answer when more work can be admitted. Defaults to accepting the answer.
    pub fn before_completion<F, Fut>(self, callback: F) -> Self
    where
        F: Fn(TurnEndContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = TurnEndDecision> + Send + 'static,
    {
        self.try_before_completion(move |input| {
            let reply = callback(input);
            async move { Ok(reply.await) }
        })
    }

    /// Review a candidate or fail the run. Accepts by default.
    pub fn try_before_completion<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(TurnEndContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<TurnEndDecision, Error>> + Send + 'static,
    {
        self.handlers.before_completion = Some(Box::new(move |input| Box::pin(callback(input))));
        self
    }

    /// Inspect the final outcome even when no steps remain. Defaults to ending the turn.
    pub fn on_turn_end<F, Fut>(self, callback: F) -> Self
    where
        F: Fn(TurnEndContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = TurnEndDecision> + Send + 'static,
    {
        self.try_on_turn_end(move |input| {
            let reply = callback(input);
            async move { Ok(reply.await) }
        })
    }

    /// Review any terminal outcome or fail the run. Ends by default.
    pub fn try_on_turn_end<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(TurnEndContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<TurnEndDecision, Error>> + Send + 'static,
    {
        self.handlers.on_turn_end = Some(Box::new(move |input| Box::pin(callback(input))));
        self
    }
}

impl Handlers {
    pub(in crate::agent) fn recover(&self, id: EffectId, context: &crate::TerminalRecoveryContext) -> Completion {
        let formatted = self.recovery.as_ref().and_then(|handler| handler(context).ok());
        Completion::TerminalRecovered { id, formatted }
    }

    pub(super) fn turn(
        &self,
        id: EffectId,
        hook: TerminalHook,
        (mut context, frame): (TurnEndContext, crate::core::run_engine::agent::HookFrame),
    ) -> Result<Task<Completion>, Error> {
        let handler = match hook {
            TerminalHook::BeforeCompletion => &self.before_completion,
            TerminalHook::OnTurnEnd => &self.on_turn_end,
        };
        context.cancel = frame.cancel.clone();
        let work = super::deadline::invoke(frame, call(handler, context)?);
        Ok(Box::pin(async move {
            match work.await {
                Ok(result) => result.complete(id),
                Err(error) => Completion::hook_failed(id, error),
            }
        }))
    }
}
