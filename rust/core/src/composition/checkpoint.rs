use std::collections::HashSet;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::io::bridge::{PolicyEffect, PolicyResult, callback_error, policy_fault};
use crate::io::{AbortSignal, Host};

const BOUNDARIES: [&str; 3] = ["none", "local-durable", "remote-acknowledged"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Batch {
    boundary: String,
    events: Vec<String>,
    runs: Vec<String>,
}

/// Accepted identities of one exporter for one immutable batch.
pub struct Attempt {
    batch: Batch,
    events: HashSet<String>,
    runs: HashSet<String>,
    sealed: bool,
}

impl Attempt {
    pub fn new_json(input: &str) -> serde_json::Result<Self> {
        let batch = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
        Ok(Self {
            batch,
            events: HashSet::new(),
            runs: HashSet::new(),
            sealed: false,
        })
    }

    pub fn apply_json(&mut self, operation: &str, input: &str) -> serde_json::Result<String> {
        let input = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
        let result = self.apply(operation, &input);
        Ok(crate::js_json_utf16::decode_with(serde_json::to_string(&result)?, true))
    }

    pub fn apply(&mut self, operation: &str, input: &Value) -> Value {
        match operation {
            "seal" => json!(!std::mem::replace(&mut self.sealed, true)),
            "current" | "send" => self.admit(operation, input == true),
            "settle" => self.settle(input),
            _ => Value::Null,
        }
    }

    fn complete(&self) -> bool {
        self.events.len() == self.batch.events.len() && self.runs.len() == self.batch.runs.len()
    }

    fn admit(&self, operation: &str, closed: bool) -> Value {
        if self.sealed || closed {
            self.report("closed", Some("OBSERVATION_DELIVERY_CLOSED"), "export")
        } else if self.complete() {
            self.report("complete", None, "export")
        } else if operation == "current" {
            self.report("deferred", None, "export")
        } else {
            Value::Null
        }
    }

    fn settle(&mut self, input: &Value) -> Value {
        let flag = |key| input.get(key) == Some(&Value::Bool(true));
        let outcome = input.get("outcome").and_then(Value::as_str).unwrap_or("failed");
        if outcome == "ack" && flag("late") {
            return self.report("timed-out", Some("OBSERVABILITY_FLUSH_TIMEOUT"), "ack");
        }
        if self.sealed || flag("closed") {
            return self.report("closed", Some("OBSERVATION_DELIVERY_CLOSED"), "export");
        }
        match outcome {
            "timed-out" => self.report("timed-out", Some("OBSERVABILITY_FLUSH_TIMEOUT"), "export"),
            "ack" if !flag("aborted") => {
                self.events.extend(ids(input.get("events"), &self.batch.events));
                self.runs.extend(ids(input.get("runs"), &self.batch.runs));
                self.report(if self.complete() { "complete" } else { "partial" }, None, "ack")
            }
            "aborted" | "ack" => self.report("aborted", Some("OBSERVATION_DELIVERY_ABORTED"), "export"),
            "invalid" => self.report("failed", Some("OBSERVATION_ACK_INVALID"), "ack"),
            _ => self.report("failed", Some("OBSERVABILITY_EXPORT_FAILED"), "export"),
        }
    }

    fn report(&self, status: &str, code: Option<&str>, stage: &str) -> Value {
        attempt_report(
            status,
            self.complete().then_some(self.batch.boundary.as_str()),
            (
                accepted(&self.batch.events, &self.events),
                accepted(&self.batch.runs, &self.runs),
            ),
            code.map(|code| (code, stage)),
        )
    }
}

fn ids(value: Option<&Value>, allowed: &[String]) -> Vec<String> {
    let allowed: HashSet<_> = allowed.iter().map(String::as_str).collect();
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|id| allowed.contains(id))
        .map(str::to_owned)
        .collect()
}

fn accepted<'a>(ids: &'a [String], accepted: &HashSet<String>) -> Vec<&'a str> {
    ids.iter()
        .filter(|id| accepted.contains(*id))
        .map(String::as_str)
        .collect()
}

fn attempt_report(
    status: &str,
    boundary: Option<&str>,
    (events, runs): (Vec<&str>, Vec<&str>),
    error: Option<(&str, &str)>,
) -> Value {
    let mut report = json!({
        "status": status, "complete": boundary.is_some(), "boundary": boundary.unwrap_or("none"),
        "acceptedEventIds": events, "acceptedRunIds": runs,
    });
    if let (Some((code, stage)), Some(fields)) = (error, report.as_object_mut()) {
        fields.insert(
            "error".into(),
            json!({"code":code, "stage":stage, "message":"Observation delivery did not complete"}),
        );
    }
    report
}

