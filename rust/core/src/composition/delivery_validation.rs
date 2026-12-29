use std::collections::HashSet;

use serde_json::{Value, json};

use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};

pub(super) fn acknowledge(input: &Value) -> PolicyResult {
    let invalid = || policy_fault("TypeError", "Observation acknowledgment is invalid");
    let groups = input
        .as_array()
        .filter(|items| (1..=2).contains(&items.len()))
        .ok_or_else(invalid)?;
    for group in groups {
        let allowed = group.get("allowed").and_then(Value::as_array).ok_or_else(invalid)?;
        let accepted = group.get("accepted").and_then(Value::as_array).ok_or_else(invalid)?;
        let allowed: HashSet<_> = allowed.iter().filter_map(Value::as_str).collect();
        let mut seen = HashSet::new();
        if !accepted
            .iter()
            .all(|id| id.as_str().is_some_and(|id| allowed.contains(id) && seen.insert(id)))
        {
            return Err(invalid());
        }
    }
    Ok(Value::Null)
}

pub(super) fn stage(count: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    if host("open", Value::Null)? != true {
        return Ok(Value::Null);
    }
    if host("prepared", Value::Null)? != true {
        return Err(policy_fault("TypeError", "Observation delivery data is invalid"));
    }
    for index in 0..count.as_u64().unwrap_or_default() {
        if host("open", Value::Null)? != true {
            break;
        }
        host("invoke", json!(index))?;
    }
    Ok(Value::Null)
}

pub(super) fn stage_failure(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    if host("open", Value::Null)? == true {
        host(
            "publish",
            json!({
                "exporterIndex": input.get(0),
                "required": input.get(1),
                "code": "OBSERVABILITY_STAGE_FAILED",
                "stage": "stage",
                "message": "Observation staging failed",
            }),
        )?;
    }
    Ok(Value::Null)
}
