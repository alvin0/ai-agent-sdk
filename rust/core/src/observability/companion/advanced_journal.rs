//! Durable event identities for the advanced JSONL journal.

use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct EventIndex {
    hashes: HashMap<String, String>,
    acknowledged: HashSet<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RetainedEvent {
    New,
    Duplicate,
    Changed,
}

impl EventIndex {
    pub fn classify(&self, id: &str, hash: &str) -> RetainedEvent {
        match self.hashes.get(id) {
            None => RetainedEvent::New,
            Some(previous) if previous == hash => RetainedEvent::Duplicate,
            Some(_) => RetainedEvent::Changed,
        }
    }

    pub fn record(&mut self, id: String, hash: String) {
        self.hashes.insert(id, hash);
    }

    pub fn restore_cursor(&mut self, ids: impl IntoIterator<Item = String>) {
        self.acknowledged = ids.into_iter().collect();
    }

    pub fn discard_stale_acknowledgments(&mut self) -> bool {
        let before = self.acknowledged.len();
        self.acknowledged.retain(|id| self.hashes.contains_key(id));
        before != self.acknowledged.len()
    }

    pub fn acknowledge(&mut self, ids: impl IntoIterator<Item = String>) {
        self.acknowledged
            .extend(ids.into_iter().filter(|id| self.hashes.contains_key(id)));
    }

    pub fn is_acknowledged(&self, id: &str) -> bool {
        self.acknowledged.contains(id)
    }

    pub fn may_reclaim_receipt(&self, id: &str) -> bool {
        self.is_acknowledged(id) || !self.hashes.contains_key(id)
    }

    pub fn remove(&mut self, id: &str) {
        self.acknowledged.remove(id);
        self.hashes.remove(id);
    }

    pub fn cursor_ids(&self) -> Vec<String> {
        let mut ids = self.acknowledged.iter().cloned().collect::<Vec<_>>();
        ids.sort_unstable();
        ids
    }

    pub fn cursor(&self) -> Value {
        json!({"schemaVersion": 1, "acknowledgedEventIds": self.cursor_ids()})
    }
}

pub fn acknowledgment(batch_id: Value) -> Value {
    json!({"batchId": batch_id, "accepted": true, "retryable": false})
}
