//! Local, backend-free batch spans share one ordered event list with the
//! enclosing embedding call and any provider attempts. The host provides only
//! entropy, clock readings, scope sequence and callback handles.
use super::super::embedding_observation::{end_fields, start_fields};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct LocalSpans {
    next: u64,
    active: HashMap<u64, Span>,
    events: Vec<Value>,
}

struct Span {
    kind: &'static str,
    facts: Value,
    correlation: Value,
    start: f64,
}

fn identifier(input: &Value, field: &str) -> Option<String> {
    crate::leaf::identifier::random_draw(input.get(field)?.as_str()?, "hex", 1)
}

impl LocalSpans {
    fn push(&mut self, event: Value) -> Value {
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

    fn drain(&mut self) -> Value {
        Value::Array(std::mem::take(&mut self.events))
    }

    pub(super) fn open(&mut self, mut input: Value, kind: &'static str) -> Value {
        self.next += 1;
        let correlation = if let Some(parent) = input.get("parent") {
            json!({
                "traceId": parent.get("traceId"), "spanId": identifier(&input, "spanDraw"),
                "parentSpanId": parent.get("spanId"), "runId": parent.get("runId"),
                "modelCallId": parent.get("modelCallId")
            })
        } else {
            json!({
                "traceId": identifier(&input, "traceDraw"), "spanId": identifier(&input, "spanDraw"),
                "parentSpanId": null, "runId": identifier(&input, "runDraw"),
                "modelCallId": identifier(&input, "callDraw")
            })
        };
        let facts = input.get_mut("facts").map(Value::take).unwrap_or_default();
        let data = start_fields(Some(kind), &facts);
        let span = Span {
            kind,
            facts,
            correlation,
            start: input.get("time").and_then(Value::as_f64).unwrap_or(f64::NAN),
        };
        self.events.push(span.event("start", data, input));
        let reply = json!([self.next, span.correlation]);
        self.active.insert(self.next, span);
        reply
    }

    pub(super) fn close(&mut self, input: Value) -> Value {
        let Some(span) = input
            .get("slot")
            .and_then(Value::as_u64)
            .and_then(|slot| self.active.remove(&slot))
        else {
            return Value::Null;
        };
        let terminal = input.get("terminal").unwrap_or(&Value::Null);
        let success =
            terminal.get("status").and_then(Value::as_str) == Some("success") && terminal.get("error").is_none();
        let elapsed = input.get("time").and_then(Value::as_f64).unwrap_or(f64::NAN) - span.start;
        let data = end_fields(Some(span.kind), &span.facts, terminal, elapsed);
        let event = span.event("end", data, input);
        if success { self.push(event) } else { event }
    }
}

// Move terminal payloads and stamp fields directly into the queue. The
// live batch retains its correlation until the terminal event is produced.
impl Span {
    fn event(&self, phase: &str, data: Value, mut input: Value) -> Value {
        let id = identifier(&input, "eventDraw");
        let mut take = |key: &str| input.get_mut(key).map(Value::take).unwrap_or_default();
        Value::Object(serde_json::Map::from_iter([
            ("schemaVersion".into(), 1.into()),
            ("eventId".into(), json!(id)),
            ("sequence".into(), take("sequence")),
            ("name".into(), format!("sdk.embedding.{}", self.kind).into()),
            ("phase".into(), phase.into()),
            ("occurredAt".into(), take("occurredAt")),
            ("monotonicMs".into(), take("monotonicMs")),
            ("priority".into(), "critical".into()),
            ("correlation".into(), self.correlation.clone()),
            ("data".into(), data),
        ]))
    }
}
