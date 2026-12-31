use super::{Coverage, ModelRecord};
use crate::accounting::budget::{self, Attempts};
use crate::model::UsageCounters;
use crate::run_engine::usage::read;
use serde_json::Value;

pub(super) fn estimated_totals<'a>(rows: impl Iterator<Item = &'a UsageCounters>) -> Option<UsageCounters> {
    let mut counters = rows.map(|row| super::super::usage::validate(row).counters).peekable();
    counters.peek()?;
    match crate::accounting::sum_usage_counters(counters) {
        Ok(sum) => Some(super::super::usage::projected(sum.counters)),
        Err(fault) => Some(super::super::usage::projected(fault.counters)),
    }
}

pub(super) fn budget(calls: &[ModelRecord]) -> Option<f64> {
    calls.iter().map(call_budget).fold(None, budget::merged)
}

pub(in crate::run_engine) fn call_budget(call: &ModelRecord) -> Option<f64> {
    let mut attempts = Attempts::default();
    for attempt in &call.attempts {
        let amount = budget::tokens(
            read(&attempt.reported),
            attempt
                .extra
                .get("estimated")
                .map(crate::accounting::usage::read_counters),
            attempt.coverage == Coverage::Complete,
            attempt.extra.get("budgetTokens").and_then(Value::as_f64),
        );
        attempts.include(attempt.dispatch_state, amount);
    }
    attempts.charge(budget::tokens(
        read(&call.reported),
        call.estimated.as_ref().map(read),
        call.authoritative,
        call.extra.get("budgetTokens").and_then(Value::as_f64),
    ))
}
