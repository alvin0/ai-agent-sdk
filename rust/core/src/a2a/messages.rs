use serde_json::{Value, json};

pub(super) const AGENT: u64 = super::tasks::Role::Agent.number().unsigned_abs();
use super::tasks::TaskState;
pub(super) const COMPLETED: u64 = TaskState::Completed.number().unsigned_abs();

pub(super) fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub(super) fn items<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

pub(super) fn part(case: &str, value: &Value, media_type: &str) -> Value {
    json!({ "content": {"$case": case, "value": value}, "filename": "", "mediaType": media_type })
}

pub(super) fn content_part(block: &Value) -> Value {
    match text(block, "type") {
        "text" => part("text", field(block, "text"), "text/plain"),
        "image" => {
            let source = field(block, "source");
            match text(source, "kind") {
                "url" => part("url", field(source, "url"), "image/*"),
                "base64" => {
                    let media = text(source, "mediaType");
                    let data = text(source, "data");
                    let prefix = source.get("urlMediaType").and_then(Value::as_str).unwrap_or(media);
                    part("url", &json!(format!("data:{prefix};base64,{data}")), media)
                }
                _ => part(
                    "data",
                    &json!({"type": "image-file", "fileId": field(source, "fileId")}),
                    "application/json",
                ),
            }
        }
        _ => part("data", block, "application/json"),
    }
}

pub(super) fn parts_to_content(parts: &Value) -> Value {
    project_parts(parts, |value| {
        let mut data = String::new();
        crate::js_json::write_value(value, &mut data, crate::js_json::js_number);
        data
    })
}

pub(super) fn project_parts(parts: &Value, render: impl Fn(&Value) -> String) -> Value {
    let blocks = parts
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| {
            let content = part.get("content")?;
            let value = field(content, "value");
            let media = text(part, "mediaType");
            let image = matches!(media, "image/jpeg" | "image/png" | "image/gif" | "image/webp");
            let case = text(content, "$case");
            Some(match case {
                "text" => json!({"type": "text", "text": value}),
                "url" if image => json!({"type": "image", "source": {"kind": "url", "url": value}}),
                "raw" if image => json!({
                    "type": "image", "source": {"kind": "base64", "mediaType": media, "data": value}
                }),
                "data" => json!({"type":"text","text":render(value)}),
                _ => {
                    let media = if media.is_empty() {
                        String::new()
                    } else {
                        format!(" {media}")
                    };
                    let location = if case == "url" {
                        format!(": {}", text(content, "value"))
                    } else {
                        String::new()
                    };
                    json!({"type": "text", "text": format!("[A2A attachment{media}{location}]")})
                }
            })
        })
        .collect::<Vec<_>>();
    if blocks.is_empty() {
        json!([{"type": "text", "text": ""}])
    } else {
        json!(blocks)
    }
}

pub(super) fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

pub(super) fn parts_text(container: &Value) -> String {
    items(container, "parts")
        .iter()
        .filter_map(|part| {
            let content = part.get("content")?;
            (text(content, "$case") == "text").then(|| text(content, "value"))
        })
        .collect()
}

pub(super) fn normalize(result: &Value) -> Value {
    if result.get("messageId").is_some() {
        message_result(result)
    } else {
        task_result(result)
    }
}

pub(super) fn message_result(message: &Value) -> Value {
    let mut result = json!({
        "kind": "message", "succeeded": message.get("role").and_then(Value::as_u64) == Some(AGENT),
        "text": parts_text(message), "contextId": field(message, "contextId")
    });
    if !text(message, "taskId").is_empty() {
        insert(&mut result, "taskId", field(message, "taskId").clone());
    }
    result
}

pub(super) fn task_result(task: &Value) -> Value {
    let status = field(task, "status");
    let state = status.get("state");
    let artifact_text = items(task, "artifacts")
        .iter()
        .map(parts_text)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let status_text = parts_text(field(status, "message"));
    let answer = if !artifact_text.is_empty() {
        artifact_text
    } else if !status_text.is_empty() {
        status_text
    } else {
        items(task, "history")
            .iter()
            .rev()
            .find(|message| message.get("role").and_then(Value::as_u64) == Some(AGENT))
            .map_or_else(String::new, parts_text)
    };
    let mut result = json!({
        "kind": "task", "succeeded": state.and_then(Value::as_u64) == Some(COMPLETED),
        "text": answer, "contextId": field(task, "contextId"), "taskId": field(task, "id")
    });
    insert_state(&mut result, state);
    result
}

pub(super) fn insert(object: &mut Value, key: &str, value: Value) {
    if let Some(fields) = object.as_object_mut() {
        fields.insert(key.into(), value);
    }
}

