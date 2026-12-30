pub mod copilot_conformance;
pub mod defaults;
pub mod embedding_case;
pub mod embedding_checks;
pub mod embedding_evidence;
pub mod runner;
mod scripting;
mod suite;

#[cfg(feature = "js-glue")]
pub(crate) use scripting::embedding_inputs;
pub use suite::{run_embedding, run_generation};

use crate::io::bridge::sync_policy::{Fault, Host};
use crate::observation::string;
use serde_json::{Value, json};

pub(crate) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    Ok(match operation {
        "testkit.check" => check(input),
        "testkit.report" => report(input),
        "testkit.assert" => {
            assert(
                input.get("condition") == Some(&Value::Bool(true)),
                string(input.get("message")),
            )?;
            Value::Null
        }
        "testkit.timeout" => {
            if !input.as_f64().is_some_and(|number| number.is_finite() && number > 0.0) {
                return Err(Fault::invalid("Conformance timeouts must be positive finite numbers"));
            }
            input.clone()
        }
        "testkit.snapshot" => {
            assert(
                (0..3).all(|index| input.get(index) == input.get(index + 3)),
                "provider lifecycle counters differ",
            )?;
            Value::Null
        }
        "testkit.stream" => {
            stream(input)?;
            Value::Null
        }
        "testkit.usage" => {
            usage(input)?;
            Value::Null
        }
        "testkit.private" => {
            let encoded = string(input.get("encoded"));
            let needle = string(input.get("needle"));
            assert(!encoded.contains(needle), string(input.get("message")))?;
            Value::Null
        }
        "testkit.effect" => return host("callback", Value::Null),
        _ => return scripting::dispatch(operation, input, host),
    })
}

fn assert(condition: bool, message: &str) -> Result<(), Fault> {
    if condition {
        Ok(())
    } else {
        Err(Fault::new("ConformanceAssertionError", message))
    }
}

fn check(input: &Value) -> Value {
    let id = string(input.get("id"));
    let status = if input.get("failed") == Some(&Value::Bool(true)) {
        "failed"
    } else {
        "passed"
    };
    let message = input
        .get("detail")
        .and_then(Value::as_str)
        .map_or_else(|| format!("{id} {status}"), |detail| format!("{id} {status}: {detail}"));
    json!({ "id": id, "status": status, "message": message })
}

fn report(input: &Value) -> Value {
    let mut counts = [0_usize; 2];
    for status in input.as_array().into_iter().flatten() {
        let [total, failed] = &mut counts;
        *total += 1;
        *failed += usize::from(status == "failed");
    }
    let [total, failed] = counts;
    json!({
        "schemaVersion": 1, "status": if failed == 0 { "passed" } else { "failed" },
        "passed": total - failed, "failed": failed
    })
}

fn events(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn stream(input: &Value) -> Result<(), Fault> {
    let events = events(input.get("events"));
    assert(
        input.get("status") == Some(&json!("success")),
        "success scenario did not succeed",
    )?;
    assert(
        input.get("resultStatus") == Some(&json!("resolved")),
        "success result rejected",
    )?;
    assert(!events.is_empty(), "success stream emitted no events")?;
    assert(
        events.iter().all(|event| event.get("runId") == input.get("runId")),
        "stream run correlation changed",
    )?;
    let sequence = |value: &Value| value.get("sequence").and_then(Value::as_f64);
    assert(
        events.iter().zip(events.iter().skip(1)).all(|(left, right)| {
            sequence(left)
                .zip(sequence(right))
                .is_some_and(|(left, right)| right > left)
        }),
        "stream sequence is not monotonic",
    )?;
    order(
        events
            .iter()
            .any(|event| event.get("type") == Some(&json!("assistant-delta"))),
        events.last().and_then(|event| event.get("type")) == Some(&json!("usage")),
    )
}

fn order(delta: bool, last_usage: bool) -> Result<(), Fault> {
    assert(delta, "success stream emitted no assistant delta")?;
    assert(last_usage, "success stream has no terminal usage event")
}

fn usage(input: &Value) -> Result<(), Fault> {
    let usage = input.get("usage").unwrap_or(&Value::Null);
    let exact = usage.get("authoritative");
    let coverage = |key: &str| {
        usage
            .get("coverage")
            .and_then(|value| value.get(key))
            .and_then(Value::as_f64)
            .is_some_and(|value| value >= 1.0)
    };
    let total = usage.get("reported").and_then(|value| value.get("totalTokens"));
    match string(input.get("kind")) {
        "complete" => {
            assert(exact == Some(&Value::Bool(true)), "complete usage is not authoritative")?;
            assert(coverage("complete"), "complete usage coverage is absent")?;
            assert(
                input.get("expected").is_none_or(|expected| Some(expected) == total),
                "total usage differs",
            )
        }
        "missing" => {
            assert(exact == Some(&Value::Bool(false)), "missing usage became authoritative")?;
            assert(coverage("missing"), "missing usage was not recorded")?;
            assert(total.is_none(), "missing usage became zero/exact total")
        }
        "malformed" => {
            assert(
                exact == Some(&Value::Bool(false)),
                "malformed usage became authoritative",
            )?;
            assert(
                events(input.get("errors"))
                    .iter()
                    .any(|error| error.get("code") == Some(&json!("USAGE_INVALID"))),
                "malformed usage defect is absent",
            )
        }
        _ => Err(Fault::invalid("unknown testkit usage assertion")),
    }
}
