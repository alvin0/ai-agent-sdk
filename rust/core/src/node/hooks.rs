/// Typed process and HTTP response contracts.
pub mod native;
pub(crate) const COMMAND_ABORTED: &str = "Command hook aborted";
pub(crate) const COMMAND_FAILED: &str = "Command hook failed";
pub(crate) const HTTP_ABORTED: &str = "HTTP hook aborted";
pub(crate) const HTTP_FAILED: &str = "HTTP hook failed";

/// A handler's own error keeps its identity. Hide all other transport details from callers.
pub(crate) fn http_failure(handler: bool) -> Option<&'static str> {
    (!handler).then_some(HTTP_FAILED)
}

fn http_timeout(millis: u64) -> String {
    format!("HTTP hook timed out after {millis} ms")
}

/// Applied after expanding all user headers, overriding an explicit media type.
pub(crate) const HTTP_MEDIA_TYPE: (&str, &str) = ("content-type", "application/json");
pub mod command;
mod settings;
mod transport;
pub use transport::http;

use super::{field, put};
use crate::io::{
    Value,
    bridge::{PolicyEffect, PolicyResult, policy_fault},
};
use serde_json::{Map, json};

fn trim(value: &str) -> &str {
    value.trim_matches(is_space)
}

fn is_space(c: char) -> bool {
    u16::try_from(u32::from(c)).is_ok_and(crate::js_text::is_js_whitespace)
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    field(value, key).as_str().unwrap_or_default()
}

fn wire_name(key: &str) -> String {
    let special = match key {
        "conversationId" => "session_id",
        "args" => "tool_input",
        "toolCallId" => "tool_use_id",
        "parentCallId" => "parent_tool_use_id",
        "result" => "tool_response",
        "subject" => "task_subject",
        "description" => "task_description",
        "calls" => "tool_calls",
        _ => "",
    };
    if !special.is_empty() {
        return special.to_owned();
    }
    let mut output = String::new();
    for letter in key.chars() {
        if letter.is_ascii_uppercase() {
            output.push('_');
        }
        output.push(letter.to_ascii_lowercase());
    }
    output
}

fn wire_fields(fields: &Value) -> Map<String, Value> {
    fields
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| (wire_name(key), value.clone()))
        .collect()
}

fn wire(input: &Value) -> Value {
    let fields = field(input, "fields");
    let mut output = wire_fields(fields);
    if let Some(calls) = field(fields, "calls").as_array() {
        let calls = calls.iter().map(wire_fields).map(Value::Object).collect();
        output.insert("tool_calls".into(), Value::Array(calls));
    }
    if let Some(summary) = fields.get("summary") {
        output.insert("compact_summary".into(), summary.clone());
    }
    if field(fields, "hookEventName") == "PreCompact" {
        output.insert("custom_instructions".into(), Value::Null);
    }
    output.insert("cwd".into(), field(input, "cwd").clone());
    Value::Object(output)
}

fn plain_context(event: &str) -> bool {
    matches!(event, "SessionStart" | "UserPromptSubmit" | "PostModelSwitch")
}

fn context(event: &str) -> bool {
    plain_context(event)
        || matches!(
            event,
            "PreToolUse"
                | "PermissionDenied"
                | "PostToolUse"
                | "PostToolUseFailure"
                | "PostToolBatch"
                | "PostCompact"
                | "SubagentStart"
        )
}

fn deny(event: &str) -> bool {
    matches!(event, "PreToolUse" | "PermissionRequest" | "PreModelSwitch")
}

fn block(event: &str) -> Option<&'static str> {
    if deny(event) {
        return Some("deny");
    }
    matches!(
        event,
        "UserPromptSubmit"
            | "PostToolUse"
            | "PostToolBatch"
            | "Stop"
            | "PreCompact"
            | "SubagentStart"
            | "SubagentStop"
            | "TaskCreated"
            | "TaskCompleted"
    )
    .then_some("block")
}

fn plain(event: &str, text: &str) -> Value {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text).trim_end_matches(is_space);
    if trim(text).is_empty() {
        return Value::Null;
    }
    if event == "PreCompact" {
        return json!({ "customInstructions": text });
    }
    if plain_context(event) {
        json!({ "additionalContext": text })
    } else {
        Value::Null
    }
}

