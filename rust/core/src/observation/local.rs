//! A borrowed JSON event is a closed tree. Handles never escape one privacy pass.
use crate::{io::bridge::sync_policy::Fault, js_json_utf16};
use serde_json::{Value, json};

struct Tree<'a>(Vec<Option<&'a Value>>);

impl<'a> Tree<'a> {
    fn get(&self, handle: &Value) -> Option<&'a Value> {
        let index = usize::try_from(handle.as_u64()?).ok()?;
        *self.0.get(index)?
    }

    fn child(&self, packet: &Value) -> Option<&'a Value> {
        let parent = self.get(packet.get(0)?)?;
        match packet.get(1)? {
            Value::String(key) => parent.get(key),
            index => parent.get(usize::try_from(index.as_u64()?).ok()?),
        }
    }

    fn effect(&mut self, op: &str, packet: Value) -> Result<Value, Fault> {
        Ok(match op {
            "read" | "readDescribe" => {
                let node = self.child(&packet);
                let index = self.0.len();
                self.0.push(node);
                if op == "read" {
                    json!(index)
                } else {
                    json!([index, describe(node)])
                }
            }
            "field" => describe(self.child(&packet)),
            "fieldMetadata" => metadata(self.child(&packet)),
            "fields" => {
                let root = packet.get(0).and_then(|id| self.get(id));
                let keys = packet.get(1).and_then(Value::as_array).ok_or_else(invalid)?;
                Value::Array(
                    keys.iter()
                        .map(|key| describe(root.and_then(|v| v.get(key.as_str()?))))
                        .collect(),
                )
            }
            "describe" => describe(self.get(&packet)),
            "keys" => keys(self.get(&packet)),
            "outputKeys" => keys(Some(&packet)),
            "length" => json!(self.get(&packet).and_then(Value::as_array).map(Vec::len)),
            "toString" => json!(self.get(&packet).and_then(Value::as_str)),
            "isoDate" => json!(packet.as_str().is_some_and(canonical_date)),
            "serializedSize" => json!(bytes(&packet)),
            _ => return Err(invalid()),
        })
    }
}

fn invalid() -> Fault {
    Fault::invalid("Unsupported local event")
}

fn keys(node: Option<&Value>) -> Value {
    json!(
        node.and_then(Value::as_object)
            .map(|fields| fields.keys().collect::<Vec<_>>())
    )
}

fn describe(node: Option<&Value>) -> Value {
    match node {
        Some(Value::String(text)) => json!(["string", text]),
        Some(Value::Number(number)) => json!(["number", number]),
        Some(Value::Bool(flag)) => json!(["boolean", flag]),
        Some(Value::Object(_)) => json!(["object"]),
        Some(Value::Array(_)) => json!(["array"]),
        Some(Value::Null) => json!(["null", null]),
        None => json!(["undefined"]),
    }
}

fn metadata(node: Option<&Value>) -> Value {
    match node {
        Some(Value::String(text)) => json!(["string", js_json_utf16::text_size(text).0]),
        Some(Value::Array(values)) => json!(["array", values.len()]),
        _ => describe(node),
    }
}

