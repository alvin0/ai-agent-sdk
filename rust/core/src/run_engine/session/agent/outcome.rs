//! Public view of the outcome retained by the session and the response.
use super::{EndReason, Error, Response, Session, Usage, controls::CompletionSubmission};
use crate::run_engine::{report::OwnedUsageReport, session::response};
use std::sync::Arc;

/// The last answer admitted by the engine. Clones share the immutable outcome, never the history.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(transparent)]
pub struct AgentRunOutcome(pub(super) Arc<response::Captured>);

impl AgentRunOutcome {
    pub(in crate::run_engine::session) fn terminal_reason(&self) -> &crate::run_engine::Reason {
        &self.0.turn.facts.reason
    }

    /// Turn trace, distinct from a parent run trace.
    pub fn trace_id(&self) -> &str {
        &self.0.turn.facts.trace_id
    }
    /// Selected mode. Basic is the default.
    pub fn mode(&self) -> &str {
        self.0.mode
    }
    /// Why the turn ended, or the failure that stopped it.
    pub fn reason(&self) -> Result<EndReason, Error> {
        EndReason::from_engine(self.terminal_reason(), None)
    }
    /// Provider failure details, absent unless the model reported a failure.
    pub fn failure(&self) -> Option<&crate::run_engine::ModelFailure> {
        self.terminal_reason().failure()
    }
    /// The reserve which ended normal work, if any.
    pub fn trigger(&self) -> Option<super::BudgetTrigger> {
        self.terminal_reason().trigger()
    }
    /// The model call without authoritative usage that stopped this turn, if any.
    pub fn model_call_id(&self) -> Option<&str> {
        self.terminal_reason().unreported_call()
    }
    /// Whether a turn hook yielded its answer. None if the field was omitted.
    pub fn yielded(&self) -> Option<bool> {
        self.0.turn.facts.yielded
    }
    /// Final answer text. Empty when the model returned none.
    pub fn text(&self) -> &str {
        &self.0.turn.facts.text
    }
    /// Number of model steps, including finalization.
    pub fn steps(&self) -> u32 {
        self.0.turn.facts.steps
    }
    /// Number of tool calls charged to the turn.
    pub fn tool_calls(&self) -> u32 {
        self.0.turn.facts.tool_calls
    }
    /// Reported token counters. None when the provider reported no counters.
    pub fn usage(&self) -> Option<Usage> {
        self.0.turn.facts.usage.as_deref().map(Usage::from)
    }
    /// Full turn bill including incomplete evidence and local estimates.
    pub fn usage_report(&self) -> &OwnedUsageReport {
        &self.0.turn.usage_report
    }
    /// Whether the mode considered the task complete.
    pub fn completed(&self) -> bool {
        self.0.completed
    }
    /// Accepted completion submission, absent by default.
    pub fn completion(&self) -> Option<&CompletionSubmission> {
        self.0.completion.as_ref()
    }
}

impl Response {
    /// Outcome shared with the session, including trace, mode, turn usage and completion.
    pub fn outcome(&self) -> &AgentRunOutcome {
        &self.outcome
    }
}

impl Session {
    /// Last terminal outcome, absent before a turn completes and after reset.
    pub fn last_outcome(&self) -> Option<&AgentRunOutcome> {
        self.last_outcome.as_ref()
    }
}
