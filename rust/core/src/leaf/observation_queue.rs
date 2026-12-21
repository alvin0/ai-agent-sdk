use crate::{
    delivery::{DeliveryAdmission, DeliveryQueueBudget, InvalidDeliveryBudget, standalone_delivery_batch_prefix},
    io::bridge::policy::{Fault, binding},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub struct ObservationQueue {
    budget: DeliveryQueueBudget,
    entries: BTreeMap<u64, Entry>,
    latest: HashMap<String, u64>,
    verbose: BTreeSet<u64>,
    normal: BTreeSet<u64>,
    added: u64,
    batch_items: usize,
    batch_bytes: f64,
    pending: HashMap<String, Backlog>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    event_id: String,
    priority: String,
    bytes: f64,
    sequence: f64,
    run_id: String,
    pending: Vec<String>,
}

#[derive(Default, Serialize)]
struct Backlog {
    events: usize,
    bytes: f64,
}

impl ObservationQueue {
    pub fn new(events: f64, bytes: f64, batch_items: f64, batch_bytes: f64) -> Result<Self, InvalidDeliveryBudget> {
        Ok(Self {
            budget: DeliveryQueueBudget::new(events, bytes, batch_items, batch_bytes)?,
            entries: BTreeMap::new(),
            latest: HashMap::new(),
            verbose: BTreeSet::new(),
            normal: BTreeSet::new(),
            added: 0,
            batch_items: count(batch_items),
            batch_bytes,
            pending: HashMap::new(),
        })
    }

    pub fn binding(&mut self, operation: &str, input: &str) -> serde_json::Result<String> {
        binding(
            input,
            |input, _| self.dispatch(operation, input),
            |_, _| Ok(String::new()),
        )
    }

    pub fn dispatch(&mut self, operation: &str, input: &Value) -> Result<Value, Fault> {
        match operation {
            "size" => Ok(json!(self.entries.len())),
            "bytes" => Ok(json!(self.budget.queued_bytes())),
            "add" => self.add(input),
            "delete" => self.remove(key(input)),
            "settle" => Ok(json!(self.settle(key(at(input, 0)), text(at(input, 1))))),
            "pending" => Ok(json!(self.entries.get(&key(input)).map(|entry| &entry.pending))),
            "backlog" => Ok(json!(self.pending.get(text(input)).unwrap_or(&Backlog::default()))),
            "holds" => Ok(json!(self.budget.under_pressure(number(input)))),
            "get" => Ok(json!(self.latest.get(text(input)))),
            "admission" => Ok(self.admission(number(input))),
            "batch" | "target" | "targetPending" => Ok(self.select(operation, input)),
            "stepIds" => Ok(self.step_ids(input)),
            "ids" => Ok(self.ids(input)),
            "keys" => Ok(json!(self.entries.keys().collect::<Vec<_>>())),
            "checkpoint" => Ok(self.checkpoint(input)),
            _ => Err(Fault::new("TypeError", "Unknown Core observation queue operation")),
        }
    }

    fn add(&mut self, input: &Value) -> Result<Value, Fault> {
        let mut entry: Entry = serde_json::from_value(input.clone()).map_err(fault)?;
        self.budget.record_retained(entry.bytes).map_err(fault)?;
        let id = self.added;
        self.added += 1;
        match entry.priority.as_str() {
            "verbose" => {
                self.verbose.insert(id);
            }
            "normal" => {
                self.normal.insert(id);
            }
            _ => {}
        }
        let mut seen = HashSet::new();
        entry.pending.retain(|id| seen.insert(id.clone()));
        for exporter in &entry.pending {
            let tally = self.pending.entry(exporter.clone()).or_default();
            tally.events += 1;
            tally.bytes += entry.bytes;
        }
        self.latest.insert(entry.event_id.clone(), id);
        self.entries.insert(id, entry);
        Ok(json!(id))
    }

    fn remove(&mut self, id: u64) -> Result<Value, Fault> {
        let Some(entry) = self.entries.get(&id) else {
            return Ok(json!(false));
        };
        self.budget.remove(entry.bytes, false).map_err(fault)?;
        let Some(entry) = self.entries.remove(&id) else {
            return Ok(json!(false));
        };
        if self.latest.get(&entry.event_id) == Some(&id) {
            self.latest.remove(&entry.event_id);
        }
        self.verbose.remove(&id);
        self.normal.remove(&id);
        for exporter in &entry.pending {
            subtract(&mut self.pending, exporter, entry.bytes);
        }
        Ok(json!(true))
    }

    fn settle(&mut self, id: u64, exporter: &str) -> bool {
        let Some(entry) = self.entries.get_mut(&id) else {
            return true;
        };
        if let Some(position) = entry.pending.iter().position(|value| value == exporter) {
            entry.pending.remove(position);
            subtract(&mut self.pending, exporter, entry.bytes);
        }
        entry.pending.is_empty()
    }

    fn admission(&self, bytes: f64) -> Value {
        match self
            .budget
            .admission(bytes, !self.verbose.is_empty(), !self.normal.is_empty())
        {
            DeliveryAdmission::Fits => json!(true),
            DeliveryAdmission::Full => Value::Null,
            DeliveryAdmission::EvictVerbose => json!(self.verbose.first()),
            DeliveryAdmission::EvictNormal => json!(self.normal.first()),
        }
    }

    fn select(&self, operation: &str, input: &Value) -> Value {
        let ids = strings(at(input, 0));
        let exporter = at(input, 1).as_str();
        let matching = self.entries.iter().filter(|(_, entry)| {
            ids.contains(entry.event_id.as_str())
                && exporter.is_none_or(|id| entry.pending.iter().any(|pending| pending == id))
        });
        if operation == "targetPending" {
            return json!(matching.map(|(_, entry)| &entry.pending).collect::<Vec<_>>());
        }
        if operation == "batch" {
            let candidates: Vec<_> = matching.take(self.batch_items).collect();
            let sizes: Vec<_> = candidates.iter().map(|(_, entry)| entry.bytes).collect();
            let [prefix, _] = standalone_delivery_batch_prefix(&sizes, 0.0, self.batch_bytes);
            return json!(
                candidates
                    .into_iter()
                    .take(count(prefix))
                    .map(|(id, _)| id)
                    .collect::<Vec<_>>()
            );
        }
        json!(matching.map(|(id, _)| id).collect::<Vec<_>>())
    }

    fn step_ids(&self, input: &Value) -> Value {
        let limit = count(number(at(input, 0)));
        let exporters = strings(at(input, 1));
        let mut used = HashMap::<&str, usize>::new();
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        let mut saturated = 0;
        for (entry, exporter) in self
            .entries
            .values()
            .flat_map(|entry| entry.pending.iter().map(move |exporter| (entry, exporter)))
        {
            if !exporters.contains(exporter.as_str()) {
                continue;
            }
            let count = used.entry(exporter).or_default();
            if *count >= limit {
                continue;
            }
            *count += 1;
            if seen.insert(&entry.event_id) {
                result.push(&entry.event_id);
            }
            saturated += usize::from(*count == limit);
            if saturated >= exporters.len() {
                break;
            }
        }
        json!(result)
    }

    fn ids(&self, input: &Value) -> Value {
        let limit = input.as_f64().unwrap_or(f64::INFINITY);
        let mut seen = HashSet::new();
        json!(
            self.entries
                .values()
                .filter_map(|entry| { seen.insert(&entry.event_id).then_some(&entry.event_id) })
                .take(count(limit.ceil()))
                .collect::<Vec<_>>()
        )
    }

    fn checkpoint(&self, input: &Value) -> Value {
        let Some(terminal) = self.latest.get(text(input)).and_then(|id| self.entries.get(id)) else {
            return Value::Null;
        };
        let mut seen = HashSet::new();
        json!(
            self.entries
                .values()
                .filter_map(|entry| {
                    (entry.priority == "critical"
                        && entry.run_id == terminal.run_id
                        && entry.sequence <= terminal.sequence
                        && seen.insert(&entry.event_id))
                    .then_some(&entry.event_id)
                })
                .collect::<Vec<_>>()
        )
    }
}

fn subtract(tallies: &mut HashMap<String, Backlog>, exporter: &str, bytes: f64) {
    if let Some(tally) = tallies.get_mut(exporter) {
        tally.events -= 1;
        tally.bytes -= bytes;
        if tally.events == 0 {
            tallies.remove(exporter);
        }
    }
}

fn at(value: &Value, index: usize) -> &Value {
    value.get(index).unwrap_or(&Value::Null)
}

fn key(value: &Value) -> u64 {
    value.as_u64().unwrap_or(u64::MAX)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or(f64::NAN)
}

fn strings(value: &Value) -> HashSet<&str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

fn fault(error: impl std::fmt::Display) -> Fault {
    Fault::new("Error", error.to_string())
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "item counts saturate at the maximum addressable collection length"
)]
fn count(number: f64) -> usize {
    number as usize
}
