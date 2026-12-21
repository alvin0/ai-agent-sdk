use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

pub(super) fn disposal_failure(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let count = input.as_u64().unwrap_or_default();
    for index in 0..count {
        if host("rejected", json!(index))? == true {
            return Ok(json!(index));
        }
    }
    Ok(Value::Null)
}

pub(super) fn begin_worker(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if host("status", Value::Null)?.as_str() != Some("pending")
        || fact(host, "owns")?
        || fact(host, "closing")?
        || fact(host, "aborted")?
        || !fact(host, "registered")?
    {
        return Ok(Value::Null);
    }
    host("unhold", Value::Null)?;
    host("run", Value::Null)
}

pub(super) fn progress_report(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let expired = host("expired", Value::Null)?;
    if !expired.is_null() {
        return host("stop", expired);
    }
    if fact(host, "settled")? {
        return Ok(Value::Null);
    }
    let action = host("action", Value::Null)?;
    match action.as_u64() {
        Some(1) => host("stop", json!("stalled")),
        Some(2) => deliver_progress(host),
        _ => Ok(Value::Null),
    }
}

fn deliver_progress(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if !fact(host, "deliver")? {
        return Err(Fault::new("Error", "progress delivery failed"));
    }
    if fact(host, "current")? {
        host("record", Value::Null)?;
        if fact(host, "maxed")? {
            return host("stop", json!("max-reports"));
        }
    }
    Ok(Value::Null)
}

fn fact(host: &mut Effect<'_>, name: &str) -> Result<bool, Fault> {
    Ok(host(name, Value::Null)?.as_bool().unwrap_or_default())
}
