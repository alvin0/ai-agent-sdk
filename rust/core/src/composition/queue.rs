mod entries;
mod local;
mod work;

use crate::delivery::{DeliveryAdmission, DeliveryQueueBudget, InvalidDeliveryBudget};
use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde::Deserialize;
use serde_json::{Value, json};

use entries::{Entries, Entry, Kind, Priority};

struct Reservation<'a> {
    source: &'a Value,
    kind: Kind,
    id: &'a str,
    bytes: Option<f64>,
    envelope: Option<f64>,
}

enum Slot {
    Existing(Entry),
    Rejected,
    New(u64),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limits {
    max_events: f64,
    max_bytes: f64,
    max_batch_events: f64,
    max_batch_bytes: f64,
}

pub struct Queue {
    budget: DeliveryQueueBudget,
    entries: Entries,
    retain: bool,
    ordinal: u64,
    accepted: u64,
    evicted_verbose: u64,
    evicted_normal: u64,
    evicted_bytes: f64,
    critical_rejected: u64,
    closed: bool,
    local: Option<Box<local::Local>>,
    work: Box<work::Worker>,
}

impl Queue {
    pub fn new_json(limits: &str, retain: bool) -> Result<Self, InvalidDeliveryBudget> {
        let limits = serde_json::from_str(limits).map_err(|_| InvalidDeliveryBudget)?;
        Self::new(&limits, retain)
    }

    pub fn new(limits: &Value, retain: bool) -> Result<Self, InvalidDeliveryBudget> {
        let limits: Limits = serde_json::from_value(limits.clone()).map_err(|_| InvalidDeliveryBudget)?;
        let budget = DeliveryQueueBudget::new(
            limits.max_events,
            limits.max_bytes,
            limits.max_batch_events,
            limits.max_batch_bytes,
        )?;
        Ok(Self {
            budget,
            entries: Entries::new(limits.max_events),
            retain,
            ordinal: 0,
            accepted: 0,
            evicted_verbose: 0,
            evicted_normal: 0,
            evicted_bytes: 0.0,
            critical_rejected: 0,
            closed: false,
            local: None,
            work: Box::new(work::Worker::new(limits)),
        })
    }

    pub fn apply_json(&mut self, operation: &str, input: &str) -> Result<String, String> {
        let input = serde_json::from_str(&crate::js_json_utf16::encode(input)).map_err(|error| error.to_string())?;
        let outcome = self.apply(operation, &input).map_err(|error| error.to_string())?;
        Ok(crate::js_json_utf16::decode_with(outcome.to_string(), true))
    }

    pub fn apply(&mut self, operation: &str, input: &Value) -> Result<Value, InvalidDeliveryBudget> {
        if matches!(
            operation,
            "seal" | "beginAdmission" | "stats" | "localSnapshot" | "localReference"
        ) {
            self.commit_records()?;
        }
        if let Some(op) = operation.strip_prefix("delivery.") {
            return self.delivery(op, input);
        }
        Ok(match operation {
            "initializeLocal" => self.initialize_local(input)?,
            "localReference" => self.local_reference(input)?,
            "localSnapshot" => self.local_snapshot()?,
            "closed" => json!(self.closed),
            "seal" => {
                self.closed = true;
                Value::Null
            }
            "hasBatchBacklog" => json!(self.budget.has_batch_backlog()),
            "hasNoBacklog" => json!(self.budget.has_no_backlog()),
            "underPressure" => json!(self.budget.under_pressure(input.as_f64().unwrap_or(f64::NAN))),
            "stats" => self.stats(),
            "active" => json!(self.entries.selected(input.as_f64(), false)),
            "unprotected" => json!(self.entries.selected(input.as_f64(), true)),
            "run" => {
                let run = input.get(0).and_then(Value::as_str).ok_or(InvalidDeliveryBudget)?;
                json!(self.entries.run(run, input.get(1).and_then(Value::as_f64)))
            }
            "contains" => json!(input.as_u64().is_some_and(|id| self.entries.contains(id))),
            "remove" | "protect" | "unprotect" => {
                self.update(operation, input.as_array().ok_or(InvalidDeliveryBudget)?)?;
                Value::Null
            }
            "beginAdmission" => self.begin_admission(input)?,
            "insert" => self.insert(input)?,
            _ => return Err(InvalidDeliveryBudget),
        })
    }

