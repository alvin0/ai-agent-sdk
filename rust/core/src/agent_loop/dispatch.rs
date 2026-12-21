use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn number(input: &Value, key: &str) -> f64 {
    input.get(key).and_then(Value::as_f64).unwrap_or(f64::INFINITY)
}

fn flag(input: &Value, key: &str) -> bool {
    input.get(key) == Some(&Value::Bool(true))
}

fn values<'a>(input: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    input.get(key).and_then(Value::as_array).into_iter().flatten()
}

fn intern<'a>(values: impl IntoIterator<Item = Option<&'a str>>) -> Vec<u32> {
    let mut ids = HashMap::new();
    values
        .into_iter()
        .map(|value| {
            let next = u32::try_from(ids.len().saturating_add(1)).unwrap_or(u32::MAX);
            value.map_or(0, |value| *ids.entry(value).or_insert(next))
        })
        .collect()
}

pub fn prepare(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let remaining = (number(input, "maxCalls") - number(input, "toolCalls")).max(0.0);
    let (action, cycle, admission) = repetition(input);
    let repeated = admission.first() == Some(&1);
    let cycle_limit = cycle.is_some_and(|cycle| f64::from(cycle.repetitions) >= number(input, "cycleLimit"));
    let budget = host("tokens", Value::Null)?;
    let token_limit = budget
        .as_f64()
        .is_some_and(|tokens| tokens >= number(input, "maxTokens"));
    let finalizing = flag(input, "finalizing");
    let time_limit = !finalizing
        && host("time", Value::Null)?
            .as_f64()
            .is_some_and(|time| time >= number(input, "maxDuration"));
    let usage_required = flag(input, "usageRequired");
    let guard = cycle_limit || token_limit || usage_required || finalizing || time_limit;
    let decline = match (token_limit, input.get("finalizeReason").and_then(Value::as_str)) {
        (true, _) => "tokens",
        (false, Some(reason)) => reason,
        _ if time_limit => "time",
        _ if cycle_limit => "tool-call-cycle",
        _ if usage_required => "usage-required",
        _ => "tool-calls",
    };
    let (repeated_ids, budgeted) = budgeted_calls(input, &admission, host)?;
    let wall = text(input, "onExhausted") != "continue";
    let quota = if guard {
        Some(0.0)
    } else if wall {
        Some(remaining)
    } else {
        None
    };
    Ok(json!({
        "remaining": remaining,
        "repeatedLimitBeforeDispatch": repeated,
        "actionPattern": action,
        "projectedCycle": cycle.map(|cycle| json!({"period": cycle.period, "repetitions": cycle.repetitions})),
        "cycleLimitBeforeDispatch": cycle_limit,
        "budgetTokens": budget,
        "tokenLimitBeforeDispatch": token_limit,
        "guardDeclined": guard,
        "declineReason": decline,
        "budgetIsAWall": wall,
        "dispatchLimit": quota.unwrap_or_else(|| number(input, "callCount")),
        "admissionLimit": quota,
        "unboundedAdmission": quota.is_none(),
        "restrictFinalization": finalizing,
        "declineRepeated": !guard && repeated,
        "repeatedIds": repeated_ids,
        "budgetedCalls": budgeted,
        "recovery": repeated && !cycle_limit && !token_limit && !usage_required,
    }))
}

fn repetition(input: &Value) -> (String, Option<crate::repetition::ToolSuffixCycle>, Vec<u8>) {
    let keys: Vec<_> = values(input, "keys").filter_map(Value::as_str).collect();
    let prior = input.get("priorKey").and_then(Value::as_str);
    let counts = intern(std::iter::once(prior).chain(keys.iter().copied().map(Some)));
    let admission = crate::repetition::plan_tool_repeat_limit(
        &counts,
        input.get("priorCount").and_then(Value::as_f64).unwrap_or_default(),
        number(input, "repeatLimit"),
    );
    let action = keys.join("|");
    let cycle = crate::repetition::repeated_tool_suffix_cycle(
        &intern(
            values(input, "actions")
                .map(Value::as_str)
                .chain(std::iter::once(Some(action.as_str()))),
        ),
        number(input, "cycleLength"),
    );
    (action, cycle, admission)
}

fn budgeted_calls<'a>(
    input: &'a Value,
    admission: &[u8],
    host: &mut Effect<'_>,
) -> Result<(Vec<&'a str>, usize), Fault> {
    let ids: Vec<_> = values(input, "ids").filter_map(Value::as_str).collect();
    let repeated: HashSet<_> = ids
        .iter()
        .copied()
        .zip(admission.iter().skip(1))
        .filter_map(|(id, admitted)| (*admitted == 1).then_some(id))
        .collect();
    let mut budgeted = 0;
    for (index, id) in ids.iter().enumerate() {
        if !repeated.contains(id) && host("exempt", json!(index))? != true {
            budgeted += 1;
        }
    }
    Ok((ids.into_iter().filter(|id| repeated.contains(id)).collect(), budgeted))
}

fn warning(count: u64, interval: f64) -> bool {
    interval.is_finite() && u32::try_from(count).is_ok_and(|count| f64::from(count) % interval == 0.0)
}

pub fn progress(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut errors = input.get("errors").and_then(Value::as_u64).unwrap_or_default();
    let mut previous = input.get("previous").cloned().unwrap_or(Value::Null);
    let mut repeated = flag(input, "repeated");
    for (index, call) in values(input, "calls").enumerate() {
        let failed = host("failed", json!(index))?;
        if failed.is_null() {
            continue;
        }
        errors = if failed == true { errors.saturating_add(1) } else { 0 };
        host("errors", json!(errors))?;
        if errors > 0 && warning(errors, number(input, "errorWarning")) {
            host(
                "warn",
                json!({
                    "producer": "tool-loop-error-guard",
                    "text": format!(
                        concat!("The last {} tool calls failed. Read the errors, change the approach or the ",
                            "arguments, and do not retry the same failing call unchanged."),
                        errors,
                    ),
                }),
            )?;
        }
        let key = text(call, "key");
        let count = if previous.get("key").and_then(Value::as_str) == Some(key) {
            previous
                .get("count")
                .and_then(Value::as_u64)
                .unwrap_or_default()
                .saturating_add(1)
        } else {
            1
        };
        let eligible = |host: &mut Effect<'_>| host("eligible", json!(index)).map(|value| value == true);
        let succeeded = eligible(host)?;
        previous = json!({"key": key, "count": count, "callId": text(call, "id"), "succeeded": succeeded});
        host("previous", previous.clone())?;
        if warning(count, number(input, "repeatWarning")) {
            let tool = text(call, "tool");
            host(
                "warn",
                json!({
                    "producer": "tool-loop-repeat-guard",
                    "text": format!("You have called {tool} with the same arguments {count} consecutive times. {}",
                        "Reassess before repeating it."),
                }),
            )?;
        }
        repeated |= u32::try_from(count).is_ok_and(|count| f64::from(count) >= number(input, "repeatLimit"));
        host("repeated", json!(repeated))?;
        if eligible(host)? {
            host("remember", json!(index))?;
        }
    }
    Ok(Value::Null)
}
