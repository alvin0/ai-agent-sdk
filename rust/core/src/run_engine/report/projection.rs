use super::ModelRecord;
use crate::model::UsageCounters;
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
    let totals: Vec<_> = calls.iter().filter_map(call_budget).collect();
    (!totals.is_empty()).then(|| crate::accounting::sum_budget_buckets(&totals))
}

pub(in crate::run_engine) fn call_budget(call: &ModelRecord) -> Option<f64> {
    usage_budget(&call.reported, call.estimated.as_ref().filter(|_| !call.authoritative))
}

pub(in crate::run_engine) fn usage_budget(reported: &UsageCounters, estimated: Option<&UsageCounters>) -> Option<f64> {
    let parts = [
        (
            &reported.input_tokens,
            estimated.and_then(|value| value.input_tokens.as_ref()),
        ),
        (
            &reported.output_tokens,
            estimated.and_then(|value| value.output_tokens.as_ref()),
        ),
        (
            &reported.cache_read_tokens,
            estimated.and_then(|value| value.cache_read_tokens.as_ref()),
        ),
        (
            &reported.cache_write_tokens,
            estimated.and_then(|value| value.cache_write_tokens.as_ref()),
        ),
    ]
    .into_iter()
    .filter_map(|(reported, estimated)| reported.as_ref().or(estimated).and_then(Value::as_f64))
    .collect::<Vec<_>>();
    let total = reported
        .total_tokens
        .as_ref()
        .or_else(|| estimated.and_then(|value| value.total_tokens.as_ref()))
        .and_then(Value::as_f64);
    (total.is_some() || !parts.is_empty())
        .then(|| crate::accounting::budget::project_budget(&parts, total.unwrap_or_default()))
}