pub(super) fn validate(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let invalid = || policy_fault("TypeError", "Observation delivery data is invalid");
    if input != true {
        return Err(invalid());
    }
    let count = host("length", json!(128))?
        .as_u64()
        .filter(|count| *count <= 128)
        .ok_or_else(invalid)?;
    let mut ids = HashSet::new();
    let mut duplicate = false;
    for index in 0..count {
        let id = host("id", json!(index))?;
        duplicate |= !ids.insert(id.as_str().ok_or_else(invalid)?.to_owned());
    }
    if duplicate {
        return Err(invalid());
    }
    for index in 0..count {
        host("attempt", json!(index))?;
    }
    Ok(json!(count))
}

pub(super) fn closed(input: &Value) -> Value {
    report(
        row_iter(input)
            .enumerate()
            .map(|(index, registration)| {
                row(
                    index,
                    registration,
                    attempt_report(
                        "closed",
                        None,
                        (Vec::new(), Vec::new()),
                        Some(("OBSERVATION_DELIVERY_CLOSED", "export")),
                    ),
                )
            })
            .collect(),
        true,
    )
}

fn count(input: Option<u64>) -> Result<u64, Value> {
    input
        .filter(|count| *count <= 128)
        .ok_or_else(|| policy_fault("TypeError", "Invalid checkpoint exporter count"))
}

fn delivered(index: impl serde::Serialize, reply: &Value) -> Value {
    let registration = reply.get(0).unwrap_or(&Value::Null);
    let delivery = reply.get(1).cloned().unwrap_or_default();
    row(index, registration, delivery)
}

pub(super) fn finish(input: &Value) -> PolicyResult {
    let rows = input.get("rows").and_then(Value::as_array);
    count(rows.and_then(|rows| u64::try_from(rows.len()).ok()))?;
    let rows = rows
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, reply)| delivered(i, reply));
    Ok(report(rows.collect(), input.get("sealed") == Some(&Value::Bool(true))))
}

/// Run the exporter callbacks supplied by a Rust host, preserving registration order.
pub async fn run_checkpoint(host: &impl Host, input: &Value, signal: &AbortSignal) -> PolicyResult {
    let mut reports = Vec::new();
    let count = count(input.as_u64())?;
    for index in 0..count {
        let reply = host
            .call("checkpoint", json!(["attempt", index]), signal)
            .await
            .map_err(callback_error)?;
        reports.push(delivered(index, &reply));
    }
    let sealed = host
        .call("checkpoint", json!(["sealed"]), signal)
        .await
        .map_err(callback_error)?
        == true;
    Ok(report(reports, sealed))
}

fn row_iter(input: &Value) -> impl Iterator<Item = &Value> {
    input.as_array().into_iter().flatten()
}

fn row(index: impl serde::Serialize, registration: &Value, delivery: Value) -> Value {
    json!({
        "exporterIndex": index, "requirement": registration.get(0), "selectedBoundary": registration.get(1),
        "delivery": delivery,
    })
}

pub(crate) fn boundary_rank(value: Option<&str>) -> usize {
    BOUNDARIES
        .iter()
        .position(|&boundary| value == Some(boundary))
        .unwrap_or_default()
}

pub(crate) fn open_status(complete: bool, required_complete: bool) -> &'static str {
    if complete {
        "complete"
    } else if required_complete {
        "required-complete"
    } else {
        "incomplete"
    }
}

pub(super) fn report_status(input: &Value) -> Value {
    let flag = |index| input.get(index) == Some(&Value::Bool(true));
    json!(open_status(flag(0usize), flag(1usize)))
}

pub(super) fn weaker_boundary(input: &Value) -> Value {
    let left = input.get(0);
    let right = input.get(1);
    let rank = |value: Option<&Value>| boundary_rank(value.and_then(Value::as_str));
    let weaker = if rank(left) <= rank(right) { left } else { right };
    weaker.cloned().unwrap_or_default()
}

fn report(rows: Vec<Value>, sealed: bool) -> Value {
    let complete = |row: &Value| row.pointer("/delivery/complete") == Some(&Value::Bool(true));
    let required = || {
        rows.iter()
            .filter(|row| row.get("requirement").is_some_and(|value| value == "required"))
    };
    let required_complete = !sealed && required().all(complete);
    let all_complete = !sealed && rows.iter().all(complete);
    let reached = required_complete
        .then(|| {
            required()
                .map(|row| boundary_rank(row.get("selectedBoundary").and_then(Value::as_str)))
                .min()
        })
        .flatten()
        .and_then(|index| BOUNDARIES.get(index))
        .copied()
        .unwrap_or("none");
    let status = if sealed {
        "closed"
    } else {
        open_status(all_complete, required_complete)
    };
    json!({"status":status, "requiredComplete":required_complete, "complete":all_complete,
        "reachedBoundary":reached, "exporters": rows})
}
