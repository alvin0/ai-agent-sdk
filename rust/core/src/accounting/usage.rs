pub(crate) mod summary;
use super::{
    UsageCounters,
    budget::{self, AttemptDispatch},
    rollup::usage_coverage_rollup,
    sum_usage_counters,
};
use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Map, Value, json};

use crate::observation::constants::COUNTER_KEYS as KEYS;
const OVERFLOW: &str = "USAGE_COUNTER_OVERFLOW";

pub(crate) const TOTAL_FIELDS: [(&str, &str); 4] = [
    ("inputTokens", "inputTokens"),
    ("outputTokens", "outputTokens"),
    ("cachedInputTokens", "cacheReadTokens"),
    ("reasoningTokens", "reasoningTokens"),
];

/// Project the public token totals from reported counters.
pub fn usage_totals(reported: &Value) -> Value {
    Value::Object(
        TOTAL_FIELDS
            .into_iter()
            .filter_map(|(target, source)| Some((target.to_owned(), reported.get(source)?.clone())))
            .collect(),
    )
}

pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "usageAggregate" => aggregate(input, host),
        "usageBudgetTotal" => Ok(budget_total(input).map_or(Value::Null, |total| json!(total))),
        "usageCountersMissing" => {
            let estimated = field(input, "estimated");
            let reported = field(input, "reported");
            Ok(Value::Object(project(
                estimated,
                KEYS.into_iter().filter(|key| reported.get(key).is_none()),
            )))
        }
        "usageAuthoritative" => {
            let reported = field(input, "reported");
            if !super::classification::authoritative(
                flag(input, "authoritative"),
                reported.get("inputTokens").is_some(),
                reported.get("outputTokens").is_some(),
            ) {
                return Ok(Value::Null);
            }
            Ok(Value::Object(project(reported, KEYS)))
        }
        _ => Err(Fault::new("TypeError", "Unknown run usage operation")),
    }
}

fn aggregate(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let facts = host("coverage", Value::Null)?;
    let coverage = coverage_rows(&facts);
    let mut columns = Columns {
        host,
        invalid: flag(input, "invalidEvidence"),
    };
    let summary = summary::summarize(&mut columns, rows(&facts).is_empty())?;
    let diagnostics = summary.warnings.into_iter().map(overflow).collect::<Vec<_>>();
    let mut usage =
        json!({"reported":fields(summary.reported),"coverage":coverage,"authoritative":summary.authoritative});
    if let Some(usage) = usage.as_object_mut() {
        usage.extend(summary.estimated.map(|value| ("estimated".into(), fields(value))));
        usage.extend(summary.budget.map(|value| ("budgetTokens".into(), json!(value))));
    }
    Ok(json!({"usage":usage,"diagnostics":diagnostics}))
}

fn project<'a>(input: &Value, keys: impl IntoIterator<Item = &'a str>) -> Map<String, Value> {
    keys.into_iter()
        .filter_map(|key| input.get(key).map(|value| (key.to_owned(), value.clone())))
        .collect()
}

fn fields(counters: UsageCounters) -> Value {
    Value::Object(
        KEYS.into_iter()
            .zip(counters.values())
            .filter_map(|(key, value)| Some((key.to_owned(), json!(value?))))
            .collect(),
    )
}
struct Columns<'a, 'b> {
    host: &'a mut Effect<'b>,
    invalid: bool,
}
impl summary::Evidence for Columns<'_, '_> {
    type Error = Fault;
    fn totals(&mut self, estimates: bool) -> Result<Option<super::UsageCounterTotal>, Fault> {
        let values = (self.host)(if estimates { "estimated" } else { "reported" }, Value::Null)?;
        if estimates && rows(&values).is_empty() {
            return Ok(None);
        }
        sum_usage_counters(rows(&values).iter().map(read_counters))
            .map(Some)
            .map_err(|_| Fault::new("TypeError", super::classification::INVALID))
    }
    fn charges(&mut self, cost: &mut summary::Charges) -> Result<(), Fault> {
        let reports = (self.host)("budget", Value::Null)?;
        for report in rows(&reports) {
            cost.record(
                budget_total(report),
                rows(field(report, "attempts")).iter().map(attempt_cost),
            );
        }
        Ok(())
    }
    fn exact(&mut self) -> Result<bool, Fault> {
        Ok((self.host)("authoritative", Value::Null)?.as_bool() == Some(true) && !self.invalid)
    }
}

