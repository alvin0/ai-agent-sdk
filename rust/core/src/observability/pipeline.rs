//! Ordered observation storage. Only receipts and explicitly requested views leave the queue.
mod delivery;
mod health;

use super::{bus, capture};
use crate::{
    delivery::InvalidDeliveryBudget, io::bridge::policy::Fault, js_json_utf16,
    leaf::observation_queue::ObservationQueue, observation::local,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

pub struct Pipeline {
    queue: ObservationQueue,
    records: BTreeMap<u64, Value>,
    pending: Vec<(Value, f64, bool)>,
    max_events: f64,
    max_bytes: f64,
    max_queue_bytes: f64,
    content: String,
    counters: Value,
    reported: HashSet<String>,
    closing: bool,
    closed: bool,
    paused: HashMap<String, delivery::Pause>,
}

type Outcome = Result<Value, Fault>;

fn invalid() -> Fault {
    Fault::new("TypeError", "Invalid observation packet")
}

fn field<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}

impl Pipeline {
    pub fn new(events: f64, bytes: f64, items: f64, batch: f64) -> Result<Self, InvalidDeliveryBudget> {
        Ok(Self {
            queue: ObservationQueue::new(events, bytes, items, batch)?,
            records: BTreeMap::new(),
            pending: Vec::new(),
            max_events: items,
            max_bytes: batch,
            max_queue_bytes: bytes,
            content: "none".into(),
            counters: health::counters(),
            reported: HashSet::new(),
            closing: false,
            closed: false,
            paused: HashMap::new(),
        })
    }

    pub fn binding(&mut self, operation: &str, packet: &str) -> serde_json::Result<String> {
        let Some(command) = operation.strip_prefix("bus.") else {
            return self.queue.binding(operation, packet);
        };
        let input = js_json_utf16::from_host(packet)?;
        let result = self.command(command, input);
        Ok(js_json_utf16::decode_with(serde_json::to_string(&result)?, true))
    }

    fn command(&mut self, command: &str, mut input: Value) -> Outcome {
        match command {
            "configure" => {
                self.content = field(&input, "content").as_str().ok_or_else(invalid)?.into();
                Ok(json!(
                    field(&input, "processors") == 0 && field(&input, "redactors") == 0
                ))
            }
            "capture" => {
                let event = input.get_mut("event").ok_or_else(invalid)?.take();
                let event = local::project(event).ok_or_else(invalid)?;
                self.capture(&event, field(&input, "ids").clone())
            }
            "prepared" => {
                let event = input.get_mut("event").ok_or_else(invalid)?.take();
                let size = field(&input, "bytes").as_f64().ok_or_else(invalid)?;
                self.enqueue(event, field(&input, "ids"), (size, field(&input, "protected") == true))
            }
            "register" => {
                let (event, bytes, protected) = self.pending.pop().ok_or_else(invalid)?;
                if input.is_null() {
                    return Ok(Value::Null);
                }
                self.insert(event, &input, (bytes, protected))
            }
            "stage" => self
                .records
                .get(&input.as_u64().ok_or_else(invalid)?)
                .cloned()
                .ok_or_else(invalid),
            "stageFailure" => self.stage_failure(&input),
            "rejected" => Ok(capture::rejected(
                field(&input, "id"),
                if self.closing { "closed" } else { "processor-failed" },
            )),
            "closing" => {
                self.closing = true;
                self.queue.dispatch("ids", &Value::Null)
            }
            "closed" => {
                self.closed = true;
                self.records.clear();
                Ok(Value::Null)
            }
            "health" => self.health(),
            "failure" => self.failure(&input),
            "reserveFailure" => Ok(json!(
                !self.closing && self.reported.insert(input.as_str().ok_or_else(invalid)?.to_owned())
            )),
            "publishFailure" => self.publish_failure(&input),
            "checkpoint" => self.checkpoint(&input),
            _ => self.delivery(command, input),
        }
    }

    pub fn capture(&mut self, event: &Value, ids: Value) -> Outcome {
        if self.closing {
            return Ok(json!({"receipt":capture::rejected(field(event,"eventId"), "closed")}));
        }
        let Ok(event) = local::sanitize(event, &self.content, "sanitizeEvent") else {
            return Ok(json!({"inspect":event}));
        };
        let bytes = u32::try_from(local::bytes(&event)).map_err(|_| invalid())?;
        self.enqueue(event, &ids, (f64::from(bytes), false))
    }

