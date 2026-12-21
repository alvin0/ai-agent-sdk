use super::{board::field, validation::validate};
use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) fn parse(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let kind = field(input, "kind").as_str().unwrap_or_default();
    let (allowed, error) = match kind {
        "message" => (&["target", "message"][..], "A2A tool arguments contain unknown fields"),
        "wait" => (
            &["targets", "timeoutMs"][..],
            "wait_agents arguments contain unknown fields",
        ),
        _ => (&[][..], ""),
    };
    let keys = host("keys", Value::Null)?;
    let unknown = keys
        .as_array()
        .into_iter()
        .flatten()
        .any(|key| key.as_str().is_none_or(|key| !allowed.contains(&key)));
    if unknown {
        let label = field(input, "label").as_str().unwrap_or_default();
        let message = if kind == "empty" {
            format!("{label} takes no arguments")
        } else {
            error.to_owned()
        };
        return Err(Fault::new("TypeError", message));
    }
    match kind {
        "message" => {
            let target = member(host("target", Value::Null)?)?;
            let message = non_empty(host("message", Value::Null)?)?;
            Ok(json!({ "target": target, "message": message }))
        }
        "wait" => waits(host),
        _ => Ok(Value::Null),
    }
}

fn waits(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let length = host("length", Value::Null)?
        .as_u64()
        .filter(|length| *length > 0)
        .ok_or_else(|| Fault::new("TypeError", "wait_agents targets must be a non-empty array"))?;
    let mut targets = Vec::new();
    for index in 0..length {
        targets.push(member(host("name", json!(index))?)?);
    }
    let unique = targets.iter().filter_map(Value::as_str).collect::<HashSet<_>>();
    if unique.len() != targets.len() {
        return Err(Fault::new("TypeError", "wait_agents targets must be unique"));
    }
    if host("timeout", Value::Null)? != true {
        return Err(Fault::new("TypeError", "wait_agents timeoutMs must be a number"));
    }
    Ok(json!(targets))
}

fn member(value: Value) -> Result<Value, Fault> {
    validate(&json!({ "kind": "name", "label": "A2A member name", "value": value }))
}

fn non_empty(value: Value) -> Result<Value, Fault> {
    validate(&json!({ "kind": "text", "label": "message", "value": value }))
}

pub(super) fn content(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let limit = input.as_f64().unwrap_or_default();
    if host("bytes", Value::Null)?.as_f64().is_some_and(|bytes| bytes > limit) {
        return Err(Fault::new(
            "TypeError",
            format!("A2A message exceeds the {limit}-byte limit"),
        ));
    }
    let text = host("text", Value::Null)?;
    if text.is_string() {
        let text = non_empty(text)?;
        return Ok(json!([{ "type": "text", "text": text }]));
    }
    if host("blocks", Value::Null)? != true {
        return Err(Fault::new("TypeError", "A2A message content must not be empty"));
    }
    Ok(Value::Null)
}

pub(super) fn message_schema(description: &Value) -> Value {
    json!({ "type": "object", "properties": {
      "target": { "type": "string", "description": "Exact agent name returned by list_agents." },
      "message": { "type": "string", "description": description },
    }, "required": ["target", "message"], "additionalProperties": false })
}
