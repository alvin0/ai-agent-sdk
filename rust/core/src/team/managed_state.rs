//! Worker sequence, write claims, settlement revision, and collaboration state.

use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct ManagedState {
    sequence: u64,
    collaboration: Option<Collaboration>,
    delivered: u64,
    draining: Vec<u64>,
}

#[derive(Default)]
struct Collaboration {
    lead: String,
    members: HashSet<String>,
    pairs: HashMap<(String, String), u64>,
    limit: u64,
    epoch: u64,
    joined: u64,
}

impl ManagedState {
    pub(super) fn apply(&mut self, op: &str, input: &Value) -> Result<Value, String> {
        let value = match op {
            "managedSequence" => {
                self.sequence = self.sequence.saturating_add(1);
                json!(format!("worker_{}", self.sequence))
            }
            "managedDelivered" => json!(self.delivered),
            "managedDeliver" => {
                self.delivered = self.delivered.saturating_add(1);
                json!(self.delivered)
            }
            "managedDrains" => json!(self.draining),
            "managedDrain" | "managedRelease" | "managedDraining" => {
                let slot = input.get("slot").and_then(Value::as_u64).unwrap_or_default();
                match op {
                    "managedDrain" => self.retain(slot),
                    "managedRelease" => self.draining.retain(|id| *id != slot),
                    _ => return Ok(json!(self.draining.contains(&slot))),
                }
                Value::Null
            }
            "managedCollaborationInit" => {
                self.collaboration = Some(Collaboration {
                    lead: text(input, "lead").to_owned(),
                    limit: input.get("limit").and_then(Value::as_u64).unwrap_or(8),
                    ..Collaboration::default()
                });
                Value::Null
            }
            _ => {
                return self
                    .collaboration
                    .as_mut()
                    .ok_or_else(|| "Collaboration is unavailable".to_owned())?
                    .apply(op, input);
            }
        };
        Ok(value)
    }
    fn retain(&mut self, slot: u64) {
        if !self.draining.contains(&slot) {
            self.draining.push(slot);
        }
    }
}

impl Collaboration {
    fn apply(&mut self, op: &str, input: &Value) -> Result<Value, String> {
        let name = text(input, "name");
        match op {
            "managedCollaborationAttach" => {
                self.members.insert(name.to_owned());
                if name != self.lead {
                    self.epoch = self.epoch.saturating_add(1);
                }
            }
            "managedCollaborationClose" => {
                self.members.remove(name);
            }
            "managedCollaborationHas" => return Ok(json!(self.members.contains(name))),
            "managedCollaborationOutstanding" => return Ok(json!(self.members.iter().any(|name| *name != self.lead))),
            "managedCollaborationActivity" => self.epoch = self.epoch.saturating_add(1),
            "managedCollaborationEpoch" => return Ok(json!(self.epoch)),
            "managedCollaborationJoined" => {
                return Ok(json!(std::mem::replace(&mut self.joined, self.epoch) != self.epoch));
            }
            "managedCollaborationReserve" => return Ok(self.reserve(name, text(input, "target"))),
            _ => return Err("Unknown managed team operation".into()),
        }
        Ok(Value::Null)
    }

    fn reserve(&mut self, from: &str, to: &str) -> Value {
        let (first, second) = if from <= to { (from, to) } else { (to, from) };
        let used = self.pairs.entry((first.to_owned(), second.to_owned())).or_default();
        let exhausted = *used >= self.limit;
        if !exhausted {
            *used += 1;
            self.epoch = self.epoch.saturating_add(1);
        }
        json!({ "used": *used, "exhausted": exhausted, "limit": self.limit })
    }
}

fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or_default()
}
