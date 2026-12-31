use super::{AttemptRecord, Coverage, ModelRecord};
use crate::accounting::budget::{self, Attempts};
use crate::model::UsageCounters;
use crate::run_engine::usage::read;
use serde_json::Value;

pub(super) fn estimated_totals<'a>(rows: impl Iterator<Item = &'a UsageCounters>) -> Option<UsageCounters> {
    estimates(rows, &mut Default::default())
}

fn estimates<'a>(
    rows: impl Iterator<Item = &'a UsageCounters>,
    charges: &mut crate::accounting::usage::summary::Charges,
) -> Option<UsageCounters> {
    let mut counters = rows.map(|row| super::super::usage::validate(row).counters).peekable();
    counters.peek()?;
    match crate::accounting::sum_usage_counters(counters) {
        Ok(sum) => {
            charges.aggregation(sum.overflow);
            Some(super::super::usage::projected(sum.counters))
        }
        Err(fault) => Some(super::super::usage::projected(fault.counters)),
    }
}

pub(super) fn budget(calls: &[ModelRecord], overflow: bool) -> (Option<UsageCounters>, Option<f64>, Vec<&'static str>) {
    let mut charges = crate::accounting::usage::summary::Charges::default();
    charges.aggregation(overflow);
    let estimated = estimates(calls.iter().filter_map(|row| row.estimated.as_ref()), &mut charges);
    for call in calls {
        charges.record(logical_cost(call), call.attempts.iter().map(attempt_cost));
    }
    let (cost, warnings) = charges.finish();
    (estimated, cost, warnings)
}

pub(in crate::run_engine) fn call_budget(call: &ModelRecord) -> Option<f64> {
    let mut attempts = Attempts::default();
    for (dispatch, amount) in call.attempts.iter().map(attempt_cost) {
        attempts.include(dispatch, amount);
    }
    attempts.charge(logical_cost(call))
}

fn attempt_cost(attempt: &AttemptRecord) -> (budget::AttemptDispatch, Option<f64>) {
    let amount = budget::tokens(
        read(&attempt.reported),
        attempt
            .extra
            .get("estimated")
            .map(crate::accounting::usage::read_counters),
        attempt.coverage == Coverage::Complete,
        attempt.extra.get("budgetTokens").and_then(Value::as_f64),
    );
    (attempt.dispatch_state, amount)
}

fn logical_cost(call: &ModelRecord) -> Option<f64> {
    budget::tokens(
        read(&call.reported),
        call.estimated.as_ref().map(read),
        call.authoritative,
        call.extra.get("budgetTokens").and_then(Value::as_f64),
    )
}
