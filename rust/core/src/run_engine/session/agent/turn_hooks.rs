//! Present the existing terminal gate to application callbacks.
use super::{Cancel, EndReason, Error, HookSnapshot, Message, Usage};
use crate::run_engine::{Completion, Effect, EffectId, TerminalDecision};
use crate::run_engine::{report::OwnedUsageReport, session::response};
use std::sync::Arc;

/// A candidate answer, before it is committed. The callback may add messages while capacity remains.
#[derive(Clone)]
#[non_exhaustive]
pub struct TurnEndContext {
    candidate: Arc<response::Candidate>,
    /// Journal before admission of this answer, including the final assistant message if present.
    pub snapshot: HookSnapshot,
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

impl TurnEndContext {
    /// The entire candidate as it would be supplied to a turn hook.
    pub fn outcome(&self) -> impl serde::Serialize + '_ {
        self.candidate.as_ref()
    }
    /// Stable name of the candidate termination reason, including error and aborted.
    pub fn reason_kind(&self) -> &'static str {
        self.candidate.facts.reason.name()
    }
    /// Provider failure details, absent unless the model reported a failure.
    pub fn failure(&self) -> Option<&crate::run_engine::ModelFailure> {
        self.candidate.facts.reason.failure()
    }
    /// The reserve which ended normal work, if any.
    pub fn trigger(&self) -> Option<super::BudgetTrigger> {
        self.candidate.facts.reason.trigger()
    }
    /// The model call without authoritative usage that stopped this turn, if any.
    pub fn model_call_id(&self) -> Option<&str> {
        self.candidate.facts.reason.unreported_call()
    }
    /// The stable identity of this turn.
    pub fn trace_id(&self) -> &str {
        &self.candidate.facts.trace_id
    }
    /// Counters when all required model steps reported usage, otherwise absent.
    pub fn usage(&self) -> Option<Usage> {
        self.candidate.facts.usage.as_deref().map(Usage::from)
    }
    /// Accounting including partial usage and estimates.
    pub fn usage_report(&self) -> &OwnedUsageReport {
        &self.candidate.usage_report
    }
    /// Whether an earlier hook yielded, false by default.
    pub fn yielded(&self) -> bool {
        self.candidate.facts.yielded.unwrap_or_default()
    }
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
    pub(in crate::run_engine::session) fn supply_candidate(
        &mut self,
        turn: &response::TurnOutcome<'_>,
        snapshot: &HookSnapshot,
    ) {
        if let Self::TerminalHook {
            candidate,
            can_continue,
            ..
        } = self
        {
            let outcome = turn.facts;
            *candidate = Some(Box::new(TurnEndContext {
                candidate: Arc::new(turn.candidate()),
                snapshot: snapshot.clone(),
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
