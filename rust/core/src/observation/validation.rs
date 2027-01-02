use super::{MAX_SAFE_INTEGER, string};
use crate::io::bridge::sync_policy::Fault;
use serde_json::{Value, json};

pub(crate) const OPTIONAL_CORRELATION: [&str; 7] = [
    "conversationId",
    "turnId",
    "modelCallId",
    "attemptId",
    "toolCallId",
    "providerRequestId",
    "sessionId",
];

pub fn valid_id(value: &Value, width: usize) -> bool {
    value.as_str().is_some_and(|id| {
        id.len() == width && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) && id.bytes().any(|b| b != b'0')
    })
}

pub(super) fn invalid(field: &str) -> Fault {
    Fault::invalid(format!("observation {field} is invalid"))
}

pub(crate) fn validate_event(matches: bool) -> Result<(), Fault> {
    if !matches {
        return Err(Fault::invalid("observation receipt eventId mismatch"));
    }
    Ok(())
}

pub(crate) fn validate_claim(
    accepted: bool,
    durable: bool,
    no_boundary: bool,
    reason: Option<&str>,
) -> Result<(), Fault> {
    if reason.is_some_and(|reason| {
        !matches!(
            reason,
            "capacity" | "closed" | "processor-failed" | "exporter-unavailable"
        )
    }) {
        return Err(invalid("receipt reason"));
    }
    if no_boundary == durable {
        return Err(Fault::invalid(
            "observation receipt durable flag contradicts its boundary",
        ));
    }
    if !accepted && durable {
        return Err(Fault::invalid(
            "a rejected or disabled observation receipt cannot claim durability",
        ));
    }
    Ok(())
}

pub(super) fn receipt(input: &Value) -> Result<Value, Fault> {
    let receipt = input
        .get("receipt")
        .filter(|value| value.is_object())
        .ok_or_else(|| Fault::invalid("observation receipt must be an object"))?;
    let event_id = input.get("eventId");
    validate_event(event_id == receipt.get("eventId"))?;
    let status = string(receipt.get("status"));
    if !matches!(status, "accepted" | "rejected" | "disabled") {
        return Err(invalid("receipt status"));
    }
    let durable = receipt
        .get("durable")
        .and_then(Value::as_bool)
        .ok_or_else(|| invalid("receipt durable flag"))?;
    let boundary = string(receipt.get("boundary"));
    if !super::constants::EXPORTER_BOUNDARIES.contains(&boundary) {
        return Err(invalid("receipt boundary"));
    }
    validate_claim(
        status == "accepted",
        durable,
        boundary == "none",
        receipt.get("reason").map(|v| string(Some(v))),
    )?;
    let mut result = json!({ "eventId": event_id, "status": status, "durable": durable, "boundary": boundary });
    if let Some(reason) = receipt.get("reason")
        && let Some(fields) = result.as_object_mut()
    {
        fields.insert("reason".into(), reason.clone());
    }
    Ok(result)
}

pub(crate) fn discriminators(name: &Value, phase: &Value, priority: &Value) -> Result<(), Fault> {
    if !matches!(
        name.as_str(),
        Some(
            "sdk.agent.run"
                | "sdk.agent.turn"
                | "sdk.model.call"
                | "sdk.embedding.call"
                | "sdk.embedding.batch"
                | "sdk.provider.attempt"
                | "sdk.provider.retry.scheduled"
                | "sdk.tool.call"
                | "sdk.compaction"
                | "sdk.hook.call"
                | "sdk.user.input.wait"
                | "sdk.skill.operation"
                | "sdk.memory.operation"
                | "sdk.credential.operation"
                | "sdk.integration.request"
                | "sdk.observer.failure"
                | "sdk.exporter.state"
                | "sdk.log"
        )
    ) {
        return Err(invalid("name"));
    }
    if !matches!(phase.as_str(), Some("start" | "point" | "end")) {
        return Err(invalid("phase"));
    }
    if !matches!(priority.as_str(), Some("critical" | "normal" | "verbose")) {
        return Err(invalid("priority"));
    }
    Ok(())
}

pub(crate) fn clock(sequence: &Value, monotonic: &Value) -> Result<(), Fault> {
    if !sequence
        .as_u64()
        .is_some_and(|value| (1..=MAX_SAFE_INTEGER).contains(&value))
    {
        return Err(invalid("sequence"));
    }
    if !monotonic
        .as_f64()
        .is_some_and(|value| value.is_finite() && value >= 0.0)
    {
        return Err(invalid("monotonicMs"));
    }
    Ok(())
}

pub(super) fn traceparent_matches(input: &Value) -> bool {
    let parent = string(input.get(0));
    let trace = string(input.get(1));
    let span = string(input.get(2));
    parent
        .strip_prefix("00-")
        .and_then(|rest| rest.strip_prefix(trace))
        .and_then(|rest| rest.strip_prefix('-'))
        .and_then(|rest| rest.strip_prefix(span))
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|flags| flags.len() == 2 && flags.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
}
