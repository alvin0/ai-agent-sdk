use super::{Journal, Js, JsResult};
use crate::js_glue::node_observation::iso_date;
use crate::observability::companion::storage::journal::valid_event_fields;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::rc::Rc;

pub(super) struct CapturedBatch<J: Js> {
    pub id: J::Value,
    pub events: Vec<Rc<Event>>,
    pub ids: Vec<String>,
    pub hash: String,
}

pub(super) struct Event {
    pub id: String,
    pub payload: String,
    pub hash: String,
    pub critical: bool,
}

impl Event {
    pub fn line(&self) -> String {
        let envelope = serde_json::json!({
            "schemaVersion": 1, "eventId": self.id, "payloadJson": self.payload, "sha256": self.hash
        });
        format!("{envelope}\n")
    }
}

// These are already the actual UTF-8 bytes produced by JSON.stringify. In
// particular a literal private-use marker is not an internal UTF-16 escape.
fn digest(payload: &str) -> String {
    format!("{:x}", Sha256::digest(payload.as_bytes()))
}

impl<J: Js> Journal<J> {
    pub(super) fn capture_event(&self, event: J::Value) -> JsResult<J, Rc<Event>> {
        let js = self.js;
        let payload = js.call(&js.global_value("JSON")?, "stringify", &[event])?;
        self.decode_event(payload, &mut String::new())
    }

    fn decode_event(&self, encoded: J::Value, last_date: &mut String) -> JsResult<J, Rc<Event>> {
        let js = self.js;
        let invalid = || self.failure("corrupt", "invalid journal event", None);
        let Some(payload) = js.text(&encoded) else {
            js.parse(encoded)?;
            return Err(invalid());
        };
        self.decode_payload(payload, last_date)
    }

    fn decode_payload(&self, payload: String, last_date: &mut String) -> JsResult<J, Rc<Event>> {
        let js = self.js;
        let invalid = || self.failure("corrupt", "invalid journal event", None);
        let event: Value = serde_json::from_str(&crate::js_json_utf16::encode(&payload)).map_err(|_| invalid())?;
        let id = event.get("eventId").ok_or_else(invalid)?;
        if !valid_event_fields(&event, id) {
            return Err(invalid());
        }
        let date = event.get("occurredAt").and_then(Value::as_str).ok_or_else(invalid)?;
        if date.is_empty() || date != last_date {
            if !js.truthy(&iso_date(js, &js.string(date))?) {
                return Err(invalid());
            }
            date.clone_into(last_date);
        }
        Ok(Rc::new(Event {
            id: id.as_str().ok_or_else(invalid)?.to_owned(),
            critical: event.get("priority").and_then(Value::as_str) == Some("critical"),
            hash: digest(&payload),
            payload,
        }))
    }

    pub(super) fn capture_batch(&self, batch: &J::Value) -> JsResult<J, CapturedBatch<J>> {
        let js = self.js;
        let id = js.get(batch, "batchId")?;
        let source = js.get(batch, "events")?;
        // Each event must be serialized as a root value (toJSON receives "").
        // Map's index and array are ignored as replacer and indentation.
        let stringify = js.get(&js.global_value("JSON")?, "stringify")?;
        let array = js.get(&js.global_value("Array")?, "prototype")?;
        let payloads = js.invoke(&js.get(&array, "map")?, &source, &[stringify])?;
        let mut last_date = String::new();
        // JSON.stringify always escapes literal line feeds in strings.
        // Empty fields (holes or undefined) use the original JS error path.
        let joined = js.call(&payloads, "join", &[js.string("\n")])?;
        let data = js.text(&joined).unwrap_or_default();
        let events = if data.split('\n').any(str::is_empty) {
            js.elements(&payloads)?
                .into_iter()
                .map(|payload| self.decode_event(payload, &mut last_date))
                .collect::<JsResult<J, Vec<_>>>()?
        } else {
            data.split('\n')
                .map(|payload| self.decode_payload(payload.to_owned(), &mut last_date))
                .collect::<JsResult<J, Vec<_>>>()?
        };
        let ids = events.iter().map(|event| event.id.clone()).collect();
        let hashes = events.iter().map(|event| &event.hash).collect::<Vec<_>>();
        let encoded = serde_json::to_string(&hashes).map_err(|_| js.error("Error", "Invalid journal hashes"))?;
        Ok(CapturedBatch {
            id,
            events,
            ids,
            hash: digest(&encoded),
        })
    }

    pub(super) fn capture_acknowledgments(&self, ids: J::Value) -> JsResult<J, Vec<String>> {
        let js = self.js;
        let error = || js.error("TypeError", "journal acknowledgments require valid event IDs");
        let array = js.global_value("Array")?;
        if !js.truthy(&js.call(&array, "isArray", std::slice::from_ref(&ids))?) {
            return Err(error());
        }
        let captured = js.call(&array, "from", &[ids])?;
        let valid = self.policy("journal.acknowledgments", captured.clone())?;
        if !js.truthy(&valid) {
            return Err(error());
        }
        self.event_ids(&captured)
    }
}