// Extended-year strings are left to the general host Date implementation.
pub(crate) fn canonical_date(text: &str) -> bool {
    if text.len() != 24
        || !text.bytes().zip(b"0000-00-00T00:00:00.000Z").all(|(ch, expected)| {
            if *expected == b'0' {
                ch.is_ascii_digit()
            } else {
                ch == *expected
            }
        })
    {
        return false;
    }
    let number = |start, end| {
        text.get(start..end)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or_default()
    };
    let year = number(0, 4);
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match number(5, 7) {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    (1..=days).contains(&number(8, 10)) && number(11, 13) < 24 && number(14, 16) < 60 && number(17, 19) < 60
}

/// Count the bytes the JS runtime will see without re-encoding the event.
pub(crate) fn record_bytes(encoded: &str) -> usize {
    if encoded.contains(js_json_utf16::MARKER) {
        return crate::run_engine::encoded_bytes(&js_json_utf16::decode_with(encoded.to_owned(), true));
    }
    crate::run_engine::encoded_bytes(encoded)
}

pub(crate) fn bytes(value: &Value) -> usize {
    record_bytes(&value.to_string())
}

// A miss leaves the original host value untouched. For example, extended-year
// timestamps require the caller's Date implementation.
pub(super) fn packet(input: &Value) -> Option<Value> {
    let operation = input.get("operation")?.as_str()?;
    let source = input.get("source")?;
    let content = input.get("content")?.as_str()?;
    let value = sanitize(source, content, operation).ok()?;
    Some(json!({"value":value}))
}

pub(crate) fn sanitize(event: &Value, content: &str, operation: &str) -> Result<Value, Fault> {
    let mut tree = Tree(vec![Some(event)]);
    super::privacy::sanitize(operation, &json!({"content":content,"source":0}), &mut |op, input| {
        tree.effect(op, input)
    })
}

/// Model and attempt producers pass the live fields without constructing a host event.
pub(crate) fn project(input: Value) -> Option<Value> {
    let Value::Array(fields) = input else {
        return Some(input);
    };
    let [id, sequence, name, phase, at, clock, resource, correlation, data]: [Value; 9] = fields.try_into().ok()?;
    let mut event = serde_json::Map::with_capacity(11);
    event.insert("schemaVersion".into(), 1.into());
    event.insert("eventId".into(), id);
    event.insert("sequence".into(), sequence);
    event.insert("name".into(), name);
    event.insert("phase".into(), phase);
    event.insert("occurredAt".into(), at);
    event.insert("monotonicMs".into(), clock);
    event.insert("priority".into(), "critical".into());
    event.insert("resource".into(), resource);
    event.insert("correlation".into(), correlation);
    event.insert("data".into(), data);
    Some(Value::Object(event))
}

/// Check whether local admission may defer projection.
pub(crate) fn defer(event: &Value, resource: &Value) -> bool {
    super::privacy::projection::defer(event, resource)
}

pub(crate) fn prepare(event: &Value, content: &str, resource: &Value) -> Option<(Value, usize)> {
    if let Some(prepared) = super::privacy::projection::prepare(event, resource) {
        return Some(prepared);
    }
    general(event, content, resource)
}

/// Validate a pipeline record and compute its size once before deciding admission.
pub(crate) fn capture(event: &Value, content: &str) -> Result<(Value, usize), Fault> {
    if let Some(row) = super::privacy::projection::bus(event) {
        return Ok(row);
    }
    let sanitized = sanitize(event, content, "sanitizeEvent")?;
    let size = bytes(&sanitized);
    Ok((sanitized, size))
}

fn general(event: &Value, content: &str, resource: &Value) -> Option<(Value, usize)> {
    let mut delivery = sanitize(event, content, "sanitizeDeliveryEvent").ok()?;
    let stable = delivery.get("stable") == Some(&Value::Bool(true));
    let mut output = delivery.get_mut("event")?.take();
    if !stable {
        output = sanitize(&output, content, "sanitizeEvent").ok()?;
    }
    output.as_object_mut()?.insert("resource".into(), resource.clone());
    let size = bytes(&output);
    (size <= super::constants::MAX_EVENT_BYTES).then_some((output, size))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedding_projection_matches_full_local_privacy_and_size() -> Result<(), &'static str> {
        let resource = json!({"sdkName":"ai-agent-sdk","sdkVersion":"1.0","runtime":"edge"});
        let mut event = json!({"schemaVersion":1,"eventId":"b123456789abcdef0123456789abcdef",
            "name":"sdk.embedding.batch","priority":"critical","phase":"start","sequence":3,
            "occurredAt":"2026-05-01T11:00:00.000Z","monotonicMs":1.5,"resource":resource,
            "correlation":{"traceId":"b123456789abcdef0123456789abcdef","spanId":"0123456789abcdef",
                "parentSpanId":"123456789abcdef0","runId":"run-b","modelCallId":"call-b"},
            "data":{"batchIndex":1,"itemCount":15,"estimatedTokens":6,"byteCount":30}});
        let fast = super::super::privacy::projection::prepare(&event, &resource);
        assert!(fast.is_some());
        let text = |result: Option<(Value, usize)>| result.map(|(event, n)| (event.to_string(), n));
        assert_eq!(text(fast), text(general(&event, "metadata", &resource)));
        for data in [
            json!({"content":"private"}),
            json!({"authorization":"private"}),
            json!({"route":"Bearer private"}),
            json!({"error":{"status":500}}),
            json!({"model":"x".repeat(2100)}),
        ] {
            *event.get_mut("data").ok_or("missing event payload")? = data;
            for content in ["metadata", "none"] {
                assert_eq!(
                    text(prepare(&event, content, &resource)),
                    text(general(&event, content, &resource))
                );
            }
        }
        Ok(())
    }

    #[test]
    fn log_and_usage_projection_matches_privacy_including_sensitive_children() -> Result<(), &'static str> {
        let resource = json!({"sdkName":"ai-agent-sdk","sdkVersion":"1.0","runtime":"node","runtimeId":"rt"});
        let mut event = json!({"schemaVersion":1,"eventId":"b123456789abcdef0123456789abcdef",
            "name":"sdk.log","priority":"normal","phase":"point","sequence":3,
            "occurredAt":"2026-05-01T11:00:00.000Z","monotonicMs":1.5,"resource":resource,
            "correlation":{"traceId":"b123456789abcdef0123456789abcdef","spanId":"0123456789abcdef",
                "parentSpanId":null,"runId":"run-b"},"data":{}});
        for (data, eligible) in [
            (
                json!({"level":"info","fields":{"providerIndex":1,"scope":"capture"}}),
                true,
            ),
            (json!({"reported":{"inputTokens":3,"totalTokens":6}}), true),
            (json!({"fields":{"api-key":"private"}}), false),
            (json!({"reported":{"output":"private"}}), false),
            (json!({"fields":{"headers":{"cookie":"private"}}}), false),
            (json!({"fields":{"key":"Bearer private"}}), false),
        ] {
            *event.get_mut("data").ok_or("missing data")? = data;
            let fast = super::super::privacy::projection::prepare(&event, &resource);
            assert_eq!(fast.is_some(), eligible);
            for content in ["none", "metadata"] {
                let slow = general(&event, content, &resource).ok_or("general")?;
                let result = prepare(&event, content, &resource).ok_or("projected")?;
                assert_eq!(result.0.to_string(), slow.0.to_string());
                assert_eq!(result.1, slow.1);
            }
        }
        Ok(())
    }

    #[test]
    fn flat_envelopes_match_sanitization_including_resource_order() -> Result<(), &'static str> {
        let resource = json!({"runtimeId":"rt","sdkName":"ai-agent-sdk","runtime":"node","sdkVersion":"1",
            "serviceVersion":"v","serviceName":"service"});
        for data in [
            json!({"provider":"local","size":5}),
            json!({"error":{"code":500}}),
            json!({"auth":"Bearer test"}),
            json!({"content":"hello"}),
            json!({"headers":{"authorization":"x"}}),
        ] {
            let event = json!({"schemaVersion":1,"eventId":"b123456789abcdef0123456789abcdef",
                "sequence":1,"name":"sdk.model.call","phase":"start","occurredAt":"2026-05-01T11:00:00.000Z",
                "monotonicMs":1.5,"priority":"critical","resource":resource,"correlation":{
                "traceId":"b123456789abcdef0123456789abcdef","spanId":"0123456789abcdef",
                "parentSpanId":null,"runId":"run-b"},"data":data});
            if data.get("size").is_some() {
                assert!(super::super::privacy::projection::bus(&event).is_some());
            }
            for content in ["none", "metadata", "redacted"] {
                let full = sanitize(&event, content, "sanitizeEvent").map_err(|_| "full")?;
                let (row, size) = capture(&event, content).map_err(|_| "packet")?;
                assert_eq!((row.to_string(), size), (full.to_string(), bytes(&full)));
                let local = prepare(&event, content, &resource).ok_or("local")?;
                let slow = general(&event, content, &resource).ok_or("general")?;
                assert_eq!((local.0.to_string(), local.1), (slow.0.to_string(), slow.1));
            }
        }
        Ok(())
    }
}
