use super::call;
use crate::io::{
    AbortSignal, Host,
    bridge::policy::{Effect, Fault},
};
use serde_json::{Map, Value, json};

const REPLACEMENTS: [&str; 3] = ["updatedArgs", "updatedPrompt", "updatedResult"];

fn decisions(event: &str) -> &'static [&'static str] {
    match event {
        "PreToolUse" => &["allow", "ask", "deny"],
        "PermissionRequest" => &["allow", "deny", "abort"],
        "PreModelSwitch" => &["allow", "deny"],
        "UserPromptSubmit" | "PostToolUse" | "PostToolBatch" | "Stop" | "PreCompact" | "SubagentStart"
        | "SubagentStop" | "TaskCreated" | "TaskCompleted" => &["block"],
        _ => &[],
    }
}

fn match_field(event: &str) -> Option<&'static str> {
    match event {
        "PreToolUse" | "PermissionRequest" | "PermissionDenied" | "PostToolUse" | "PostToolUseFailure" => {
            Some("toolName")
        }
        "SessionStart" => Some("source"),
        "SessionEnd" => Some("reason"),
        "PreCompact" | "PostCompact" => Some("trigger"),
        "SubagentStart" | "SubagentStop" => Some("agentType"),
        "StopFailure" => Some("error.code"),
        "InstructionsLoaded" => Some("loadReason"),
        "PreModelSwitch" | "PostModelSwitch" => Some("toModel"),
        "Notification" => Some("notificationType"),
        _ => None,
    }
}

fn event_fields(event: &str) -> &'static [&'static str] {
    match event {
        "SessionStart" | "PermissionDenied" | "PostToolUseFailure" | "PostToolBatch" | "PostCompact"
        | "SubagentStart" | "PostModelSwitch" => &["additionalContext"],
        "UserPromptSubmit" => &["updatedPrompt", "additionalContext"],
        "PreToolUse" => &["updatedArgs", "additionalContext"],
        "PermissionRequest" => &["updatedArgs"],
        "PostToolUse" => &["updatedResult", "additionalContext"],
        "PreCompact" => &["customInstructions"],
        _ => &[],
    }
}

fn event(input: &Value) -> &str {
    input.get("event").and_then(Value::as_str).unwrap_or_default()
}

fn truthy(input: Option<&Value>) -> bool {
    input.and_then(Value::as_bool).unwrap_or_default()
}

pub fn policy(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "hookMatchesTool" => {
            let count = host("count", Value::Null)?.as_u64().unwrap_or_default();
            for index in 0..count {
                if host("match", json!(index))? == Value::Bool(true) {
                    return Ok(Value::Bool(true));
                }
            }
            Ok(Value::Bool(false))
        }
        "hookMatch" => matches(input, host).map(Value::Bool),
        "hookValidate" => validate(input, host),
        "hookTimeout" => timeout(input),
        "hookFailure" => Ok(failure(
            decisions(event(input)),
            input.get("reason").and_then(Value::as_str).unwrap_or_default(),
            truthy(input.get("block")),
        )),
        _ => Err(Fault::new("TypeError", "Unknown hook policy")),
    }
}

fn matches(input: &Value, host: &mut Effect<'_>) -> Result<bool, Fault> {
    let Some(field) = match_field(event(input)) else {
        return Ok(true);
    };
    let matcher = input.get("matcher").unwrap_or(&Value::Null);
    if matcher.is_null() || matcher.as_str() == Some("*") {
        return Ok(true);
    }
    let value = host("subject", json!(field.split('.').collect::<Vec<_>>()))?;
    let Some(value) = value.as_str() else {
        return Ok(false);
    };
    if let Some(matcher) = matcher.as_str() {
        return Ok(matcher.split('|').any(|part| part == value));
    }
    Ok(truthy(Some(&host("regex", json!(value))?)))
}

fn validate(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let event = event(input);
    let decisions = decisions(event);
    match input.get("kind").and_then(Value::as_str) {
        Some("missing") => return Ok(json!([])),
        Some("object") => {}
        _ => return Err(Fault::new("TypeError", "invalid hook output")),
    }
    let mut keys = vec!["systemMessage"];
    if truthy(input.get("background")) {
        keys.push("additionalContext");
    } else {
        keys.extend(["continue", "stopReason"]);
        keys.extend_from_slice(event_fields(event));
        if !decisions.is_empty() {
            keys.extend(["decision", "reason"]);
        }
    }
    let fields = host("read", json!(keys))?;
    for key in [
        "stopReason",
        "systemMessage",
        "additionalContext",
        "reason",
        "updatedPrompt",
        "customInstructions",
    ] {
        if fields.get(key).is_some_and(|value| !value.is_string()) {
            return Err(Fault::new("TypeError", format!("invalid hook output: {key}")));
        }
    }
    if fields.get("continue").is_some_and(|value| !value.is_boolean()) {
        return Err(Fault::new("TypeError", "invalid hook continue"));
    }
    if fields
        .get("decision")
        .is_some_and(|value| !decisions.contains(&value.as_str().unwrap_or_default()))
    {
        return Err(Fault::new("TypeError", "invalid hook decision"));
    }
    if fields.get("updatedResult").is_some() {
        host("cloneResult", Value::Null)?;
    }
    for key in REPLACEMENTS {
        host("serialize", json!(key))?;
    }
    Ok(json!(keys))
}

