//! Decode complete, valid event segments in Rust. Preserve the exact payload
//! for JS consumers, including object enumeration order and UTF-16 escapes.
//! The caller replays unusual frames individually for precise error identity.
use super::{Js, JsResult};
use crate::js_glue::node_observation::iso_date;
use crate::observability::companion::storage::journal::{event_envelope, valid_event_fields};
use serde_json::{Value, json};

type Segment<V> = Option<(V, V)>;

pub(super) fn decode<J: Js>(js: J, lines: &J::Value, name: &J::Value) -> JsResult<J, Segment<J::Value>> {
    let Some(segment_json) = js.text(&js.stringify(name.clone())?) else {
        return Ok(None);
    };
    let Some(input) = js.text(&js.call(lines, "join", &[js.string("\n")])?) else {
        return Ok(None);
    };
    let mut records = String::from("[");
    let mut metadata = Vec::new();
    let mut last_date = String::new();
    for (index, line) in input.split('\n').enumerate() {
        let Some((payload, key, date)) = frame(line) else {
            return Ok(None);
        };
        if date != last_date {
            if !js.truthy(&iso_date(js, &js.string(&date))?) {
                return Ok(None);
            }
            last_date = date;
        }
        // The raw token is parsed above. Insert it directly to avoid
        // normalizing numeric spellings, duplicate keys or surrogate pairs.
        if index != 0 {
            records.push(',');
        }
        let Ok(payload_json) = serde_json::to_string(&payload) else {
            return Ok(None);
        };
        records.push_str(&format!(
            r#"{{"segment":{segment_json},"line":{},"event":{payload},"payloadJson":{payload_json}}}"#,
            index + 1
        ));
        metadata.push(json!({"key": Value::String(key).to_string(), "payload": ""}));
    }
    records.push(']');
    let records = js.parse(js.string(&records))?;
    let metadata = js.parse(js.string(&Value::Array(metadata).to_string()))?;
    Ok(Some((records, metadata)))
}

fn frame(line: &str) -> Option<(String, String, String)> {
    if line.contains(crate::js_json_utf16::MARKER) || line.contains("\\ue000") {
        return None;
    }
    let envelope: Value = serde_json::from_str(line).ok()?;
    let id = envelope.get("eventId")?;
    if !event_envelope(&envelope) {
        return None;
    }
    let raw = envelope.get("payloadJson")?.as_str()?;
    let event: Value = serde_json::from_str(&crate::js_json_utf16::encode(raw)).ok()?;
    if !valid_event_fields(&event, id) {
        return None;
    }
    let date = event.get("occurredAt")?.as_str()?;
    if date.is_empty() {
        return None;
    }
    Some((raw.to_owned(), id.as_str()?.to_owned(), date.to_owned()))
}