pub(crate) fn read_counters(row: &Value) -> UsageCounters {
    let [a, b, c, d, e, f] = KEYS.map(|key| row.get(key).map(|v| v.as_f64().unwrap_or(f64::NAN)));
    UsageCounters {
        input_tokens: a,
        output_tokens: b,
        total_tokens: c,
        cache_read_tokens: d,
        cache_write_tokens: e,
        reasoning_tokens: f,
    }
}

pub(super) fn without_reported(counters: UsageCounters, reported: &Value) -> Map<String, Value> {
    KEYS.into_iter()
        .zip(counters.values())
        .filter_map(|(key, value)| {
            if reported.get(key).is_some() {
                return None;
            }
            Some((key.to_owned(), json!(value?)))
        })
        .collect()
}

/// Check earlier errors for evidence that prevents authoritative totals.
/// The second check runs only when the first code did not match.
pub fn invalidates<E>(mut matches: impl FnMut(&'static str) -> Result<bool, E>) -> Result<bool, E> {
    Ok(matches(OVERFLOW)? || matches("USAGE_INVALID")?)
}

/// Diagnostics on the run can invalidate a complete-looking series of model calls.
pub(crate) fn invalid_evidence<T, E>(
    errors: impl IntoIterator<Item = Result<T, E>>,
    mut matches: impl FnMut(&T, &'static str) -> Result<bool, E>,
) -> Result<bool, E> {
    for error in errors {
        let error = error?;
        if invalidates(|code| matches(&error, code))? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn warning(title: &str) -> (String, &'static str) {
    (format!("{title} saturated at Number.MAX_SAFE_INTEGER"), OVERFLOW)
}

/// Diagnostic for a single saturating counter addition. Returns None for exact sums.
pub fn aggregation_warning(saturated: bool) -> Option<(String, &'static str)> {
    saturated.then(|| warning("usage aggregation"))
}

pub(crate) fn overflow(title: &str) -> Value {
    let (message, code) = warning(title);
    json!({"type":"AgentAccountingError","message":message,"code":code})
}

fn attempt_cost(attempt: &Value) -> (AttemptDispatch, Option<f64>) {
    let dispatch = match attempt.get("dispatchState").and_then(Value::as_str) {
        Some("not-sent") => AttemptDispatch::NotSent,
        Some("sent") => AttemptDispatch::Sent,
        _ => AttemptDispatch::Unknown,
    };
    let authoritative = attempt.get("coverage").and_then(Value::as_str) == Some("complete");
    (dispatch, total(attempt, authoritative))
}

fn budget_total(report: &Value) -> Option<f64> {
    total(report, flag(report, "authoritative"))
}

fn total(report: &Value, authoritative: bool) -> Option<f64> {
    budget::tokens(
        read_counters(field(report, "reported")),
        report.get("estimated").map(read_counters),
        authoritative,
        report.get("budgetTokens").and_then(Value::as_f64),
    )
}

fn coverage_rows(facts: &Value) -> Value {
    let [attempts, complete, partial, estimated, missing, not_applicable, billed] = usage_coverage_rollup(
        &rows(facts)
            .iter()
            .map(|value| value.as_f64().unwrap_or_default())
            .collect::<Vec<_>>(),
    );
    json!({
        "logicalCalls": rows(facts).len() / 3, "attempts": attempts, "complete": complete, "partial": partial,
        "estimated": estimated, "missing": missing, "notApplicable": not_applicable,
        "possiblyBilledAttemptsWithoutUsage": billed,
    })
}

fn rows(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn field<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}

fn flag(input: &Value, key: &str) -> bool {
    input.get(key).and_then(Value::as_bool) == Some(true)
}
