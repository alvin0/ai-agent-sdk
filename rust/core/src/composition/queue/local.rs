//! Runtime observation. Diagnostics and delivery share the queue and its close state.
mod defer;

use super::{Entry, InvalidDeliveryBudget, Kind, Queue, Reservation, Slot};
use crate::{
    composition::observation_port::{Admission, checkpoint},
    delivery::DiagnosticRingBudget,
    js_json_utf16,
    observation::local::prepare,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

type Record = Arc<serde_json::value::RawValue>;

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
    Event(Record),
}

pub(super) struct Local {
    config: Config,
    staging: bool,
    pending: Vec<Value>,
    budget: DiagnosticRingBudget,
    events: VecDeque<Stored>,
    next: u64,
    retired: u64,
    queued: HashMap<u64, (Record, u32, Option<f64>)>,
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
        if self.closed || self.local.is_some() || !matches!(config.content.as_str(), "none" | "metadata") {
            return Err(InvalidDeliveryBudget);
        }
        let budget = DiagnosticRingBudget::new(config.max_events, config.max_bytes)?;
        self.local = Some(Box::new(Local {
            staging: config.max_events >= 16.0 && config.max_bytes >= 1_048_576.0,
            pending: Vec::new(),
            config,
            budget,
            events: VecDeque::new(),
            next: 0,
            retired: 0,
            queued: HashMap::new(),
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
        let retain = self.retain;
        let Ok(mut events) = serde_json::from_str::<Vec<Value>>(&js_json_utf16::encode(packet)) else {
            return Ok(String::new());
        };
        if let Some(rows) = self.defer(&mut events)? {
            return Ok(js_json_utf16::decode_with(Value::Array(rows).to_string(), true));
        }
        self.commit_records()?;
        let config = &self.ring()?.config;
        let Some(batch) = events
            .into_iter()
            .map(|event| {
                let event = crate::observation::local::project(event)?;
                // Log eviction reports integration evidence from host descriptors.
                if retain && event.get("name").is_some_and(|name| name == "sdk.log") {
                    return None;
                }
                prepare(&event, &config.content, &config.resource)
            })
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

    /// Accept an event without taking ownership of its fields.
    pub fn capture_record(&mut self, event: &Value) -> Result<String, InvalidDeliveryBudget> {
        self.capture_owned(event.clone())
    }

    /// Move a session ticket directly into the staging page if its privacy check succeeds.
    pub(crate) fn capture_owned(&mut self, mut event: Value) -> Result<String, InvalidDeliveryBudget> {
        if let Some(mut rows) = self.defer(std::slice::from_mut(&mut event))? {
            return Ok(rows.pop().ok_or(InvalidDeliveryBudget)?.to_string());
        }
        self.commit_records()?;
        let config = &self.ring()?.config;
        let (event, size) = prepare(&event, &config.content, &config.resource).ok_or(InvalidDeliveryBudget)?;
        let receipt = self.local_receipt(event, size)?;
        Ok(js_json_utf16::decode_with(receipt.to_string(), true))
    }

    // A diagnostic ring with no exporter cannot have outstanding deliveries
    // or evict a queue entry. It still shares the identity and byte limits.
    fn diagnostics_only(
        &mut self,
        event: &Value,
        length: u32,
        encoded: Record,
    ) -> Result<&'static str, InvalidDeliveryBudget> {
        let id = event.get("eventId").ok_or(InvalidDeliveryBudget)?;
        let envelope = self.ring()?.config.envelope;
        let slot = self.reserve(Reservation {
            source: event,
            kind: Kind::Event,
            id: id.as_str().ok_or(InvalidDeliveryBudget)?,
            bytes: Some(f64::from(length)),
            envelope: Some(f64::from(envelope)),
        })?;
        match slot {
            Slot::Existing(_) => Ok("existing"),
            Slot::Rejected => Ok("rejected"),
            Slot::New(ordinal) => {
                self.accept(Entry::local(event, ordinal, length).ok_or(InvalidDeliveryBudget)?);
                self.ring()?.record(Stored::Event(encoded), f64::from(length))?;
                Ok("accepted")
            }
        }
    }

    fn local_receipt(&mut self, event: Value, size: usize) -> Result<Value, InvalidDeliveryBudget> {
        let id = event.get("eventId").cloned().ok_or(InvalidDeliveryBudget)?;
        let length = u32::try_from(size).map_err(|_| InvalidDeliveryBudget)?;
        if !self.closed && !self.retain {
            let status = self.diagnostics_only(&event, length, encode(&event)?)?;
            return receipt(&id, status, status != "rejected");
        }
        let mut evicted = Vec::new();
        let mut admission = if self.closed {
            json!({"status":"closed","reason":"closed"})
        } else {
            self.begin_admission(&json!({"kind":"event","id":id,
                "runId":event.pointer("/correlation/runId"),"sequence":event.get("sequence"),
                "priority":event.get("priority"),"bytes":length,
                "envelope":self.local.as_ref().ok_or(InvalidDeliveryBudget)?.config.envelope}))?
        };
        while let Some(key) = admission.get("evict") {
            evicted.push(key.clone());
            let entry = admission.get_mut("entry").ok_or(InvalidDeliveryBudget)?.take();
            admission = self.insert(&entry)?;
            admission
                .as_object_mut()
                .ok_or(InvalidDeliveryBudget)?
                .insert("entry".into(), entry);
        }
        let status = admission
            .get("status")
            .and_then(Value::as_str)
            .ok_or(InvalidDeliveryBudget)?;
        if status == "accepted" {
            self.record(encode(&event)?, length, &admission)?;
        }
        let out = receipt(&id, status, admission.get("entry").is_some())?;
        if self.retain {
            let backlog = self.work.immediate_backlog(&self.budget, self.closed);
            return Ok(
                json!({"receipt":out, "evicted":evicted, "eventId":id, "admission":admission,
                "backlog":backlog}),
            );
        }
        Ok(out)
    }

    fn record(&mut self, encoded: Record, bytes: u32, admission: &Value) -> Result<(), InvalidDeliveryBudget> {
        let retain = self.retain;
        let ring = self.ring()?;
        let recorded = ring.record(Stored::Event(encoded.clone()), f64::from(bytes))?;
        if retain {
            let id = admission
                .pointer("/entry/ordinal")
                .and_then(Value::as_u64)
                .ok_or(InvalidDeliveryBudget)?;
            let slot = recorded.then(|| {
                ring.budget.counters().get(1).copied().unwrap_or_default()
                    + u32::try_from(ring.events.len()).map_or(f64::INFINITY, f64::from)
                    - 1.0
            });
            ring.queued.insert(id, (encoded, bytes, slot));
        }
        Ok(())
    }

    pub(super) fn release_local(&mut self, id: u64) {
        if let Some(local) = &mut self.local {
            local.queued.remove(&id);
        }
    }

    pub(super) fn publish_local(&self, result: &mut Value) -> Result<(), InvalidDeliveryBudget> {
        let Some(local) = &self.local else { return Ok(()) };
        let [_, first, _] = local.budget.counters();
        for batch in result
            .get_mut("batches")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let events = batch
                .get_mut("events")
                .and_then(Value::as_array_mut)
                .ok_or(InvalidDeliveryBudget)?;
            for id in events {
                *id = match id.as_u64().and_then(|key| local.queued.get(&key)) {
                    Some((event, bytes, slot)) => json!([event, bytes, slot.filter(|n| *n >= first)]),
                    None => continue,
                };
            }
            batch
                .as_object_mut()
                .ok_or(InvalidDeliveryBudget)?
                .insert("first".into(), json!(first));
        }
        Ok(())
    }
}

fn encode(event: &Value) -> Result<Record, InvalidDeliveryBudget> {
    serde_json::value::to_raw_value(event)
        .map(Into::into)
        .map_err(|_| InvalidDeliveryBudget)
}

fn receipt(id: &Value, status: &str, has_entry: bool) -> Result<Value, InvalidDeliveryBudget> {
    let result = checkpoint(
        false,
        true,
        Admission {
            status,
            reason: "",
            has_entry,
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
