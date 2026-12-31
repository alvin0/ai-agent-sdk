pub(crate) mod media;
use crate::io::bridge::policy::{Effect, Fault};
use media::{Action, Media};
use serde_json::{Value, json};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let kind = match operation {
        "hasImage" | "imagePlaceholder" | "projectImages" => Media::Image,
        "hasDocument" | "documentPlaceholder" | "projectDocuments" => Media::Document,
        _ => return create(operation, input, host),
    };
    match operation {
        "hasImage" | "hasDocument" => Ok(json!(has(input, kind, host)?)),
        "imagePlaceholder" | "documentPlaceholder" => placeholder(input, kind, host),
        _ => {
            let mut output = Vec::new();
            let mut changed = false;
            for entry in elements(input, host)? {
                let blocks = field(host, &entry, "content")?;
                if has(&blocks, kind, host)? {
                    changed = true;
                    let blocks = project(&blocks, kind, host)?;
                    let message = host_patch(&entry, json!({ "content": blocks }), host)?;
                    output.push(host("freeze", message)?);
                } else {
                    output.push(entry);
                }
            }
            if changed {
                host("array", json!(output))
            } else {
                Ok(input.clone())
            }
        }
    }
}

fn elements(input: &Value, host: &mut Effect<'_>) -> Result<Vec<Value>, Fault> {
    match host("elements", input.clone())? {
        Value::Array(items) => Ok(items),
        _ => Err(Fault::new("TypeError", "Expected message content array")),
    }
}

fn field(host: &mut Effect<'_>, input: &Value, field: &str) -> Result<Value, Fault> {
    host("field", json!([input, field]))
}

fn tag(host: &mut Effect<'_>, input: &Value, field: &str) -> Result<Value, Fault> {
    host("tag", json!([input, field]))
}

fn action(input: &Value, kind: Media, host: &mut Effect<'_>) -> Result<Action, Fault> {
    media::classify(kind.into(), |key| Ok(tag(host, input, "type")?.as_str() == Some(key)))
}

fn has(input: &Value, kind: Media, host: &mut Effect<'_>) -> Result<bool, Fault> {
    let mut stack = vec![elements(input, host)?.into_iter()];
    while let Some(level) = stack.last_mut() {
        let Some(block) = level.next() else {
            stack.pop();
            continue;
        };
        match action(&block, kind, host)? {
            Action::Replace(_) => return Ok(true),
            Action::Enter => {
                let children = field(host, &block, "content")?;
                stack.push(elements(&children, host)?.into_iter());
            }
            Action::Retain => {}
        }
    }
    Ok(false)
}

fn project(input: &Value, kind: Media, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut output = Vec::new();
    for block in elements(input, host)? {
        let next = match action(&block, kind, host)? {
            Action::Replace(target) => {
                let text = placeholder(&block, target, host)?;
                host("shape", json!({ "type": "text", "text": text }))?
            }
            Action::Enter if has(&field(host, &block, "content")?, kind, host)? => {
                let children = field(host, &block, "content")?;
                let projected = project(&children, kind, host)?;
                host_patch(&block, json!({"content":projected}), host)?
            }
            Action::Enter | Action::Retain => block,
        };
        output.push(next);
    }
    host("array", json!(output))
}

fn placeholder(input: &Value, kind: Media, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut detail = Value::Null;
    if kind.filename() {
        let filename = field(host, input, "filename")?;
        detail = host("optionalString", filename)?;
    }
    if detail.is_null() {
        let source = field(host, input, "source")?;
        let key = source_detail(|kind| Ok::<_, Fault>(tag(host, &source, "kind")?.as_str() == Some(kind)))?;
        let handle = field(host, &source, key)?;
        detail = host("string", handle)?;
    }
    Ok(Value::String(omitted(kind.name(), detail.as_str())))
}

pub(crate) fn source_detail<E>(mut is: impl FnMut(&str) -> Result<bool, E>) -> Result<&'static str, E> {
    if is("url")? {
        Ok("url")
    } else if is("file")? {
        Ok("fileId")
    } else {
        Ok("mediaType")
    }
}

pub(crate) fn omitted(kind: &str, detail: Option<&str>) -> String {
    let detail = detail.unwrap_or("undefined");
    format!("[{kind} omitted: the selected model does not accept {kind} input ({detail})]")
}

fn host_patch(base: &Value, fields: Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    host("patch", json!([base, fields]))
}

use super::constants::TEXT_SHAPE;

fn create(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let draft = match operation {
        "createMessage" => input.clone(),
        "createUserMessage" => host_patch(input, json!({ "role": "user" }), host)?,
        "createAssistantMessage" => {
            let content = field(host, input, "content")?;
            let source = field(host, input, "source")?;
            let source = host("prefix", json!([source, { "kind": "model" }]))?;
            host(
                "shape",
                json!({ "role": "assistant", "content": content, "source": source }),
            )?
        }
        "createTextMessage" => {
            let [kind, origin, role] = TEXT_SHAPE;
            let block = host("shape", json!({ "type": kind, "text": input }))?;
            let content = host("array", json!([block]))?;
            let source = host("shape", json!({ "kind": origin }))?;
            host("shape", json!({ "role": role, "content": content, "source": source }))?
        }
        "createToolResultMessage" => {
            let call_id = field(host, input, "callId")?;
            let source = host("shape", json!({ "kind": "tool", "callId": call_id }))?;
            let call_id = field(host, input, "callId")?;
            let content = field(host, input, "content")?;
            let content = host("copyArray", content)?;
            let is_error = field(host, input, "isError")?;
            let block = host(
                "shape",
                json!({
                    "type": "tool-result", "toolCallId": call_id, "content": content, "isError": is_error,
                }),
            )?;
            let content = host("array", json!([block]))?;
            host("shape", json!({ "role": "user", "content": content, "source": source }))?
        }
        _ => return Err(Fault::new("TypeError", "Unknown Core message operation")),
    };
    let copy = host("spread", draft)?;
    let id = host("randomId", Value::Null)?;
    let message = host_patch(&copy, json!({ "id": id }), host)?;
    host("freeze", message)
}
