//! Synchronous ledger transactions. Payloads and the observation port stay with the host.
use super::{lifecycle::RunLifecycle, policy::model_usage_plan};
use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

pub const EVENTS: [(&str, &str); 11] = [
    ("turn", "sdk.agent.turn"),
    ("model-call", "sdk.model.call"),
    ("provider-attempt", "sdk.provider.attempt"),
    ("tool", "sdk.tool.call"),
    ("compaction", "sdk.compaction"),
    ("hook", "sdk.hook.call"),
    ("user-input", "sdk.user.input.wait"),
    ("skill", "sdk.skill.operation"),
    ("memory", "sdk.memory.operation"),
    ("credential", "sdk.credential.operation"),
    ("integration", "sdk.integration.request"),
];

pub fn dispatch(op: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match op {
        "ledgerInit" => init(host),
        "ledgerStart" => start(input, host),
        "ledgerEnd" => end(input, host),
        "ledgerModel" => model(input, host),
        "ledgerAcceptModel" => accept(input, host),
        "ledgerCharge" => charge(input, host),
        "ledgerDefect" => defect(input.as_str().unwrap_or_default(), host),
        _ => Err(Fault::new("TypeError", "Unknown ledger transaction")),
    }
}

fn init(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let agent = host("agentId", Value::Null)?;
    if !agent
        .as_str()
        .is_some_and(|id| !crate::provider_http::policy::js_trim(id).is_empty())
    {
        return Err(Fault::new("TypeError", "run ledger agentId must be non-empty"));
    }
    let turns = host("maxTurns", Value::Null)?;
    if turns.as_str() != Some("auto") && !turns.as_f64().is_some_and(|n| n >= 1.0 && super::is_safe_integer(n)) {
        return Err(Fault::new(
            "RangeError",
            "run ledger maxTurns must be a positive safe integer or 'auto'",
        ));
    }
    let run_id = host("runId", Value::Null)?;
    if run_id.as_str() == Some("") {
        return Err(Fault::new("TypeError", "run ledger runId must be non-empty"));
    }
    Ok(run_id)
}

fn start(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    assert_open("operation start", host)?;
    let kind = input.as_str().unwrap_or_default();
    let Some((_, event)) = EVENTS.iter().find(|(key, _)| *key == kind) else {
        let display = host("kind", Value::Null)?;
        let display = display.as_str().unwrap_or_default();
        return Err(Fault::new(
            "TypeError",
            format!("unknown tracked operation kind '{display}'"),
        ));
    };
    let id = host("id", Value::Null)?;
    if host("has", Value::Null)? == true {
        defect(&format!("duplicate {kind} operation start '{}'", text(&id)), host)?;
        return Ok(id);
    }
    if kind == "tool" {
        let limit = host("reserveTool", Value::Null)?;
        if let Some(limit) = limit.as_f64() {
            host("limit", json!(format!("run exceeded {limit} tool calls")))?;
        }
    }
    host("open", json!(event))?;
    host("commit", Value::Null)?;
    host("capture", json!(event))?;
    Ok(id)
}

fn end(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let (id, status) = (field(input, "id"), field(input, "status"));
    let operation = host("operation", id.clone())?;
    if operation.is_null() {
        return defect(&format!("orphan operation terminal '{}'", text(id)), host);
    }
    if operation.get("ended").and_then(Value::as_bool) == Some(true) {
        defect(&format!("duplicate operation terminal '{}'", text(id)), host)?;
        return host("mark", json!("unknown"));
    }
    if !status.as_str().is_some_and(RunLifecycle::valid_status) {
        let display = host("status", Value::Null)?;
        return Err(Fault::new(
            "TypeError",
            format!("invalid operation status '{}'", text(&display)),
        ));
    }
    let duration = host("clock", Value::Null)?;
    let duration = duration.as_f64().map(|value| value.max(0.0));
    host("mark", status.clone())?;
    host("span", status.clone())?;
    let kind = text(field(&operation, "kind"));
    let event = EVENTS.iter().find(|(key, _)| *key == kind).map(|(_, event)| event);
    host(
        "publish",
        json!({ "status": status, "durationMs": duration, "name": event }),
    )
}

fn model(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    assert_open("model-call usage", host)?;
    let id = host("id", Value::Null)?;
    if host("duplicate", Value::Null)? == true {
        defect(&format!("duplicate model-call terminal '{}'", text(&id)), host)?;
        host("stopDuplicate", Value::Null)?;
        return Ok(Value::Null);
    }
    for kind in ["model", "attempt"] {
        let counts = host(kind, Value::Null)?;
        let args = json!([kind, counts.get(0), counts.get(1), id]);
        let message = super::ledger::limit_message(&args);
        if !message.is_null() {
            host("limit", message)?;
        }
    }
    let index = host("reserve", Value::Null)?;
    let coverage = host("coverage", Value::Null)?;
    let action = model_usage_plan(
        text(field(input, "policy")),
        matches!(coverage.as_str(), Some("missing" | "partial")),
        field(input, "budget") == true,
    );
    Ok(json!([index, action as u8]))
}

fn accept(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if field(input, "closed") == true {
        return Ok(json!({ "usageRequired": true, "usageUnavailable": false }));
    }
    if field(input, "projected") == true {
        host("chargeProjection", Value::Null)?;
    }
    host("store", Value::Null)?;
    let required = field(input, "usageRequired") == true;
    let unavailable = !required
        && field(input, "action").as_u64() == Some(4)
        && field(input, "budget") == true
        && host("billed", Value::Null)?.as_f64().is_some_and(|value| value > 0.0);
    let result = json!({ "usageRequired": required, "usageUnavailable": unavailable });
    host("decision", json!([result, required || unavailable]))?;
    Ok(result)
}

fn charge(limit: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if host("charge", Value::Null)? == true {
        return Ok(Value::Null);
    }
    let limit = limit.as_f64().unwrap_or_default();
    host("limit", json!(format!("run ledger exceeded {limit} serialized bytes")))
}

fn defect(message: &str, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if host("strict", Value::Null)? == true {
        return host("throwDefect", json!(message));
    }
    host("reportDefect", json!(message))
}

fn assert_open(action: &str, host: &mut Effect<'_>) -> Result<(), Fault> {
    if host("closed", Value::Null)? == true {
        let message = format!("{action} occurred after run ledger closure");
        defect(&message, host)?;
        host("throwDefect", json!(message))?;
    }
    Ok(())
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}
