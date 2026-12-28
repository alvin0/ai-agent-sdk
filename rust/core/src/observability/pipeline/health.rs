use super::{Outcome, Pipeline, capture, field, invalid};
use crate::io::bridge::policy::Fault;
use serde_json::{Value, json};

pub(super) fn counters() -> Value {
    json!({"accepted":0,"exported":0,"droppedVerbose":0,"droppedNormal":0,"criticalRejected":0,
        "processorFailures":0,"exporterFailures":0,"flushTimeouts":0,"requiredFailure":false})
}

impl Pipeline {
    pub(super) fn health(&mut self) -> Outcome {
        let events = self.queue.dispatch("size", &Value::Null)?;
        let bytes = self.queue.dispatch("bytes", &Value::Null)?;
        Ok(capture::snapshot(
            &json!({"closed":self.closed,"events":events,"bytes":bytes,"counters":self.counters}),
        ))
    }

    pub(super) fn set(&mut self, name: &str, value: Value) -> Result<(), Fault> {
        self.counters
            .as_object_mut()
            .ok_or_else(invalid)?
            .insert(name.into(), value);
        Ok(())
    }

    pub(super) fn increment(&mut self, name: &str) -> Result<(), Fault> {
        let counter = field(&self.counters, name).as_u64().ok_or_else(invalid)?;
        self.set(name, json!(counter.saturating_add(1)))
    }

    pub(super) fn reject_critical(&mut self, event: &Value) -> Result<(), Fault> {
        if field(event, "priority") == "critical" {
            self.increment("criticalRejected")?;
        }
        Ok(())
    }

    pub(super) fn publish_failure(&mut self, input: &Value) -> Outcome {
        let event = json!({"schemaVersion":1,"eventId":input.get("id"),"sequence":input.get("sequence"),
            "name":"sdk.observer.failure","phase":"point","occurredAt":input.get("at"),
            "monotonicMs":input.get("clock"),"priority":"critical","resource":input.get("resource"),
            "correlation":input.get("correlation"),"data":{"observerId":input.get("key"),
            "failureKind":"contained","count":1,"error":input.get("error")}});
        if field(input, "direct") != true {
            return Ok(json!({"inspect":event, "protected":true}));
        }
        let event =
            crate::observation::local::sanitize(&event, &self.content, "sanitizeEvent").map_err(|_| invalid())?;
        let bytes = u32::try_from(crate::observation::local::bytes(&event)).map_err(|_| invalid())?;
        self.enqueue(event, field(input, "ids"), (f64::from(bytes), true))
    }

    pub(super) fn failure(&mut self, input: &Value) -> Outcome {
        let counter = match field(input, "kind").as_str() {
            Some("exporter") => {
                if field(input, "requirement") == "required" {
                    self.set("requiredFailure", Value::Bool(true))?;
                }
                "exporterFailures"
            }
            Some("timeout") => "flushTimeouts",
            Some("processor" | "span") => "processorFailures",
            _ => return Err(invalid()),
        };
        self.increment(counter)?;
        self.set("lastFailure", field(input, "error").clone())?;
        Ok(Value::Null)
    }
}
