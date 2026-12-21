//! Typed terminal outcome shared by a run's public surfaces.
use super::ModelFailure;
use crate::{model::UsageCounters, run_engine::usage::UsageEvidence};
use serde::Serialize;

#[derive(Debug, Serialize)]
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

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::run_engine) enum BudgetTrigger {
    ReportReserve,
}
