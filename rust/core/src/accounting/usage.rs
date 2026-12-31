use super::{
    UsageCounters,
    budget::{self, AttemptDispatch, Attempts},
    rollup::usage_coverage_rollup,
    sum_usage_counters,
};
use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Map, Value, json};

const KEYS: [&str; 6] = [
    "inputTokens",
    "outputTokens",
    "totalTokens",
    "cacheReadTokens",
    "cacheWriteTokens",
    "reasoningTokens",
];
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
            if !flag(input, "authoritative")
                || reported.get("inputTokens").is_none()
                || reported.get("outputTokens").is_none()
            {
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
    if rows(&facts).is_empty() {
        return Ok(json!({
            "usage": {
                "reported": {"inputTokens": 0, "outputTokens": 0, "totalTokens": 0},
                "coverage": coverage,
                "authoritative": true,
            },
            "diagnostics": [],
        }));
    }

    let mut diagnostics = Vec::new();
    let reported = sum(&host("reported", Value::Null)?, &mut diagnostics)?;
    let estimates = host("estimated", Value::Null)?;
    let estimated = if rows(&estimates).is_empty() {
        None
    } else {
        Some(sum(&estimates, &mut diagnostics)?)
    };
    let reports = host("budget", Value::Null)?;
    let budget = rollup(rows(&reports), &mut diagnostics);
    let good_reports = host("authoritative", Value::Null)?.as_bool() == Some(true);
    let authoritative = good_reports && diagnostics.is_empty() && !flag(input, "invalidEvidence");
    let mut usage = json!({ "reported": reported, "coverage": coverage, "authoritative": authoritative });
    if let Some(usage) = usage.as_object_mut() {
        usage.extend(estimated.map(|value| ("estimated".into(), value)));
        usage.extend(budget.map(|value| ("budgetTokens".into(), json!(value))));
    }
    Ok(json!({ "usage": usage, "diagnostics": diagnostics }))
}

fn project<'a>(input: &Value, keys: impl IntoIterator<Item = &'a str>) -> Map<String, Value> {
    keys.into_iter()
        .filter_map(|key| input.get(key).map(|value| (key.to_owned(), value.clone())))
        .collect()
}

fn sum(values: &Value, diagnostics: &mut Vec<Value>) -> Result<Value, Fault> {
    let counters = rows(values).iter().map(read_counters);
    let total = sum_usage_counters(counters)
        .map_err(|_| Fault::new("TypeError", "usage counters must be validated before aggregation"))?;
    if total.overflow {
        diagnostics.push(overflow("usage aggregation"));
    }
    Ok(Value::Object(
        KEYS.into_iter()
            .zip(total.counters.values())
            .filter_map(|(key, value)| Some((key.to_owned(), json!(value?))))
            .collect(),
    ))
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

fn overflow(title: &str) -> Value {
    json!({ "type": "AgentAccountingError", "message": format!("{title} saturated at Number.MAX_SAFE_INTEGER"),
        "code": OVERFLOW })
}

fn rollup(reports: &[Value], diagnostics: &mut Vec<Value>) -> Option<f64> {
    let mut running = None;
    for report in reports {
        let mut attempts = Attempts::default();
        for attempt in rows(field(report, "attempts")) {
            let dispatch = match attempt.get("dispatchState").and_then(Value::as_str) {
                Some("not-sent") => AttemptDispatch::NotSent,
                Some("sent") => AttemptDispatch::Sent,
                _ => AttemptDispatch::Unknown,
            };
            let authoritative = attempt.get("coverage").and_then(Value::as_str) == Some("complete");
            if attempts.include(dispatch, total(attempt, authoritative)) {
                diagnostics.push(overflow("attempt usage budget"));
            }
        }
        if budget::accumulate(&mut running, attempts.charge(budget_total(report))) {
            diagnostics.push(overflow("usage budget"));
        }
    }
    running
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