pub(super) fn insert_state(result: &mut Value, state: Option<&Value>) {
    if let Some(state) = state {
        let name = state.as_i64().and_then(TaskState::from_number).map_or_else(
            || json!(state.as_str().map_or_else(|| state.to_string(), str::to_owned)),
            |value| json!(value),
        );
        insert(result, "state", name);
    }
}

pub(super) fn user_message(input: &Value, context_id: &Value, metadata: Option<Value>) -> Value {
    let mut message = json!({
        "messageId":field(input,"messageId"),"contextId":context_id.as_str().unwrap_or_default(),"taskId":"",
        "role":super::tasks::Role::User.number(),
        "parts":items(input,"content").iter().map(content_part).collect::<Vec<_>>(),
    });
    if let Some(value) = metadata {
        insert(&mut message, "metadata", value);
    }
    insert(&mut message, "extensions", json!([]));
    insert(&mut message, "referenceTaskIds", json!([]));
    message
}

/// Default accepted output types in preference order.
pub const OUTPUT_MODES: [&str; 2] = ["text/plain", "application/json"];
pub(super) fn send_request(input: &Value, context_id: &Value, options: &Value) -> Value {
    let metadata = json!({"teamId": field(input, "teamId"), "sender": field(input, "sender")});
    let mut message_metadata = metadata.clone();
    if let Some(sender) = input.get("senderAgentId") {
        insert(&mut message_metadata, "senderAgentId", sender.clone());
    }
    let mut configuration = json!({
        "acceptedOutputModes": options.get("acceptedOutputModes")
            .cloned().unwrap_or_else(|| json!(OUTPUT_MODES)),
        "returnImmediately": false
    });
    if let Some(history) = options.get("historyLength") {
        insert(&mut configuration, "historyLength", history.clone());
    }
    let message = user_message(input, context_id, Some(message_metadata));
    json!({
        "tenant": "",
        "message": message,
        "configuration": configuration, "metadata": options.get("requestMetadata").unwrap_or(&metadata)
    })
}

pub(super) fn agent_message(context: &Value, message_id: &Value, answer: &Value) -> Value {
    json!({
        "messageId": message_id, "contextId": field(context, "contextId"), "taskId": field(context, "taskId"),
        "role": AGENT, "parts": [part("text", answer, "text/plain")], "extensions": [], "referenceTaskIds": []
    })
}

pub(super) fn server_status(phase: &str, timestamp: &Value, message: &Value) -> Value {
    let state = match phase {
        "submitted" => TaskState::Submitted,
        "working" => TaskState::Working,
        "completed" => TaskState::Completed,
        "failed" => TaskState::Failed,
        "canceled" => TaskState::Canceled,
        _ => TaskState::Unspecified,
    }
    .number();
    let mut status = json!({"state": state, "timestamp": timestamp});
    if !message.is_null() {
        insert(&mut status, "message", message.clone());
    }
    status
}

pub(super) fn task(context: &Value, timestamp: &Value) -> Value {
    json!({
        "id": field(context, "taskId"), "contextId": field(context, "contextId"),
        "status": server_status("submitted", timestamp, &Value::Null), "artifacts": [], "history": []
    })
}

pub(super) fn artifact(context: &Value, name: &str, id: &Value, answer: &Value) -> Value {
    json!({
        "taskId": field(context, "taskId"), "contextId": field(context, "contextId"),
        "artifact": {
            "artifactId": id, "name": format!("{name} result"),
            "description": format!("Final result produced by {name}"),
            "parts": [part("text", answer, "text/plain")], "extensions": []
        },
        "append": false, "lastChunk": true
    })
}

/// A compact projection of message fields observed by the client. Task
/// responses retain the general task reducer and its state-name handling.
#[cfg(feature = "js-glue")]
pub(crate) fn unary_result(packet: &str) -> Result<Value, String> {
    let encoded = crate::js_json_utf16::encode(packet);
    if packet.starts_with('[') {
        let (role, parts, context, task): (Value, Vec<Option<String>>, Value, Value) =
            serde_json::from_str(&encoded).map_err(|error| error.to_string())?;
        let mut result = json!({
            "kind":"message", "succeeded":role.as_u64()==Some(AGENT),
            "text":parts.into_iter().flatten().collect::<String>(), "contextId":context
        });
        if task.as_str().is_some_and(|id| !id.is_empty()) {
            insert(&mut result, "taskId", task);
        }
        return Ok(result);
    }
    let task = serde_json::from_str(&encoded).map_err(|error| error.to_string())?;
    Ok(task_result(&task))
}
