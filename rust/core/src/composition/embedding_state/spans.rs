//! Local, backend-free batch spans share one ordered event list with the
//! enclosing embedding call and any provider attempts. The host provides only
//! entropy, clock readings, scope sequence and callback handles.
use super::super::embedding_observation::{end_fields, start_fields};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct LocalSpans {
    next: u64,
    active: HashMap<u64, Batch>,
    events: Vec<Value>,
}

struct Batch {
    facts: Value,
    correlation: Value,
    start: f64,
}

fn identifier(input: &Value, field: &str) -> Option<String> {
    crate::leaf::identifier::random_draw(input.get(field)?.as_str()?, false, 1)
}

impl LocalSpans {
    pub(super) fn push(&mut self, event: Value) -> Value {
        self.events.push(event);
        Value::Null
    }

    pub(super) fn packet(&mut self, resource: Value) -> Value {
        if self.events.is_empty() {
            return Value::Null;
        }
        for event in &mut self.events {
            if let Some(fields) = event.as_object_mut() {
                fields.insert("resource".into(), resource.clone());
            }
        }
        Value::String(crate::js_json_utf16::escape_embedded_json(self.drain().to_string()))
    }

    pub(super) fn drain(&mut self) -> Value {
        Value::Array(std::mem::take(&mut self.events))
    }

    pub(super) fn open(&mut self, mut input: Value) -> Value {
        self.next += 1;
        let parent = input.get("parent");
        let correlation = json!({
            "traceId": parent.and_then(|p| p.get("traceId")), "spanId": identifier(&input, "spanDraw"),
            "parentSpanId": parent.and_then(|p| p.get("spanId")), "runId": parent.and_then(|p| p.get("runId")),
            "modelCallId": parent.and_then(|p| p.get("modelCallId"))
        });
        let facts = input.get_mut("facts").map(Value::take).unwrap_or_default();
        let data = start_fields(Some("batch"), &facts);
        let batch = Batch {
            facts,
            correlation,
            start: input.get("time").and_then(Value::as_f64).unwrap_or(f64::NAN),
        };
        self.events.push(event("start", data, input, batch.correlation.clone()));
        let reply = json!([self.next, batch.correlation]);
        self.active.insert(self.next, batch);
        reply
    }

    pub(super) fn close(&mut self, input: Value) -> Value {
        let Some(batch) = input
            .get("slot")
            .and_then(Value::as_u64)
            .and_then(|slot| self.active.remove(&slot))
        else {
            return Value::Null;
        };
        let terminal = input.get("terminal").unwrap_or(&Value::Null);
        let success =
            terminal.get("status").and_then(Value::as_str) == Some("success") && terminal.get("error").is_none();
        let elapsed = input.get("time").and_then(Value::as_f64).unwrap_or(f64::NAN) - batch.start;
        let data = end_fields(Some("batch"), &batch.facts, terminal, elapsed);
        let event = event("end", data, input, batch.correlation);
        if success { self.push(event) } else { event }
    }
}

// Move terminal payloads and stamp fields directly into the queue. The
// live batch retains its correlation until the terminal event is produced.
fn event(phase: &str, data: Value, mut input: Value, correlation: Value) -> Value {
    let id = identifier(&input, "eventDraw");
    let mut take = |key: &str| input.get_mut(key).map(Value::take).unwrap_or_default();
    Value::Object(serde_json::Map::from_iter([
        ("schemaVersion".into(), 1.into()),
        ("eventId".into(), json!(id)),
        ("sequence".into(), take("sequence")),
        ("name".into(), "sdk.embedding.batch".into()),
        ("phase".into(), phase.into()),
        ("occurredAt".into(), take("occurredAt")),
        ("monotonicMs".into(), take("monotonicMs")),
        ("priority".into(), "critical".into()),
        ("correlation".into(), correlation),
        ("data".into(), data),
    ]))
}