    fn delivery(&mut self, op: &str, input: &Value) -> Result<Value, InvalidDeliveryBudget> {
        let mut result = self
            .work
            .command(op, input, (&self.entries, &self.budget, self.closed))?;
        match op {
            "begin" => self.publish_local(&mut result)?,
            "assign" => self.update("protect", input.as_array().ok_or(InvalidDeliveryBudget)?)?,
            "settle" => self.update(
                "remove",
                result
                    .get("settled")
                    .and_then(Value::as_array)
                    .ok_or(InvalidDeliveryBudget)?,
            )?,
            _ => {}
        }
        Ok(result)
    }

    fn reserve(&mut self, request: Reservation<'_>) -> Result<Slot, InvalidDeliveryBudget> {
        if let Some(entry) = self.entries.identity(request.kind, request.id) {
            return Ok(Slot::Existing(entry.clone()));
        }
        let bytes = request.bytes.ok_or(InvalidDeliveryBudget)?;
        let envelope = request.envelope.ok_or(InvalidDeliveryBudget)?;
        if !self.budget.batch_fits(bytes, envelope) {
            self.reject(request.source);
            return Ok(Slot::Rejected);
        }
        self.ordinal += 1;
        Ok(Slot::New(self.ordinal))
    }

    fn begin_admission(&mut self, input: &Value) -> Result<Value, InvalidDeliveryBudget> {
        let number = |key: &str| input.get(key).and_then(Value::as_f64);
        let slot = self.reserve(Reservation {
            source: input,
            kind: serde_json::from_value(input.get("kind").cloned().ok_or(InvalidDeliveryBudget)?)
                .map_err(|_| InvalidDeliveryBudget)?,
            id: input.get("id").and_then(Value::as_str).ok_or(InvalidDeliveryBudget)?,
            bytes: number("bytes"),
            envelope: number("envelope"),
        })?;
        let ordinal = match slot {
            Slot::Existing(entry) => return Ok(json!({"status": "existing", "entry": entry})),
            Slot::Rejected => return Ok(json!({"status": "rejected", "reason": "batch-capacity"})),
            Slot::New(ordinal) => ordinal,
        };
        let mut metadata = input.as_object().cloned().ok_or(InvalidDeliveryBudget)?;
        metadata.remove("envelope");
        metadata.insert("ordinal".into(), json!(ordinal));
        let entry = Value::Object(metadata);
        let mut outcome = self.insert(&entry)?;
        if let Some(fields) = outcome.as_object_mut() {
            fields.insert("entry".into(), entry);
        }
        Ok(outcome)
    }

    fn insert(&mut self, source: &Value) -> Result<Value, InvalidDeliveryBudget> {
        let entry: Entry = serde_json::from_value(source.clone()).map_err(|_| InvalidDeliveryBudget)?;
        if self.retain {
            let verbose = self.entries.eviction_candidate(Priority::Verbose);
            let normal = self.entries.eviction_candidate(Priority::Normal);
            let candidate = match self.budget.admission(entry.bytes, verbose.is_some(), normal.is_some()) {
                DeliveryAdmission::Full => {
                    self.reject(source);
                    return Ok(json!({"status": "rejected", "reason": "capacity"}));
                }
                DeliveryAdmission::Fits => None,
                DeliveryAdmission::EvictVerbose => verbose,
                DeliveryAdmission::EvictNormal => normal,
            };
            if let Some(candidate) = candidate {
                self.evict(candidate)?;
                return Ok(json!({"evict": candidate}));
            }
            self.budget.add(entry.bytes)?;
        }
        self.accept(entry);
        Ok(json!({"status": "accepted", "retained": self.retain}))
    }

    fn accept(&mut self, entry: Entry) {
        self.entries.insert(entry, self.retain);
        Self::increment(&mut self.accepted);
    }

    fn update(&mut self, operation: &str, ids: &[Value]) -> Result<(), InvalidDeliveryBudget> {
        let mut resort = (false, false);
        for id in ids.iter().filter_map(Value::as_u64) {
            let priority = self.update_entry(operation, id)?;
            resort.0 |= priority == Some(Priority::Verbose);
            resort.1 |= priority == Some(Priority::Normal);
        }
        if resort.0 {
            self.entries.sort(Priority::Verbose);
        }
        if resort.1 {
            self.entries.sort(Priority::Normal);
        }
        Ok(())
    }