fn exit(event: &str, reason: &str) -> Value {
    if let Some(decision) = block(event) {
        return json!({ "decision": decision, "reason": reason });
    }
    if reason.is_empty() {
        Value::Null
    } else {
        json!({ "systemMessage": reason })
    }
}

fn report(report: &mut PolicyEffect<'_>, fields: &Value, known: &[&str], event: &str) -> Result<(), Value> {
    unknown(report, fields, known, (event, ""))
}

fn unknown(report: &mut PolicyEffect<'_>, fields: &Value, known: &[&str], context: (&str, &str)) -> Result<(), Value> {
    let (event, prefix) = context;
    for (key, _) in fields.as_object().into_iter().flatten() {
        if !known.contains(&key.as_str()) {
            report(
                "diagnostic",
                json!({ "event": event, "key": format!("{prefix}{key}"),
                "message": "Unknown hook output field" }),
            )?;
        }
    }
    Ok(())
}

fn copy(source: &Value, key: &str, output: &mut Value, destination: &str) {
    if let Some(value) = source.get(key).filter(|value| value.is_string()) {
        put(output, destination, value.clone());
    }
}

fn assign(source: &Value, key: &str, output: &mut Value, destination: &str) {
    if let Some(value) = source.get(key) {
        put(output, destination, value.clone());
    }
}

fn legacy(event: &str, input: &Value, output: &mut Value) {
    let value = text(input, "decision");
    let decision = match value {
        "block" => block(event),
        "approve" if event == "PreToolUse" => Some("allow"),
        "ask" if event == "PreToolUse" => Some(value),
        "abort" if event == "PermissionRequest" => Some(value),
        "allow" | "deny" if deny(event) => Some(value),
        _ => None,
    };
    if let Some(decision) = decision {
        put(output, "decision", json!(decision));
        if value == "block" && output.get("reason").is_none() {
            put(output, "reason", json!(""));
        }
    }
}

fn pre_tool(specific: &Value, output: &mut Value) {
    let decision = text(specific, "permissionDecision");
    let previous = text(output, "decision");
    if (previous == "deny" && decision != "deny") || (previous == "ask" && decision == "allow") {
        return;
    }
    if matches!(decision, "allow" | "deny" | "ask") {
        put(output, "decision", json!(decision));
    }
    copy(specific, "permissionDecisionReason", output, "reason");
    assign(specific, "updatedInput", output, "updatedArgs");
}

fn pre_model(specific: &Value, output: &mut Value) {
    let decision = text(specific, "permissionDecision");
    let decision = if decision == "ask" { "deny" } else { decision };
    if !matches!(decision, "allow" | "deny") || (text(output, "decision") == "deny" && decision == "allow") {
        return;
    }
    put(output, "decision", json!(decision));
    copy(specific, "permissionDecisionReason", output, "reason");
}

fn permission(value: &Value, output: &mut Value, effect: &mut PolicyEffect<'_>) -> Result<(), Value> {
    if !value.is_object() {
        return Ok(());
    }
    unknown(
        effect,
        value,
        &["behavior", "updatedInput", "message"],
        ("PermissionRequest", "hookSpecificOutput.decision."),
    )?;
    let priorities = ["allow", "deny", "abort"];
    let decision = text(value, "behavior");
    let priority = priorities.iter().position(|item| *item == decision);
    let previous = priorities.iter().position(|item| *item == text(output, "decision"));
    if priority.is_none() || priority < previous {
        return Ok(());
    }
    put(output, "decision", json!(decision));
    copy(value, "message", output, "reason");
    if decision == "allow" {
        assign(value, "updatedInput", output, "updatedArgs");
    }
    Ok(())
}

fn text_blocks(value: &Value) -> Value {
    if let Some(blocks) = value.as_array().filter(|blocks| {
        blocks
            .iter()
            .all(|block| field(block, "type") == "text" && field(block, "text").is_string())
    }) {
        return Value::Array(
            blocks
                .iter()
                .map(|block| json!({ "type": "text", "text": field(block, "text") }))
                .collect(),
        );
    }
    json!([{ "type": "text", "text": value.as_str().map_or_else(|| value.to_string(), str::to_owned) }])
}