    fn enqueue(&mut self, event: Value, ids: &Value, (bytes, protected): (f64, bool)) -> Outcome {
        let id = field(&event, "eventId");
        let mut retired = Vec::new();
        let retained = ids == true || ids.as_array().is_some_and(|rows| !rows.is_empty());
        if bytes > self.max_bytes
            || bytes > self.max_queue_bytes
            || (retained && !self.admit(bytes, protected, &mut retired)?)
        {
            if !protected {
                self.reject_critical(&event)?;
                self.set(
                    "lastFailure",
                    json!({"type":"RangeError","message":"observation queue capacity exhausted"}),
                )?;
            }
            return Ok(json!({"receipt":capture::rejected(id,"capacity"),"retired":retired,
                "notify": !protected, "drain": !protected}));
        }
        // Reading exporter ids can re-enter capture. The outer admission already succeeded.
        if ids == true {
            self.pending.push((event, bytes, protected));
            return Ok(json!({"register":true, "retired":retired}));
        }
        let mut result = self.insert(event, ids, (bytes, protected))?;
        if !retired.is_empty() {
            result
                .as_object_mut()
                .ok_or_else(invalid)?
                .insert("retired".into(), json!(retired));
        }
        Ok(result)
    }

    fn insert(&mut self, event: Value, ids: &Value, (bytes, protected): (f64, bool)) -> Outcome {
        let id = field(&event, "eventId");
        self.increment("accepted")?;
        let receipt = bus::receipt(&json!({"eventId":id,"status":"accepted","boundary":"none"}));
        if !ids.as_array().is_some_and(|rows| !rows.is_empty()) {
            return Ok(json!({"receipt":receipt,"notify":true}));
        }
        let key = self.queue.dispatch(
            "add",
            &json!({"eventId":id, "bytes":bytes,
            "priority":event.get("priority"), "sequence":event.get("sequence"),
            "runId":event.pointer("/correlation/runId"), "pending":ids}),
        )?;
        let key = key.as_u64().ok_or_else(invalid)?;
        self.records.insert(key, event);
        if protected {
            return Ok(json!({"receipt":receipt, "notify":true}));
        }
        let drain = !self.paused.is_empty() || self.ready(ids, false)?;
        Ok(json!({"key":key,"receipt":receipt,"notify":true,"drain":drain}))
    }

    fn admit(&mut self, bytes: f64, protected: bool, retired: &mut Vec<u64>) -> Result<bool, Fault> {
        loop {
            let action = self.queue.dispatch("admission", &json!(bytes))?;
            let Some(key) = action.as_u64() else {
                return Ok(action == true);
            };
            let event = self.records.remove(&key).ok_or_else(invalid)?;
            self.queue.dispatch("delete", &action)?;
            retired.push(key);
            if protected {
                continue;
            }
            self.increment(match field(&event, "priority").as_str() {
                Some("verbose") => "droppedVerbose",
                _ => "droppedNormal",
            })?;
        }
    }

    fn stage_failure(&mut self, input: &Value) -> Outcome {
        let key = field(input, "key");
        let settled = self.queue.dispatch("settle", &json!([key, input.get("id")]))? == true;
        let required = field(input, "requirement") == "required";
        if required || settled {
            self.queue.dispatch("delete", key)?;
            self.records.remove(&key.as_u64().ok_or_else(invalid)?);
        }
        if required {
            self.reject_critical(input)?;
            return Ok(
                json!({"retire":true, "receipt":capture::rejected(field(input,"eventId"),"exporter-unavailable")}),
            );
        }
        Ok(json!({"retire":settled}))
    }

    fn checkpoint(&mut self, input: &Value) -> Outcome {
        let receipt = field(input, "receipt");
        let id = field(receipt, "eventId");
        if field(receipt, "status") != "accepted" || field(input, "mode") == "operational" {
            return Ok(json!({"receipt":receipt}));
        }
        if let Some(boundary) = input.get("boundary") {
            return Ok(
                json!({"receipt":super::checkpoint_receipt(id.as_str().ok_or_else(invalid)?,boundary.as_str())}),
            );
        }
        let targets = self.queue.dispatch("checkpoint", id)?;
        if targets.is_null() {
            return Ok(json!({"receipt":super::checkpoint_receipt(id.as_str().ok_or_else(invalid)?,None)}));
        }
        Ok(json!({"targets":targets}))
    }
}

#[cfg(test)]
mod tests;
