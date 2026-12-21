use super::{State, corrupt, field, rows, text};
use crate::io::HostError;
use serde_json::{Value, json};
use std::collections::{HashMap, hash_map::Entry};

#[cfg(not(test))]
type BatchReceipts = HashMap<String, Batch>;
#[cfg(test)]
type BatchReceipts = HashMap<String, Batch, tests::CountingHasher>;

#[derive(Default)]
pub(super) struct Receipts {
    next: u64,
    pending: HashMap<String, Pending>,
    batches: BatchReceipts,
}

struct Pending {
    id: u64,
    payload: String,
}

struct Batch {
    id: u64,
    hash: String,
    keys: Vec<String>,
    delivered: bool,
    abandoned: bool,
    waiters: u64,
}

pub(super) fn decide(state: &mut State, operation: &str, input: &Value) -> Result<Value, HostError> {
    match operation {
        "claimStage" => state.claim_stage(input),
        "claimBatch" => state.receipts.claim_batch(input),
        "waitBatch" | "leaveBatch" => Ok(state.receipts.wait(input, operation == "leaveBatch")),
        "settleBatch" => Ok(json!(state.settle_batch(input))),
        _ => Err(HostError::Other("unknown runtime journal policy".into())),
    }
}

impl State {
    fn claim_stage(&mut self, item: &Value) -> Result<Value, HostError> {
        let key = text(item, "key");
        let payload = text(item, "payloadJson");
        let duplicate = || corrupt("duplicate runtime journal item has different data");
        if let Some(previous) = self.payloads.get(key) {
            return if previous == payload {
                Ok(json!({"kind": "done"}))
            } else {
                Err(duplicate())
            };
        }
        let receipts = &mut self.receipts;
        match receipts.pending.entry(key.into()) {
            Entry::Occupied(entry) if entry.get().payload == payload => {
                Ok(json!({"kind": "join", "id": entry.get().id}))
            }
            Entry::Occupied(_) => Err(duplicate()),
            Entry::Vacant(entry) => {
                let id = receipts.next;
                receipts.next += 1;
                entry.insert(Pending {
                    id,
                    payload: payload.into(),
                });
                Ok(json!({"kind": "write", "id": id}))
            }
        }
    }

    fn settle_batch(&mut self, input: &Value) -> bool {
        let Entry::Occupied(mut entry) = self.receipts.batches.entry(text(input, "batchId").into()) else {
            return true;
        };
        let batch = entry.get_mut();
        if Some(batch.id) != input.get("id").and_then(Value::as_u64) {
            return true;
        }
        batch.delivered = field(input, "success") == true;
        let remove = !batch.delivered || batch.reclaimable(&self.payloads);
        if remove {
            entry.remove();
        }
        remove
    }

    pub(super) fn reclaim_batches(&mut self) -> Vec<u64> {
        let mut removed = Vec::new();
        self.receipts.batches.retain(|_, batch| {
            if batch.reclaimable(&self.payloads) {
                removed.push(batch.id);
                false
            } else {
                true
            }
        });
        removed
    }
}

impl Receipts {
    pub(super) fn resolve_stage(&mut self, key: &str) {
        self.pending.remove(key);
    }

    fn claim_batch(&mut self, input: &Value) -> Result<Value, HostError> {
        let key = text(input, "batchId");
        let hash = text(input, "payloadHash");
        let mut previous = None;
        if let Some(batch) = self.batches.get(key) {
            if batch.hash != hash {
                return Err(corrupt("duplicate runtime journal batch has different items"));
            }
            if !batch.abandoned {
                return Ok(json!({"kind": "join", "id": batch.id}));
            }
            previous = Some(batch.id);
        }
        let id = self.next;
        self.next += 1;
        let keys = rows(field(input, "keys"))
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        self.batches.insert(
            key.into(),
            Batch {
                id,
                hash: hash.into(),
                keys,
                delivered: false,
                abandoned: false,
                waiters: 0,
            },
        );
        Ok(json!({"kind": "write", "id": id, "previous": previous}))
    }

    fn wait(&mut self, input: &Value, leave: bool) -> Value {
        let Some(batch) = self
            .batches
            .get_mut(text(input, "batchId"))
            .filter(|batch| Some(batch.id) == input.get("id").and_then(Value::as_u64))
        else {
            return json!(false);
        };
        if leave {
            batch.waiters = batch.waiters.saturating_sub(1);
            batch.abandoned = batch.waiters == 0 && !batch.delivered;
        } else {
            batch.waiters += 1;
        }
        json!(batch.abandoned)
    }
}

impl Batch {
    fn reclaimable(&self, payloads: &HashMap<String, String>) -> bool {
        self.delivered && !self.keys.is_empty() && self.keys.iter().all(|key| !payloads.contains_key(key))
    }
}

#[cfg(test)]
mod tests;
