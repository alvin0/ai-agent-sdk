use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};
use std::collections::HashSet;

pub const IMAGE_OMITTED_TEXT: &str = "[A generated image was here; it is not kept in the conversation history.]";

fn len(value: &Value) -> u64 {
    value.as_u64().unwrap_or_default()
}

fn classify(input: &Value, fx: &mut Effect<'_>) -> Result<Value, Fault> {
    let count = len(&input.get("length").cloned().unwrap_or_default());
    let process = input.get("processRound").or_else(|| input.get("process")) == Some(&Value::Bool(true));
    let forced = input.get("forced") == Some(&Value::Bool(true));
    let calls = match input.get("hasCalls").and_then(Value::as_bool) {
        Some(value) => value,
        None => {
            let mut found = false;
            for index in 0..count {
                if fx("type", json!(index))? == "tool-call" {
                    found = true;
                    break;
                }
            }
            found
        }
    };
    let boundary_tag = if forced { "tool-call" } else { "native-tool-call" };
    let mut end = 0;
    for index in (0..count).rev() {
        if fx("type", json!(index))? == boundary_tag {
            end = index + u64::from(forced);
            break;
        }
    }
    for index in 0..count {
        let tag = fx("type", json!(index))?;
        if forced && tag == "tool-call" {
            fx("remove", json!(index))?;
        } else if tag == "text" && (process || fx("unlabelled", json!(index))? == true) {
            let phase = if process || (!forced && calls) || index < end {
                "commentary"
            } else {
                "final-answer"
            };
            fx("phase", json!([index, phase]))?;
        } else {
            fx("keep", json!(index))?;
        }
    }
    Ok(Value::Null)
}

fn answer(input: &Value, fx: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut text = Vec::new();
    let mut final_text = Vec::new();
    for index in 0..len(input) {
        if fx("type", json!(index))? == "text" {
            text.push(index);
        }
    }
    for index in &text {
        if fx("phase", json!(index))? == "final-answer" {
            final_text.push(*index);
        }
    }
    if final_text.is_empty() {
        for index in text {
            if fx("phase", json!(index))? != "commentary" {
                final_text.push(index);
            }
        }
    }
    let mut output = String::new();
    for index in final_text {
        let value = fx("text", json!(index))?;
        output.push_str(value.as_str().unwrap_or_default());
    }
    Ok(json!(output))
}

fn deduplicate(input: &Value, fx: &mut Effect<'_>) -> Result<Value, Fault> {
    let seed = fx("seed", Value::Null)?;
    let mut seen: HashSet<_> = seed
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .collect();
    let mut kept = Vec::new();
    let mut dropped = Vec::new();
    for index in 0..len(input) {
        if fx("isStringCall", json!(index))? == true {
            let probe = len(&fx("id", json!(index))?);
            let matches = seen.contains(&probe) || fx("indexed", json!(probe))? == true;
            let id = len(&fx("id", json!(index))?);
            if matches {
                dropped.push(id);
                continue;
            }
            seen.insert(id);
        }
        kept.push(index);
    }
    Ok(json!({ "kept": kept, "dropped": dropped }))
}

/// The system text of a request that must not use tools any more.
pub(crate) fn forced(system: &str) -> String {
    with_commentary(system, None, true)
}

pub(crate) fn system(input: &Value) -> Value {
    Value::String(with_commentary(
        input.get("system").and_then(Value::as_str).unwrap_or_default(),
        input.get("commentary").and_then(Value::as_str),
        input.get("forced") == Some(&Value::Bool(true)),
    ))
}

/// Append the shared progress and tool shutdown instructions to a system message.
pub(crate) fn with_commentary(system: &str, commentary: Option<&str>, forced: bool) -> String {
    let mut parts = Vec::new();
    if !system.is_empty() {
        parts.push(system);
    }
    match commentary {
        Some("concise") => parts.push(concat!(
            "Before calling tools, give a brief user-visible progress update about what you are ",
            "about to do. After tool results, briefly summarize what changed before another ",
            "action. Do not reveal private chain-of-thought; communicate only intent and observed ",
            "outcomes.",
        )),
        Some("off") => parts.push(
            "Do not emit progress commentary around tool calls; call tools directly and provide only the final answer.",
        ),
        _ => {}
    }
    if forced {
        parts.push(concat!(
            "Tool use is now disabled. Write the final report from the information already ",
            "gathered: findings or changes, supporting evidence and verification, and what ",
            "remains unknown or unfinished. Reconcile any task list in the report without ",
            "claiming unfinished items are done. Do not call a submission or planning tool; this ",
            "report is the final response.",
        ));
    }
    parts.join("\n\n")
}

fn invalid(input: &Value, fx: &mut Effect<'_>) -> Result<Value, Fault> {
    for index in 0..len(input) {
        if fx("type", json!(index))? != "tool-call" {
            continue;
        }
        let valid = |value: &Value| {
            value
                .as_str()
                .is_some_and(|text| !crate::provider_http::policy::js_trim(text).is_empty())
        };
        if !valid(&fx("id", json!(index))?)
            || !valid(&fx("name", json!(index))?)
            || fx("arguments", json!(index))? != true
        {
            return Ok(json!({
                "message": "provider emitted a host tool call with invalid identity, name, or arguments",
                "code": "INVALID_TOOL_CALL",
            }));
        }
    }
    Ok(Value::Null)
}

fn image(input: &Value, fx: &mut Effect<'_>) -> Result<Value, Fault> {
    for index in 0..len(input) {
        let tag = fx("type", json!(index))?;
        if tag == "image" || (tag == "native-tool-call" && fx("image", json!(index))? == true) {
            return Ok(json!(true));
        }
    }
    Ok(json!(false))
}

fn recent(input: &Value, fx: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut slots = Vec::new();
    for index in (0..len(input)).rev() {
        match fx("event", json!(index))?.as_str() {
            Some("assistant" | "human") => break,
            Some("tool-result") => slots.push(index),
            _ => {}
        }
    }
    slots.reverse();
    Ok(json!(slots))
}

pub fn dispatch(operation: &str, input: &Value, fx: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "turnContentClassify" => classify(input, fx),
        "turnContentText" => answer(input, fx),
        "turnContentDedup" => deduplicate(input, fx),
        "turnContentSystem" => Ok(system(input)),
        "turnContentInvalid" => invalid(input, fx),
        "turnContentImage" => image(input, fx),
        "turnContentRecent" => recent(input, fx),
        "turnContentTiming" => Ok(json!(match (
            input.get(0) == Some(&Value::Bool(true)),
            input.get(1) == Some(&Value::Bool(true))
        ) {
            (true, true) => "between-tools",
            (true, false) => "before-tools",
            (false, true) => "after-tools",
            (false, false) => "standalone",
        })),
        _ => Err(Fault::new("TypeError", "Unknown turn content policy")),
    }
}
