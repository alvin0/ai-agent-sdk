use super::embedding_registry;
mod spans;
use crate::embedding::manager::HandleCache;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub struct EmbeddingState {
    sequence: u32,
    topology: Value,
    listeners: Vec<u32>,
    handles: HandleCache,
    caching: bool,
    keys: HashMap<String, u32>,
    slots: HashMap<u32, String>,
    ended: BTreeSet<u32>,
    attempts: u32,
    spent: f64,
    batch_slots: HashMap<String, u32>,
    batch_keys: HashMap<u32, String>,
    active_batches: Vec<u32>,
    succeeded: BTreeSet<u32>,
    disposed: bool,
    local: spans::LocalSpans,
}

impl EmbeddingState {
    pub fn new(capacity: u32) -> Self {
        Self {
            handles: HandleCache::new(capacity),
            caching: capacity != 0,
            ..Self::default()
        }
    }

    pub fn binding(&mut self, operation: &str, input: &str) -> serde_json::Result<String> {
        let value = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
        let reply = serde_json::to_string(&self.apply(operation, value))?;
        Ok(crate::js_json_utf16::decode_with(reply, true))
    }

    pub fn apply(&mut self, operation: &str, input: Value) -> Value {
        match operation {
            "localCallStart" => self.local.open(input, "call"),
            "localBatchStart" => self.local.open(input, "batch"),
            "localSpanEnd" => self.local.close(input),
            "localPacket" => self.local.packet(input),
            "allocate" => {
                self.sequence += 1;
                json!(self.sequence)
            }
            "topology" | "publish" | "resolve" | "routes" | "subscribe" | "unsubscribe" | "registered" | "hasRoute" => {
                self.registry(operation, input)
            }
            "size" => json!(self.keys.len()),
            "find" => self.find(&input),
            "remember" => self.remember(&input),
            "clear" => {
                self.handles.clear();
                self.slots.clear();
                self.keys.clear();
                Value::Null
            }
            "dispose" => json!(!std::mem::replace(&mut self.disposed, true)),
            "end" => json!(self.ended.insert(slot_from(&input))),
            "attempt" => {
                self.attempts += 1;
                json!(self.attempts)
            }
            "spend" => {
                self.spent += input.as_f64().unwrap_or_default();
                Value::Null
            }
            "spent" => {
                let receipts = input.as_array().into_iter().flatten().filter_map(Value::as_f64);
                json!(receipts.fold(self.spent, |total, attempts| total + attempts))
            }
            _ => self.batch(operation, &input),
        }
    }

    fn registry(&mut self, operation: &str, input: Value) -> Value {
        match operation {
            "topology" => self.topology.clone(),
            "publish" => {
                self.topology = input;
                json!(self.listeners)
            }
            "resolve" => embedding_registry::resolve_route(&self.topology, &input),
            "routes" => embedding_registry::routes(&self.topology),
            "subscribe" => {
                let slot = slot_from(&input);
                if !self.listeners.contains(&slot) {
                    self.listeners.push(slot);
                }
                Value::Null
            }
            "unsubscribe" => {
                let slot = slot_from(&input);
                self.listeners.retain(|id| *id != slot);
                Value::Null
            }
            "registered" => json!(
                self.topology
                    .as_array()
                    .is_some_and(|claims| claims.iter().any(|claim| claim.get("id") == Some(&input)))
            ),
            "hasRoute" => json!(
                embedding_registry::routes(&self.topology)
                    .as_array()
                    .is_some_and(|routes| routes.contains(&input))
            ),
            _ => Value::Null,
        }
    }

    fn batch(&mut self, operation: &str, input: &Value) -> Value {
        let slot = slot_from(input);
        let key = input.as_str().unwrap_or_default();
        match operation {
            "batchSlot" => json!(self.batch_slots.get(key)),
            "batchSlots" => json!(
                self.active_batches
                    .iter()
                    .filter_map(|slot| { Some((self.batch_keys.get(slot)?, slot)) })
                    .collect::<Vec<_>>()
            ),
            "batchReserve" => {
                let id = self.batch_slots.entry(key.to_owned()).or_insert_with(|| {
                    self.sequence += 1;
                    self.batch_keys.insert(self.sequence, key.to_owned());
                    self.sequence
                });
                json!(id)
            }
            "batchStarted" => {
                self.activate_batch(slot);
                self.succeeded.remove(&slot);
                Value::Null
            }
            "batchComplete" | "batchFailed" => {
                self.activate_batch(slot);
                if operation == "batchComplete" {
                    self.succeeded.insert(slot);
                } else {
                    self.succeeded.remove(&slot);
                }
                Value::Null
            }
            "batchSucceeded" => json!(self.succeeded.contains(&slot)),
            _ => Value::Null,
        }
    }

    fn activate_batch(&mut self, slot: u32) {
        if !self.active_batches.contains(&slot) {
            self.active_batches.push(slot);
        }
    }

    fn find(&mut self, fields: &Value) -> Value {
        let key = self
            .caching
            .then(|| super::embedding_manager::key(fields).ok())
            .flatten()
            .filter(|key| !key.is_null())
            .map(|key| key.to_string());
        let id = key.as_ref().and_then(|key| self.keys.get(key)).copied();
        if let Some(id) = id {
            self.handles.touch(id);
        }
        json!([key, id])
    }

    fn remember(&mut self, input: &Value) -> Value {
        let Some(key) = input.as_str() else {
            return Value::Null;
        };
        self.sequence += 1;
        let id = self.sequence;
        let evicted = self.handles.touch(id);
        if let Some(previous) = self.slots.remove(&evicted) {
            self.keys.remove(&previous);
        }
        self.keys.insert(key.to_owned(), id);
        self.slots.insert(id, key.to_owned());
        json!([id, evicted])
    }
}

fn slot_from(input: &Value) -> u32 {
    input.as_u64().and_then(|id| u32::try_from(id).ok()).unwrap_or_default()
}
