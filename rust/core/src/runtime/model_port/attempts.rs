//! Only numbers survive a suspension here. The observer, live input, span and
//! completed report are held by the caller under their reservation number.
use super::{error, flag, ledger::Ledger, number, text, usage};
use crate::{
    accounting::validate_usage_counters,
    attempts::{AttemptCoverage, terminal_attempt_coverage},
    observation::constants::COUNTER_KEYS,
    runtime::policy::call_first_output_ms,
};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) fn transition(facts: &Value) -> Value {
    let mut ledger = facts
        .get("ledger")
        .and_then(|v| Ledger::deserialize(v).ok())
        .unwrap_or_default();
    let number = |key| number(facts, key);
    let id = number("id");
    let result = match text(facts, "op") {
        "reserve" => json!(ledger.sequence.reserve()),
        "admit" => {
            ledger.admit(id, number("time"));
            Value::Null
        }
        "first" => {
            ledger.output(number("time"));
            Value::Null
        }
        "begin" => ledger.begin_close(id).map_or(Value::Null, |entry| {
            let duration = (number("time") - entry.started).max(0.);
            json!({"duration":duration, "first":entry.first.map(|t|call_first_output_ms(entry.started,t,duration))})
        }),
        "finish" => {
            ledger.finish(id);
            Value::Null
        }
        "validate" => validate(facts),
        "pending" => json!({"durationMs":(number("time") - number("start")).max(0.),
            "status":"unknown","dispatchState":"unknown","coverage":"missing","reported":{}}),
        "abandon" => json!({"status": if text(facts,"status")=="aborted" {"aborted"} else {"unknown"},
            "dispatchState": if flag(facts,"sent") {"unknown"} else {"not-sent"}}),
        _ => Value::Null,
    };
    json!({"ledger":ledger,"awaitingFirstOutput":ledger.awaiting(),"target":ledger.usage_target(),"result":result})
}

fn failure(bad: f64, related: f64, flags: f64) -> Option<Value> {
    if usage::present(flags, 2.) {
        return Some(error(
            "UsageValidationError",
            "USAGE_COUNTER_OVERFLOW",
            "provider attempt usage counters overflowed safe integer validation",
        ));
    }
    if bad == 0. && related == 0. {
        return None;
    }
    let fields = usage::invalid(bad)
        .chain(usage::invalid(related))
        .collect::<Vec<_>>()
        .join(", ");
    Some(error(
        "UsageValidationError",
        "USAGE_INVALID",
        &format!("provider attempt usage contained invalid fields: {fields}"),
    ))
}

fn validate(facts: &Value) -> Value {
    let input = usage::counters(facts.get("reported"));
    let values = validate_usage_counters(&input, !flag(facts, "invalid"));
    let [a, b, c, d, e, f, bad, related, flags] = values;
    let reported: serde_json::Map<_, _> = COUNTER_KEYS
        .into_iter()
        .zip([a, b, c, d, e, f])
        .filter(|(_, v)| v.is_finite())
        .map(|(k, v)| (k.into(), Value::from(v)))
        .collect();
    let error = failure(bad, related, flags);
    let final_usage = !flag(facts, "provisional") && usage::present(flags, 1.);
    let coverage = match terminal_attempt_coverage(flag(facts, "notSent"), final_usage, !reported.is_empty()) {
        AttemptCoverage::Complete => "complete",
        AttemptCoverage::Missing => "missing",
        AttemptCoverage::Partial => "partial",
        AttemptCoverage::NotApplicable => "not-applicable",
    };
    let coverage = match text(facts, "previous") {
        "" => coverage,
        _ if flag(facts, "invalid") || error.is_some() => "partial",
        "missing" if !reported.is_empty() => "partial",
        previous => previous,
    };
    json!({"reported":reported,"coverage":coverage,"error":error,
        "needsFinal":!flag(facts,"notSent") && usage::present(flags,1.)})
}
