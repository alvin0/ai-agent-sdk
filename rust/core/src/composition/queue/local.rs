//! Operational observation without exporters. Both paths share the queue and its close state.
use super::{InvalidDeliveryBudget, Queue};
use crate::{
    composition::observation_port::{Admission, checkpoint},
    delivery::DiagnosticRingBudget,
    js_json_utf16,
    observation::local::prepare,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Config {
    max_events: f64,
    max_bytes: f64,
    content: String,
    envelope: u32,
    resource: Value,
}

// Diagnostics are read as a whole. Keep each sanitized event in its wire form
// instead of retaining a map and allocation for every field until eviction.
#[derive(Serialize)]
#[serde(untagged)]
enum Stored {
    Reference(u64),
    Event(Box<serde_json::value::RawValue>),
}

pub(super) struct Local {
    config: Config,
    budget: DiagnosticRingBudget,
    events: VecDeque<Stored>,
    next: u64,
    retired: u64,
}

impl Local {
    fn record(&mut self, event: Stored, bytes: f64) -> Result<bool, InvalidDeliveryBudget> {
        let count = self.budget.record(bytes)?;
        if count < 0 {
            return Ok(false);
        }
        for _ in 0..count {
            let removed = self.events.pop_front().ok_or(InvalidDeliveryBudget)?;
            if let Stored::Reference(id) = removed {
                self.retired = id;
            }
        }
        self.events.push_back(event);
        Ok(true)
    }

    fn snapshot(&self) -> Value {
        let [bytes, evicted_events, evicted_bytes] = self.budget.counters();
        let slots: Vec<_> = (0..self.events.len())
            .map(|i| evicted_events + u32::try_from(i).map_or(f64::INFINITY, f64::from))
            .collect();
        json!({"events":self.events,"slots":slots,"retainedEvents":self.events.len(),"retainedBytes":bytes,
            "evictedEvents":evicted_events,"evictedBytes":evicted_bytes})
    }
}

impl Queue {
    pub(super) fn initialize_local(&mut self, input: &Value) -> Result<Value, InvalidDeliveryBudget> {
        let config: Config = serde_json::from_value(input.clone()).map_err(|_| InvalidDeliveryBudget)?;
        if self.retain || self.closed || self.local.is_some() || !matches!(config.content.as_str(), "none" | "metadata")
        {
            return Err(InvalidDeliveryBudget);
        }
        let budget = DiagnosticRingBudget::new(config.max_events, config.max_bytes)?;
        self.local = Some(Box::new(Local {
            config,
            budget,
            events: VecDeque::new(),
            next: 0,
            retired: 0,
        }));
        Ok(Value::Null)
    }

    fn ring(&mut self) -> Result<&mut Local, InvalidDeliveryBudget> {
        self.local.as_deref_mut().ok_or(InvalidDeliveryBudget)
    }

    pub(super) fn local_snapshot(&mut self) -> Result<Value, InvalidDeliveryBudget> {
        Ok(self.ring()?.snapshot())
    }

    pub(super) fn local_reference(&mut self, input: &Value) -> Result<Value, InvalidDeliveryBudget> {
        let ring = self.ring()?;
        let id = ring
            .next
            .checked_add(1)
            .filter(|n| *n <= 9_007_199_254_740_991)
            .ok_or(InvalidDeliveryBudget)?;
        let accepted = ring.record(Stored::Reference(id), input.as_f64().ok_or(InvalidDeliveryBudget)?)?;
        if accepted {
            ring.next = id;
        }
        Ok(json!([accepted.then_some(id), ring.retired]))
    }

    /// An empty response means the entire packet needs descriptor-aware capture.
    /// Complete privacy processing before mutating either budget.
    pub fn capture_local(&mut self, packet: &str) -> Result<String, InvalidDeliveryBudget> {
        let config = &self.ring()?.config;
        let Ok(events) = serde_json::from_str::<Vec<Value>>(&js_json_utf16::encode(packet)) else {
            return Ok(String::new());
        };
        let Some(batch) = events
            .iter()
            .map(|event| prepare(event, &config.content, &config.resource))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(String::new());
        };
        let receipts = batch
            .into_iter()
            .map(|(event, size)| self.local_receipt(event, size))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(js_json_utf16::decode_with(Value::Array(receipts).to_string(), true))
    }

    fn local_receipt(&mut self, event: Value, size: usize) -> Result<Value, InvalidDeliveryBudget> {
        let id = event.get("eventId").cloned().ok_or(InvalidDeliveryBudget)?;
        let length = u32::try_from(size).map_err(|_| InvalidDeliveryBudget)?;
        let admission = if self.closed {
            json!({"status":"closed","reason":"closed"})
        } else {
            self.begin_admission(&json!({"kind":"event","id":id,
                "runId":event.pointer("/correlation/runId"),"sequence":event.get("sequence"),
                "priority":event.get("priority"),"bytes":length,
                "envelope":self.local.as_ref().ok_or(InvalidDeliveryBudget)?.config.envelope}))?
        };
        let status = admission
            .get("status")
            .and_then(Value::as_str)
            .ok_or(InvalidDeliveryBudget)?;
        if status == "accepted" {
            let encoded = serde_json::value::to_raw_value(&event).map_err(|_| InvalidDeliveryBudget)?;
            self.ring()?.record(Stored::Event(encoded), f64::from(length))?;
        }
        let result = checkpoint(
            false,
            true,
            Admission {
                status,
                reason: "",
                has_entry: admission.get("entry").is_some(),
            },
        );
        let receipt = result.receipt(false, false).ok_or(InvalidDeliveryBudget)?;
        let mut out = json!({"eventId":id,"status":receipt.status,"durable":receipt.durable,"boundary":"none"});
        if let Some(reason) = receipt.reason {
            out.as_object_mut()
                .ok_or(InvalidDeliveryBudget)?
                .insert("reason".into(), json!(reason));
        }
        Ok(out)
    }
}
