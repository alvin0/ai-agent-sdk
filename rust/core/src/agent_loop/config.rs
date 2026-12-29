use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

const FIELDS: [&str; 18] = [
    "maxTotalTokens",
    "finalReportReserveTokens",
    "maxTurnDurationMs",
    "finalizeSteps",
    "maxSteps",
    "maxToolCalls",
    "maxConsecutiveToolErrors",
    "repeatToolLimit",
    "toolCycleLimit",
    "maxToolDurationMs",
    "consecutiveToolErrorWarningAt",
    "repeatToolWarningAt",
    "toolCycleWarningAt",
    "maxToolCycleLength",
    "maxParallel",
    "maxToolResultBytes",
    "maxToolResultTokens",
    "toolTeardownTimeoutMs",
];
const UNLIMITED: [&str; 5] = [
    "maxToolCalls",
    "maxConsecutiveToolErrors",
    "repeatToolLimit",
    "toolCycleLimit",
    "maxToolDurationMs",
];

fn defaults() -> Value {
    json!({
        "maxSteps": "auto", "maxToolCalls": "auto", "toolBudgetRemindAt": [32, 16, 6],
        "onExhausted": "force-final-answer", "maxConsecutiveToolErrors": "auto",
        "consecutiveToolErrorWarningAt": 4, "repeatToolWarningAt": 3, "repeatToolLimit": "auto",
        "toolCycleWarningAt": 2, "toolCycleLimit": "auto", "maxToolCycleLength": 4,
        "maxTotalTokens": "auto", "finalReportReserveTokens": 0, "finalizeSteps": 0,
        "maxTurnDurationMs": "auto", "maxParallel": 8, "maxToolResultBytes": crate::tool::result::RESULT_BYTES,
        "maxToolResultTokens": 10_000, "toolResultOverflow": "auto", "maxToolDurationMs": "auto",
        "toolTeardownTimeoutMs": 30_000
    })
}

pub(super) fn positive(value: f64) -> bool {
    value >= 1.0 && crate::accounting::is_safe_integer(value)
}

pub(crate) fn check(value: f64, name: &str, rule: &str) -> Result<(), Fault> {
    if matches!(rule, "integer" | "hook") && !positive(value) {
        return Err(Fault::new(
            "RangeError",
            format!("{name} must be a positive safe integer"),
        ));
    }
    if !value.is_finite() || value <= 0.0 {
        return Err(Fault::new(
            "RangeError",
            format!("{name} must be a positive finite number"),
        ));
    }
    if matches!(rule, "timer" | "hook") && value > 2_147_483_647.0 {
        return Err(Fault::new("RangeError", format!("{name} must not exceed 2147483647ms")));
    }
    Ok(())
}

fn error(code: u32) -> String {
    match code {
        1 => "maxTotalTokens must be a positive safe integer or 'auto'".into(),
        2 => "finalReportReserveTokens must be a non-negative safe integer below maxTotalTokens".into(),
        3 => "maxTurnDurationMs must be a positive safe integer or 'auto'".into(),
        4 => "finalizeSteps must be a safe integer from 0 to 8".into(),
        19 => "toolResultOverflow must be 'auto', 'truncate', or 'spill'".into(),
        20 => "onExhausted must be 'force-final-answer', 'stop', or 'continue'".into(),
        21 => "maxToolDurationMs must not exceed 2147483647ms".into(),
        22 => "repeatToolLimit must be >= repeatToolWarningAt".into(),
        23 => "toolCycleLimit must be >= toolCycleWarningAt".into(),
        _ => {
            let key = usize::try_from(code.saturating_sub(1))
                .ok()
                .and_then(|index| FIELDS.get(index))
                .copied()
                .unwrap_or_default();
            let auto = if code <= 10 { " or 'auto'" } else { "" };
            format!("{key} must be a positive safe integer{auto}")
        }
    }
}

fn validate(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let facts = FIELDS.map(|key| {
        let value = input.get(key).unwrap_or(&Value::Null);
        if value == "auto" {
            f64::INFINITY
        } else {
            value.as_f64().unwrap_or(f64::NAN)
        }
    });
    let mode = |key| input.get(key).and_then(Value::as_str).unwrap_or_default();
    let code = crate::turn_config::validate_turn_bound_facts(&facts, mode("toolResultOverflow"), mode("onExhausted"));
    if code != 0 {
        return Err(Fault::new("RangeError", error(code)));
    }
    let valid = host("reminders", Value::Null)?;
    if valid != true {
        return Err(Fault::new(
            "RangeError",
            "toolBudgetRemindAt must contain only positive safe integers",
        ));
    }
    Ok(json!(
        UNLIMITED
            .into_iter()
            .filter(|key| input.get(key).is_some_and(|value| value == "auto"))
            .collect::<Vec<_>>()
    ))
}

/// Check the limits of a direct run. Its caller has looked at the reminders.
pub(crate) fn admit(given: serde_json::Map<String, Value>, reminders: bool) -> Result<(), Fault> {
    let mut limits = defaults();
    if let Some(fields) = limits.as_object_mut() {
        fields.extend(given);
    }
    validate(&limits, &mut |_, _| Ok(json!(reminders))).map(drop)
}

fn snapshot(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut config = Vec::new();
    for key in ["provider", "model"] {
        config.push(json!([key, host("config", json!([key, false]))?]));
    }
    for key in [
        "reasoningEffort",
        "temperature",
        "topP",
        "maxTokens",
        "contextWindow",
        "inputModalities",
        "stop",
    ] {
        if host("hasConfig", json!(key))? == true {
            config.push(json!([
                key,
                host("config", json!([key, matches!(key, "inputModalities" | "stop")]))?
            ]));
        }
    }
    host("spread", Value::Null)?;
    let mut options = Vec::new();
    for key in ["bounds", "nativeTools", "interceptors", "hooks", "trace"] {
        if host("hasOption", json!(key))? == true {
            options.push(json!([
                key,
                host("option", json!([key, matches!(key, "nativeTools" | "interceptors")]))?
            ]));
        }
    }
    Ok(json!({ "config": config, "options": options }))
}

pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "turnDefaults" => Ok(defaults()),
        "turnBounds" => validate(input, host),
        "turnSnapshot" => snapshot(host),
        "turnPositive" => {
            let mode = input.get("rule").and_then(Value::as_str).unwrap_or_default();
            let name = input.get("name").and_then(Value::as_str).unwrap_or_default();
            check(
                input.get("value").and_then(Value::as_f64).unwrap_or(f64::NAN),
                name,
                mode,
            )?;
            Ok(Value::Null)
        }
        _ => Err(Fault::new("TypeError", "Unknown turn configuration policy")),
    }
}
