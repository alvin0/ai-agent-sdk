use super::{error, flag, text};
use crate::{
    accounting::{add_usage_counter_sets, rollup::merge_usage_counter_rows, validate_usage_counters},
    observation::constants::COUNTER_KEYS,
};
use serde_json::Value;

const ABSENT: f64 = f64::NEG_INFINITY;

pub(super) struct Summary {
    pub coverage: &'static str,
    pub reported: Value,
    pub billed: usize,
    pub overflow: bool,
    pub error: Option<Value>,
}

pub(super) fn counters(source: Option<&Value>) -> [f64; 6] {
    COUNTER_KEYS.map(|key| match source.and_then(|value| value.get(key)) {
        None => ABSENT,
        Some(v) => v.as_f64().unwrap_or(f64::NAN),
    })
}

pub(super) fn present(mask: f64, bit: f64) -> bool {
    (mask / bit).floor() % 2. == 1.
}

pub(super) fn invalid(mask: f64) -> impl Iterator<Item = &'static str> {
    COUNTER_KEYS
        .into_iter()
        .zip([1., 2., 4., 8., 16., 32.])
        .filter_map(move |(key, bit)| present(mask, bit).then_some(key))
}

fn failure(coverage: &str, overflow: bool, bad: f64, relations: f64) -> Option<Value> {
    if overflow {
        return Some(error(
            "UsageValidationError",
            "USAGE_COUNTER_OVERFLOW",
            "provider usage counters overflowed safe integer aggregation",
        ));
    }
    if bad != 0. || relations != 0. {
        let fields = invalid(bad).chain(invalid(relations)).collect::<Vec<_>>().join(", ");
        return Some(error(
            "UsageValidationError",
            "USAGE_INVALID",
            &format!("provider usage contained invalid fields: {fields}"),
        ));
    }
    (coverage == "missing").then(|| {
        error(
            "UsageMissingError",
            "USAGE_MISSING",
            "model call may have been dispatched but no provider usage was reported",
        )
    })
}

fn any(attempt: &Value) -> bool {
    counters(attempt.get("reported")).iter().any(|v| *v != ABSENT)
}

fn coverage(facts: &Value, attempts: &[Value], complete: bool, supplemented: bool) -> &'static str {
    if attempts.is_empty() && !flag(facts, "declared") {
        return match (facts.get("usage"), complete) {
            (Some(_), true) => "complete",
            (Some(_), false) => "partial",
            _ if !flag(facts, "sent") || !flag(facts, "route") => "not-applicable",
            _ => "missing",
        };
    }
    let sent = attempts.iter().filter(|a| text(a, "dispatchState") != "not-sent");
    if sent.clone().next().is_none() {
        "not-applicable"
    } else if !supplemented && sent.clone().all(|a| text(a, "coverage") == "complete") {
        "complete"
    } else if sent.clone().any(any) || sent.clone().all(|a| text(a, "coverage") == "complete") {
        "partial"
    } else {
        "missing"
    }
}

fn partial(facts: &Value, attempts: &[Value], present: bool) -> &'static str {
    if present {
        "partial"
    } else if attempts.is_empty() && !flag(facts, "sent") {
        "not-applicable"
    } else {
        "missing"
    }
}

pub(super) fn summarize(facts: &Value, attempts: &[Value]) -> Summary {
    let direct = validate_usage_counters(&counters(facts.get("usage")), true);
    let [a, b, c, d, e, f, bad, relations, flags] = direct;
    let rows: Vec<_> = attempts.iter().flat_map(|row| counters(row.get("reported"))).collect();
    let [i, j, k, l, m, n, exceeded] = add_usage_counter_sets(&rows);
    let merged = merge_usage_counter_rows(&[i, j, k, l, m, n, a, b, c, d, e, f]).unwrap_or([ABSENT; 10]);
    let [a, b, c, d, e, f, _, _, merged_flags, supplement] = merged;
    let overflow = exceeded != 0. || present(flags, 2.) || present(merged_flags, 2.);
    let reported: serde_json::Map<_, _> = COUNTER_KEYS
        .into_iter()
        .zip([a, b, c, d, e, f])
        .filter(|(_, v)| *v != ABSENT)
        .map(|(k, v)| (k.into(), Value::from(v)))
        .collect();
    let coverage = if flag(facts, "unsettled") {
        partial(facts, attempts, !reported.is_empty())
    } else {
        coverage(facts, attempts, present(flags, 1.), supplement == 1.)
    };
    let billed = if attempts.is_empty() {
        usize::from(matches!(coverage, "missing" | "partial"))
    } else {
        attempts
            .iter()
            .filter(|a| text(a, "dispatchState") != "not-sent" && !any(a))
            .count()
    };
    Summary {
        coverage,
        reported: Value::Object(reported),
        billed,
        overflow,
        error: failure(coverage, overflow, bad, relations),
    }
}
