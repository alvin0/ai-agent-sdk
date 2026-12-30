//! Present the existing terminal gate to application callbacks.
use super::{Cancel, EndReason, Error, Message};
use crate::run_engine::{Completion, Effect, EffectId, Outcome, TerminalDecision};
use std::sync::Arc;

/// A candidate answer, before it is committed. The callback may add messages while capacity remains.
#[derive(Clone)]
#[non_exhaustive]
pub struct TurnEndContext {
    /// Why the turn would finish, or the underlying failure.
    pub reason: Result<EndReason, Error>,
    /// Latest assistant text. Empty if the model did not supply any.
    pub text: String,
    /// Number of model steps so far, starting at zero.
    pub steps: u32,
    /// Number of calls so far, starting at zero.
    pub tool_calls: u32,
    /// Whether the engine can consume additional messages.
    pub can_continue: bool,
    /// Cancellation scope for this invocation.
    pub cancel: Cancel,
}

impl std::fmt::Debug for TurnEndContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnEndContext")
            .field("reason", &self.reason)
            .field("steps", &self.steps)
            .field("tool_calls", &self.tool_calls)
            .field("can_continue", &self.can_continue)
            .finish_non_exhaustive()
    }
}

/// A terminal callback's choice. End defers to the remaining gates by default.
#[derive(Default)]
pub enum TurnEndDecision {
    /// Keep the current candidate and defer to other hooks.
    #[default]
    End,
    /// Yield the candidate answer immediately.
    Yield,
    /// Stage application-sourced user messages for another step if the budget permits.
    Continue(Vec<Arc<Message>>),
}

impl TurnEndDecision {
    /// Return this answer to the terminal gate that requested it.
    pub fn complete(self, id: EffectId) -> Completion {
        let decision = match self {
            Self::End => None,
            Self::Yield => Some(TerminalDecision::Yield),
            Self::Continue(messages) => Some(TerminalDecision::Messages(messages)),
        };
        Completion::TerminalDecision {
            id,
            decision,
            text: None,
        }
    }
}

impl Effect {
    pub(in crate::run_engine::session) fn supply_candidate(&mut self, outcome: &Outcome) {
        if let Self::TerminalHook {
            candidate,
            can_continue,
            ..
        } = self
        {
            *candidate = Some(Box::new(TurnEndContext {
                reason: EndReason::from_engine(&outcome.reason, None),
                text: outcome.text.to_string(),
                steps: outcome.steps,
                tool_calls: outcome.tool_calls,
                can_continue: *can_continue,
                cancel: Cancel::new(),
            }));
        }
    }
}