fn timeout(input: &Value) -> Result<Value, Fault> {
    let timeout = if truthy(input.get("default")) {
        Some(60_000.0)
    } else {
        input
            .get("timeout")
            .and_then(Value::as_f64)
            .and_then(|value| (value.fract() == 0.0 && (1.0..=2_147_483_647.0).contains(&value)).then_some(value))
    };
    timeout
        .map(|value| json!(value))
        .ok_or_else(|| Fault::new("RangeError", "invalid hook timeout"))
}

fn failure(decisions: &[&str], reason: &str, block: bool) -> Value {
    if block {
        for decision in ["deny", "block"] {
            if decisions.contains(&decision) {
                return json!({"decision": decision, "reason": reason});
            }
        }
    }
    json!({})
}

pub async fn run(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    let event = event(input);
    let decisions = decisions(event);
    let registrations = call(host, signal, "select", json!(event)).await?;
    let Some(registrations) = registrations.as_array() else {
        return Ok(json!({}));
    };
    if registrations.is_empty() {
        return Ok(json!({}));
    }
    if call(host, signal, "copyInput", json!(registrations.len()))
        .await
        .is_err()
    {
        let message = format!("hook input for {event} could not be copied");
        call(host, signal, "copyFailure", json!(message)).await?;
        return Ok(failure(decisions, &message, true));
    }
    let pending = registrations
        .iter()
        .enumerate()
        .map(|(position, registration)| async move {
            let index = registration.get("index").and_then(Value::as_u64).unwrap_or_default();
            let default = format!("{event}#{index}");
            let name = registration.get("name").and_then(Value::as_str).unwrap_or(&default);
            call(
                host,
                signal,
                "invoke",
                json!({"position": position, "index": index, "name": name}),
            )
            .await
        });
    let outputs = futures_util::future::try_join_all(pending).await?;
    let mut outputs = outputs.into_iter().filter(|value| !value.is_null()).collect::<Vec<_>>();
    finalize(host, signal, event, &mut outputs).await?;
    let mut merged = Map::new();
    for entry in outputs {
        let output = entry.get("output").unwrap_or(&Value::Null);
        call(host, signal, "publish", output.clone()).await?;
        if output.get("continue").and_then(Value::as_bool) == Some(false) {
            let default = format!("{event} hook stopped the run");
            let reason = output.get("stopReason").and_then(Value::as_str).unwrap_or(&default);
            call(host, signal, "stop", json!(reason)).await?;
        }
        merge(&mut merged, output, decisions);
    }
    Ok(Value::Object(merged))
}

async fn finalize(host: &impl Host, signal: &AbortSignal, event: &str, outputs: &mut [Value]) -> Result<(), Value> {
    let mut conflicts = vec![None; outputs.len()];
    for key in REPLACEMENTS {
        let writers = outputs
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                row.get("output")
                    .and_then(|output| output.get(key))
                    .map(|value| (index, value))
            })
            .collect::<Vec<_>>();
        let Some((_, first)) = writers.first() else {
            continue;
        };
        let mut conflict = false;
        for (_, other) in &writers {
            if !truthy(Some(&call(host, signal, "same", json!([key, first, other])).await?)) {
                conflict = true;
                break;
            }
        }
        if !conflict {
            continue;
        }
        for (index, _) in writers {
            if let Some(fault) = conflicts.get_mut(index) {
                *fault = Some(format!("conflicting hook outputs for {event}.{key}"));
            }
        }
    }
    for (entry, reason) in outputs.iter_mut().zip(conflicts) {
        let id = entry.get("id").cloned().unwrap_or_default();
        let completion = call(host, signal, "finalize", json!({"id": id, "reason": reason})).await?;
        if let Some(reason) = reason {
            let block = truthy(Some(&completion));
            if let Some(object) = entry.as_object_mut() {
                object.insert("output".into(), failure(decisions(event), &reason, block));
            }
        }
    }
    Ok(())
}

fn merge(target: &mut Map<String, Value>, output: &Value, decisions: &[&str]) {
    let priority = |value: Option<&Value>| {
        let decision = value.and_then(Value::as_str)?;
        decisions.iter().position(|candidate| *candidate == decision)
    };
    if priority(output.get("decision")) > priority(target.get("decision"))
        && let Some(decision) = output.get("decision")
    {
        target.insert("decision".into(), decision.clone());
        if let Some(reason) = output.get("reason") {
            target.insert("reason".into(), reason.clone());
        } else {
            target.remove("reason");
        }
    }
    for key in REPLACEMENTS {
        if let Some(value) = output.get(key) {
            target.insert(key.into(), value.clone());
        }
    }
    if let Some(instructions) = output.get("customInstructions").and_then(Value::as_str) {
        let previous = target
            .get("customInstructions")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let joined = [previous, instructions]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        target.insert("customInstructions".into(), json!(joined));
    }
}

pub async fn flush(host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
    let mut index = 0_u64;
    loop {
        match call(host, signal, "takeSettled", json!(index)).await?.as_str() {
            Some("waiting") => index += 1,
            Some("dropped") => {}
            Some("ready") => {
                call(host, signal, "record", Value::Null).await?;
                call(host, signal, "publish", Value::Null).await?;
            }
            _ => break,
        }
    }
    let context = call(host, signal, "takeContext", Value::Null).await?;
    let lines = context
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    Ok(if lines.is_empty() {
        Value::Null
    } else {
        json!(lines.join("\n\n"))
    })
}
