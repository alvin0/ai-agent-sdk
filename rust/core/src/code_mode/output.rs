use serde_json::{Value, json};

pub fn shape(run: &Value, limits: &Value, tools: &Value, encoded: bool) -> Value {
    let mut output = serde_json::Map::from_iter([("toolsUsed".into(), tools.clone())]);
    let mut logs = Vec::new();
    let mut entries = number(run.get("logsDropped").and_then(|v| v.get("entries")));
    let mut bytes = number(run.get("logsDropped").and_then(|v| v.get("bytes")));
    let mut room = number(limits.get("maxLogBytes"));
    for log in run.get("logs").and_then(Value::as_array).into_iter().flatten() {
        let size = log.as_str().map_or(0, |text| {
            if encoded {
                crate::js_json_utf16::text_size(text).1
            } else {
                text.len()
            }
        }) as u64;
        let cost = size.max(1);
        if cost <= room {
            logs.push(log);
            room -= cost;
        } else {
            entries = entries.saturating_add(1);
            bytes = bytes.saturating_add(size);
        }
    }
    if !logs.is_empty() {
        output.insert("logs".into(), json!(logs));
    }
    if entries > 0 {
        output.insert("logsDropped".into(), json!({ "entries": entries, "bytes": bytes }));
    }
    let limit = number(limits.get("maxResultBytes"));
    if let Some(error) = run.get("error").filter(|v| !v.is_null()) {
        output.insert(
            "error".into(),
            json!({ "code": error.get("code"), "message": error.get("message") }),
        );
    } else if run.get("result").is_none() {
        output.insert(
            "error".into(),
            json!({"code":"PROGRAM_NO_RESULT", "message":"End with return <json>"}),
        );
    } else if number(run.get("resultBytes")) > limit {
        output.insert(
            "error".into(),
            json!({
                "code": "PROGRAM_RESULT_TOO_LARGE", "message": format!("the result exceeds {limit} bytes")
            }),
        );
    } else if let Some(result) = run.get("result") {
        output.insert("result".into(), result.clone());
    }
    Value::Object(output)
}

fn number(value: Option<&Value>) -> u64 {
    value.and_then(Value::as_u64).unwrap_or_default()
}

pub fn usage(granted: &Value, named: &Value) -> Value {
    let count = named.as_array().map_or(0, Vec::len);
    match granted.as_str() {
        None => json!({ "bucket": "not-granted" }),
        Some(_) if count >= 126 && !named.as_array().is_some_and(|names| names.contains(granted)) => {
            json!({ "bucket": "other-granted" })
        }
        Some(name) => json!({ "name": name }),
    }
}
