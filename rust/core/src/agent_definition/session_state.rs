use crate::{
    io::bridge::policy::{Effect, Fault},
    lifecycle::RuntimeLeaseState,
};
use serde_json::{Value, json};

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn policy(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "sessionLease" => lease(input),
        "sessionAdmit" => admit(input),
        "sessionReset" => reset(host),
        "sessionRelease" => release(host),
        _ => Err(Fault::new("TypeError", "Unknown session lifecycle operation")),
    }
}

fn lease(input: &Value) -> Result<Value, Fault> {
    let mut state = match input.get("state").and_then(Value::as_str) {
        Some("sealed") => RuntimeLeaseState::Sealed,
        Some("settled") => RuntimeLeaseState::Settled,
        _ => RuntimeLeaseState::Open,
    };
    let value = match input.get("method").and_then(Value::as_str) {
        Some("isOpen") => state.is_open(),
        Some("isSettled") => state.is_settled(),
        Some("seal") => state.seal(),
        Some("settle") => state.settle(),
        Some("completeIfOpen") => state.complete_if_open(),
        _ => return Err(Fault::new("TypeError", "Unknown session lease operation")),
    };
    let state = match state {
        RuntimeLeaseState::Open => "open",
        RuntimeLeaseState::Sealed => "sealed",
        RuntimeLeaseState::Settled => "settled",
    };
    Ok(json!({"state": state, "value": value}))
}

fn admit(input: &Value) -> Result<Value, Fault> {
    let active = input.get("active").and_then(Value::as_bool).unwrap_or_default();
    if !active {
        return Ok(Value::Null);
    }
    let operation = input.get("name").and_then(Value::as_str).unwrap_or_default();
    let id = input.get("id").and_then(Value::as_str).unwrap_or_default();
    let message = match operation {
        "run" => format!("agent session '{id}' is already running"),
        _ => format!("cannot {operation} an agent session while a run is active"),
    };
    Err(Fault::new("Error", message))
}

fn reset(host: &mut Effect<'_>) -> Result<Value, Fault> {
    admit(&json!({"name": "reset", "active": host("active", Value::Null)?}))?;
    host("assertOpen", Value::Null)?;
    if host("hasRegistry", Value::Null)? == Value::Bool(true) {
        host("end", Value::Null)?;
    }
    for step in [
        "conversation",
        "history",
        "imageRetention",
        "memory",
        "input",
        "skills",
        "compactor",
    ] {
        host(step, Value::Null)?;
    }
    Ok(Value::Null)
}

fn release(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let drain = host("drain", Value::Null);
    for step in [
        "unbind",
        "round",
        "scope",
        "active",
        "skillLogger",
        "compactionAccounting",
        "idle",
    ] {
        host(step, Value::Null)?;
    }
    drain
}