fn map_specific(event: &str, specific: &Value, output: &mut Value, effect: &mut PolicyEffect<'_>) -> Result<(), Value> {
    let fields: &[&str] = match event {
        "UserPromptSubmit" => &["updatedPrompt"],
        "PreToolUse" => &["permissionDecision", "permissionDecisionReason", "updatedInput"],
        "PermissionRequest" => &["decision"],
        "PostToolUse" => &["updatedToolOutput"],
        "PreCompact" => &["customInstructions"],
        "PreModelSwitch" => &["permissionDecision", "permissionDecisionReason"],
        _ => &[],
    };
    let mut known = vec!["hookEventName"];
    known.extend(fields);
    if context(event) {
        known.push("additionalContext");
    }
    unknown(effect, specific, &known, (event, "hookSpecificOutput."))?;
    if context(event) {
        copy(specific, "additionalContext", output, "additionalContext");
    }
    match event {
        "UserPromptSubmit" => copy(specific, "updatedPrompt", output, "updatedPrompt"),
        "PreCompact" => copy(specific, "customInstructions", output, "customInstructions"),
        "PreToolUse" => pre_tool(specific, output),
        "PreModelSwitch" => pre_model(specific, output),
        "PermissionRequest" => permission(field(specific, "decision"), output, effect)?,
        "PostToolUse" => {
            if let Some(value) = specific.get("updatedToolOutput") {
                put(output, "updatedResult", text_blocks(value));
            }
        }
        _ => {}
    }
    Ok(())
}

fn map(event: &str, input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    report(
        effect,
        input,
        &[
            "continue",
            "stopReason",
            "suppressOutput",
            "systemMessage",
            "decision",
            "reason",
            "hookSpecificOutput",
        ],
        event,
    )?;
    let mut output = json!({});
    if field(input, "continue").is_boolean() {
        assign(input, "continue", &mut output, "continue");
    }
    copy(input, "stopReason", &mut output, "stopReason");
    copy(input, "systemMessage", &mut output, "systemMessage");
    if block(event).is_some() {
        copy(input, "reason", &mut output, "reason");
    }
    legacy(event, input, &mut output);
    if let Some(specific) = input.get("hookSpecificOutput") {
        if !specific.is_object() || text(specific, "hookEventName") != event {
            return Ok(json!({ "hookError": format!("hookSpecificOutput.hookEventName must match {event}") }));
        }
        map_specific(event, specific, &mut output, effect)?;
    }
    Ok(output)
}

fn limits(operation: &str, input: &Value) -> Value {
    let (default, max, message) = if operation == "timeout" {
        (
            60_000,
            2_147_483_647,
            "Hook timeoutMs must be a positive integer within Node timer limits",
        )
    } else {
        (
            1_048_576,
            9_007_199_254_740_991,
            "maxOutputBytes must be a positive integer",
        )
    };
    match input.get("limit") {
        None => json!(default),
        Some(value) if value.as_u64().is_some_and(|value| (1..=max).contains(&value)) => value.clone(),
        Some(_) => json!({ "hookError": message }),
    }
}

pub fn policy(operation: &str, input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let event = text(input, "event");
    match operation {
        "wire" => Ok(wire(input)),
        "parse" => Ok(parse_object(text(input, "text"))),
        "settings" => settings::plan(input, effect),
        "headers" => transport::headers(input, effect),
        "invocation" => Ok(transport::invocation(input)),
        "capture" => Ok(transport::capture(input)),
        "commandOutput" => Ok(transport::command_output(input)),
        "takeBody" => Ok(json!(transport::take_body(input))),
        "plain" => Ok(plain(event, text(input, "text"))),
        "exit" => Ok(exit(event, text(input, "reason"))),
        "output" => map(event, field(input, "output"), effect),
        "timeout" | "maxBytes" => Ok(limits(operation, input)),
        _ => Err(policy_fault("Error", format!("Unknown hooks policy: {operation}"))),
    }
}

fn parse_object(text: &str) -> Value {
    let text = crate::js_json_utf16::encode(text.strip_prefix('\u{feff}').unwrap_or(text));
    let parsed: Value = serde_json::from_str(&text).unwrap_or_default();
    if parsed.is_object() { parsed } else { Value::Null }
}