    fn update_entry(&mut self, operation: &str, id: u64) -> Result<Option<Priority>, InvalidDeliveryBudget> {
        match operation {
            "remove" => {
                if let Some((entry, protected)) = self.entries.remove(id) {
                    self.release_local(id);
                    self.budget.remove(entry.bytes, protected)?;
                }
            }
            "protect" => {
                if let Some(entry) = self.entries.protect(id) {
                    self.budget.protect(entry.bytes)?;
                }
            }
            _ => {
                if let Some(entry) = self.entries.unprotect(id) {
                    self.budget.unprotect(entry.bytes)?;
                    return Ok(Some(entry.priority));
                }
            }
        }
        Ok(None)
    }

    fn evict(&mut self, id: u64) -> Result<(), InvalidDeliveryBudget> {
        let (entry, protected) = self.entries.remove(id).ok_or(InvalidDeliveryBudget)?;
        self.release_local(id);
        self.budget.remove(entry.bytes, protected)?;
        match entry.priority {
            Priority::Verbose => Self::increment(&mut self.evicted_verbose),
            Priority::Normal => Self::increment(&mut self.evicted_normal),
            Priority::Critical => return Err(InvalidDeliveryBudget),
        }
        self.evicted_bytes = (self.evicted_bytes + entry.bytes).min(9_007_199_254_740_991.0);
        Ok(())
    }

    fn reject(&mut self, input: &Value) {
        if input.get("priority").is_some_and(|priority| priority == "critical") {
            Self::increment(&mut self.critical_rejected);
        }
    }

    fn increment(count: &mut u64) {
        *count = count.saturating_add(1).min(9_007_199_254_740_991);
    }

    fn stats(&self) -> Value {
        json!({
            "queuedItems": self.entries.len(),
            "queuedBytes": self.budget.queued_bytes(),
            "evictedVerbose": self.evicted_verbose,
            "evictedNormal": self.evicted_normal,
            "evictedBytes": self.evicted_bytes,
            "criticalRejected": self.critical_rejected,
            "accepted": self.accepted,
        })
    }
}

pub(super) fn limits(effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let invalid = || policy_fault("TypeError", "Invalid delivery queue limits");
    let content = effect("limit", json!("content"))?;
    let content = if content.is_null() { json!("none") } else { content };
    if !matches!(content.as_str(), Some("none" | "metadata")) {
        return Err(invalid());
    }
    let mut limits = serde_json::Map::new();
    limits.insert("content".into(), content);
    for (field, default) in super::facade_constants::QUEUE_DEFAULTS {
        let value = effect("limit", json!(field))?;
        let value = if value.is_null() { json!(default) } else { value };
        if !value
            .as_f64()
            .is_some_and(|value| value > 0.0 && value <= 9_007_199_254_740_991.0 && value.fract() == 0.0)
        {
            return Err(invalid());
        }
        limits.insert(field.into(), value);
    }
    Ok(Value::Object(limits))
}

/// Drive admission with callbacks between removals, so each retry sees any reentrant writes.
pub(super) fn admit(kind: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    if effect("closed", Value::Null)? == true {
        return Ok(json!({"status": "closed", "reason": "closed"}));
    }
    let candidate = effect("prepare", kind.clone())?;
    let mut outcome = effect("beginAdmission", candidate)?;
    let entry = outcome.as_object_mut().and_then(|fields| fields.remove("entry"));
    while let Some(id) = outcome.get("evict") {
        effect("eviction", id.clone())?;
        outcome = effect("insert", entry.clone().unwrap_or_default())?;
    }
    if outcome.get("status").is_some_and(|status| status == "accepted") {
        effect("stage", json!({"entry": entry, "retained": outcome.get("retained")}))?;
        return Ok(json!({"status": "accepted", "entry": entry}));
    }
    if outcome.get("status").is_some_and(|status| status == "existing") {
        return Ok(json!({"status": "existing", "entry": entry}));
    }
    Ok(outcome)
}
