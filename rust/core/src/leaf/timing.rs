use super::retry::{number_fact, read_number};
use crate::{
    delivery::delivery_retry_delay,
    io::bridge::policy::{Effect, Fault},
};
use serde_json::{Value, json};

use super::constants::{
    DRAIN_BACKGROUND_ATTEMPTS, DRAIN_BACKOFF_MAX_MS as BACKOFF_MAX_MS, DRAIN_BACKOFF_MIN_MS as BACKOFF_MIN_MS,
    MAX_TIMER_MS,
};

/// How long a stream source gets to close when the caller states no limit.
const STREAM_TEARDOWN_MS: u32 = 30_000;

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "idleTimer" => idle(input, host),
        "idleEnabled" => Ok(json!(positive(read_number(input)))),
        "idleTeardown" => {
            if input.get(0) == Some(&Value::Bool(true)) {
                return Ok(json!(STREAM_TEARDOWN_MS));
            }
            let limit = read_number(input.get(1).unwrap_or(&Value::Null));
            if positive(limit) {
                return Ok(json!(limit));
            }
            Err(Fault::new(
                "RangeError",
                "teardownTimeoutMs must be a positive finite number",
            ))
        }
        "drainBackoff" => backoff(input, host),
        "drainRequest" => request(input, host),
        "drainStart" => start(host),
        "drainDone" => done(input, host),
        "drainWake" => wake(host),
        "drainEarliest" => earliest(host),
        "drainTentative" => Ok(json!(failure_count(input) < u64::from(DRAIN_BACKGROUND_ATTEMPTS) - 1)),
        "drainDown" => Ok(json!(failure_count(input) >= u64::from(DRAIN_BACKGROUND_ATTEMPTS))),
        _ => Err(Fault::new("TypeError", "Unknown Core timer operation")),
    }
}

fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    value.get(name).unwrap_or(&Value::Null)
}

fn flag(value: &Value, key: &str) -> bool {
    field(value, key) == &Value::Bool(true)
}

fn call(host: &mut Effect<'_>, name: &str) -> Result<Value, Fault> {
    host(name, Value::Null)
}

fn enabled(host: &mut Effect<'_>, name: &str) -> Result<bool, Fault> {
    Ok(call(host, name)? == Value::Bool(true))
}

fn positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

fn idle(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let timeout = read_number(field(input, "timeout"));
    let state = field(input, "state");
    let disposed = flag(state, "disposed");
    let armed_at = field(state, "armedAt");
    let armed = flag(state, "armed");
    let action = field(input, "action").as_str().unwrap_or_default();
    let result = match action {
        "arm" if !disposed => {
            let at = call(host, "clock")?;
            let delay = (!flag(input, "pending")).then(|| number_fact(timeout.clamp(0.0, f64::from(MAX_TIMER_MS))));
            json!({ "state": { "armed": true, "armedAt": at }, "delay": delay })
        }
        "stop" => json!({ "state": { "disposed": disposed } }),
        "dispose" => json!({ "state": { "disposed": true }, "clear": true }),
        "fire" if armed && !disposed => {
            let waited = read_number(&call(host, "clock")?) - read_number(armed_at);
            if waited < timeout {
                json!({ "state": state, "delay": number_fact((timeout - waited).clamp(0.0, f64::from(MAX_TIMER_MS))) })
            } else {
                json!({ "state": {}, "notify": true })
            }
        }
        _ => json!({ "state": state }),
    };
    Ok(result)
}

fn failure_count(input: &Value) -> u64 {
    input.as_u64().unwrap_or_default()
}

fn backoff(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let state = field(input, "state");
    let failures = failure_count(field(state, "failures"));
    let resume = field(state, "resumeAt").as_f64().unwrap_or_default();
    let action = field(input, "action").as_str().unwrap_or_default();
    Ok(match action {
        "fail" => {
            let failures = (failures + 1).min(17);
            let delay = delivery_retry_delay(u32::try_from(failures).unwrap_or(17), BACKOFF_MIN_MS, BACKOFF_MAX_MS);
            let now = read_number(&call(host, "clock")?);
            json!({ "failures": failures, "resumeAt": number_fact(now + f64::from(delay)) })
        }
        "succeed" => json!({ "failures": 0, "resumeAt": 0 }),
        "resumesAt" => json!((read_number(&call(host, "clock")?) < resume).then_some(resume)),
        _ => json!(read_number(&call(host, "clock")?) < resume),
    })
}

fn request(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let force = input == &Value::Bool(true);
    if enabled(host, "queued")? {
        if force {
            call(host, "upgrade")?;
        }
        return Ok(Value::Null);
    }
    if enabled(host, "stopped")? || !enabled(host, "canDrain")? {
        return Ok(Value::Null);
    }
    if enabled(host, "paused")? || host("hasBacklog", json!(force))? != Value::Bool(true) {
        call(host, "wake")?;
    } else {
        host("enqueue", json!(force))?;
    }
    Ok(Value::Null)
}

fn start(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let force = call(host, "dequeue")?;
    if !enabled(host, "canDrain")? {
        return Ok(Value::Null);
    }
    let targets = enabled(host, "targets")?;
    Ok(json!(targets.then_some(json!({ "force": force }))))
}

fn done(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let outcome = field(input, "outcome");
    let dispatch_again = if flag(input, "yielded") && !outcome.is_null() {
        true
    } else if flag(outcome, "complete") || (flag(outcome, "progressed") && !flag(outcome, "paced")) {
        call(host, "succeed")?;
        true
    } else if flag(outcome, "paced") {
        true
    } else {
        if !enabled(host, "paused")? {
            call(host, "fail")?;
        }
        false
    };
    if dispatch_again {
        host("request", field(input, "force").clone())?;
    } else {
        call(host, "wake")?;
    }
    Ok(Value::Null)
}

fn wake(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if enabled(host, "pending")? || enabled(host, "stopped")? {
        return Ok(Value::Null);
    }
    let own = call(host, "resumesAt")?;
    let exporter = call(host, "exporterResumeAt")?;
    let at = match (own.as_f64(), exporter.as_f64()) {
        (Some(a), Some(b)) => a.min(b),
        (None, None) => return Ok(Value::Null),
        (Some(a), None) | (None, Some(a)) => a,
    };
    let delay = (at - read_number(&call(host, "clock")?)).ceil() + 1.0;
    host(
        "schedule",
        number_fact(delay.clamp(1.0, f64::from(BACKOFF_MAX_MS) + 1.0)),
    )?;
    Ok(Value::Null)
}

fn earliest(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut earliest = None;
    while enabled(host, "next")? {
        if let Some(at) = call(host, "resumesAt")?
            .as_f64()
            .filter(|at| earliest.is_none_or(|early| *at < early))
            && enabled(host, "hasWork")?
        {
            earliest = Some(at);
        }
    }
    Ok(json!(earliest))
}
