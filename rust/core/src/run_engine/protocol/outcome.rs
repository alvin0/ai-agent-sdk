//! Typed terminal outcome shared by a run's public surfaces.
use super::ModelFailure;
use crate::{model::UsageCounters, run_engine::usage::UsageEvidence};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub(in crate::run_engine) reason: Reason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::run_engine) yielded: Option<bool>,
    pub(in crate::run_engine) text: crate::run_engine::text::Text,
    pub(in crate::run_engine) steps: u32,
    pub(in crate::run_engine) tool_calls: u32,
    pub(in crate::run_engine) trace_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::run_engine) usage: Option<Box<UsageCounters>>,
    #[serde(skip)]
    pub(in crate::run_engine) evidence: UsageEvidence,
    /// The abort cut off a callback of the turn. Such a run ends like one whose callback throws.
    #[serde(skip)]
    pub(in crate::run_engine) hook_aborted: bool,
    /// A callback broke off the turn. Nothing but its trace tells the end of such a turn.
    #[serde(skip)]
    pub(in crate::run_engine) broke_off: Option<BrokeOff>,
    /// The tool call that waited for its permission. Nothing says how it ends.
    #[serde(skip)]
    pub(in crate::run_engine) open_tool: Option<String>,
    /// The turn reached its end. A run that broke off before has nothing to wait for.
    #[serde(skip)]
    pub(in crate::run_engine) ended_turn: bool,
}

/// What the trace of a turn says that a callback broke off.
#[derive(Clone, Debug)]
pub(in crate::run_engine) enum BrokeOff {
    /// The error of the callback.
    Thrown(crate::run_engine::FailureDiagnostic),
    /// The turn had this end already, and then a hook stopped the run.
    Ended(Reason),
}

/// The answer that a caller can have confirmed.
#[derive(Clone, Debug, Serialize)]
pub struct Proposed {
    pub(in crate::run_engine) text: String,
    pub(in crate::run_engine) reason: Reason,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub(in crate::run_engine) enum Reason {
    Completed,
    Aborted,
    MaxTokens,
    UsageUnavailable {
        model_call_id: String,
    },
    BudgetExhausted {
        budget: super::super::step_budget::Budget,
        forced_final_answer: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        trigger: Option<BudgetTrigger>,
    },
    Error {
        failure: ModelFailure,
    },
    ConcludedByTool {
        tool_name: String,
    },
    EventBufferOverflow,
    HistoryLimit {
        message: String,
    },
    HostFailure {
        error: u32,
    },
}

impl Reason {
    pub(in crate::run_engine) fn failure(&self) -> Option<&ModelFailure> {
        if let Self::Error { failure } = self {
            Some(failure)
        } else {
            None
        }
    }
    pub(in crate::run_engine) fn trigger(&self) -> Option<BudgetTrigger> {
        if let Self::BudgetExhausted { trigger, .. } = self {
            *trigger
        } else {
            None
        }
    }

    pub(in crate::run_engine) fn unreported_call(&self) -> Option<&str> {
        if let Self::UsageUnavailable { model_call_id } = self {
            Some(model_call_id)
        } else {
            None
        }
    }
    pub(in crate::run_engine) const fn name(&self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Aborted => "aborted",
            Self::UsageUnavailable { .. } => "usage-unavailable",
            Self::MaxTokens => "max-tokens",
            Self::BudgetExhausted { .. } => "budget-exhausted",
            Self::ConcludedByTool { .. } => "concluded-by-tool",
            Self::Error { .. } | Self::EventBufferOverflow | Self::HistoryLimit { .. } | Self::HostFailure { .. } => {
                "error"
            }
        }
    }

    pub(in crate::run_engine) fn budget(&self) -> Option<&'static str> {
        match self {
            Self::BudgetExhausted { budget, .. } => Some(budget.label()),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
/// Why an allowance ran out before the absolute ceiling.
pub enum BudgetTrigger {
    /// Further work would spend tokens reserved for the final answer.
    ReportReserve,
}
