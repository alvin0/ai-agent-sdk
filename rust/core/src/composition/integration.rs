use std::collections::{HashMap, HashSet};

use crate::io::bridge::{PolicyEffect, PolicyResult};
use serde_json::{Value, json};

pub(super) fn completeness(effect: &mut PolicyEffect<'_>) -> PolicyResult {
    if effect("hasExpected", Value::Null)? != true {
        return Ok(result("unknown", "expected-instrumentation-unavailable"));
    }
    let health = effect("health", Value::Null)?;
    if let Some(outcome) = health_result(&health) {
        return Ok(outcome);
    }
    let accepted = effect("accepted", Value::Null)?;
    let Some(accepted) = accepted.as_array() else {
        return Ok(result("unknown", "delivery-acknowledgment-unavailable"));
    };
    let accepted: HashSet<_> = accepted.iter().filter_map(Value::as_str).collect();
    let expected_rows = effect("expected", Value::Null)?;
    let expected: HashMap<_, _> = rows(&expected_rows).map(|row| (operation_key(row), row)).collect();
    let evidence = effect("events", Value::Null)?;
    let matched: Vec<_> = rows(&evidence)
        .filter(|row| expected.contains_key(&operation_key(row)))
        .collect();
    if matched.iter().any(|row| !accepted.contains(text(row, "eventId"))) {
        return Ok(result("incomplete", "delivery-acknowledgment-incomplete"));
    }
    Ok(reconcile(&expected, matched))
}

fn health_result(health: &Value) -> Option<Value> {
    let counters = health.get("integrationEvidence")?.as_object()?;
    if counters
        .values()
        .any(|value| value.as_f64().is_some_and(|value| value >= 9_007_199_254_740_991.0))
    {
        return Some(result("unknown", "evidence-counter-overflow"));
    }
    if ["filtered", "dropped", "rejected"]
        .iter()
        .any(|key| positive(health.get("integrationEvidence"), key))
    {
        return Some(result("incomplete", "evidence-loss"));
    }
    if text(health, "source") == "diagnostic-ring" && positive(Some(health), "diagnosticEvictions") {
        return Some(result("unknown", "diagnostic-ring-incomplete"));
    }
    match text(health, "cleanup") {
        "failed" => Some(result("incomplete", "cleanup-failed")),
        "unavailable" => Some(result("unknown", "cleanup-unavailable")),
        _ => None,
    }
}

fn positive(value: Option<&Value>, key: &str) -> bool {
    value
        .and_then(|value| value.get(key))
        .and_then(Value::as_f64)
        .is_some_and(|value| value > 0.0)
}

#[derive(Default)]
struct Evidence {
    counts: HashMap<String, u64>,
    pairs: HashMap<String, Pair>,
}

#[derive(Default)]
struct Pair {
    start: u64,
    terminal: u64,
}

impl Evidence {
    fn record(&mut self, key: String, id: String, start: bool) {
        let pair = self.pairs.entry(id).or_default();
        if start {
            pair.start += 1;
            *self.counts.entry(key).or_default() += 1;
        } else {
            pair.terminal += 1;
        }
    }

    fn count(&self, key: &str) -> u64 {
        self.counts.get(key).copied().unwrap_or_default()
    }
}

fn reconcile(expected: &HashMap<String, &Value>, evidence: Vec<&Value>) -> Value {
    let (mut logical, mut attempts) = (Evidence::default(), Evidence::default());
    for row in evidence {
        let key = operation_key(row);
        let id = format!("{key}:{}", text(row, "operationId"));
        match text(row, "kind") {
            kind @ ("logical-start" | "logical-terminal") => logical.record(key, id, kind == "logical-start"),
            kind @ ("attempt-start" | "attempt-terminal") => {
                attempts.record(key, format!("{id}:{}", text(row, "attemptId")), kind == "attempt-start");
            }
            _ => {}
        }
    }
    if expected.iter().any(|(key, row)| {
        count(row, "logicalOperations") != Some(logical.count(key))
            || count(row, "attempts") != Some(attempts.count(key))
    }) {
        return result("incomplete", "operation-cardinality-mismatch");
    }
    if logical
        .pairs
        .values()
        .chain(attempts.pairs.values())
        .any(|pair| pair.start != 1 || pair.terminal != 1)
    {
        return result("incomplete", "operation-pairing-invalid");
    }
    result("complete", "complete")
}

fn rows(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn count(row: &Value, key: &str) -> Option<u64> {
    row.get(key).and_then(Value::as_u64)
}

fn operation_key(row: &Value) -> String {
    format!("{}\0{}", text(row, "family"), text(row, "operation"))
}

fn result(status: &str, reason: &str) -> Value {
    json!({"status": status, "reason": reason})
}

pub(super) fn validate(effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let marker = effect("marker", Value::Null)?;
    if marker.is_null() {
        return Ok(json!(false));
    }
    if marker.as_f64() != Some(1.0) {
        return Err(invalid_evidence());
    }
    for (key, limit) in [
        ("integrationFamily", 64),
        ("integrationOperation", 64),
        ("operationId", 128),
    ] {
        evidence_text(effect("field", json!(key))?, limit)?;
    }
    let kind = effect("field", json!("kind"))?;
    match kind.as_str() {
        Some("attempt-start" | "attempt-terminal") => validate_attempt(effect)?,
        Some("logical-start" | "logical-terminal") => (),
        _ => return Err(invalid_evidence()),
    }
    if matches!(kind.as_str(), Some("attempt-terminal" | "logical-terminal")) {
        validate_terminal(effect)?;
    }
    Ok(json!(true))
}

fn evidence_text(value: Value, limit: usize) -> Result<(), Value> {
    super::bounded_text(&value, limit)
        .map(|_| ())
        .ok_or_else(invalid_evidence)
}

fn validate_attempt(effect: &mut PolicyEffect<'_>) -> Result<(), Value> {
    evidence_text(effect("field", json!("attemptId"))?, 128)?;
    let attempt = effect("field", json!("attemptNumber"))?.as_f64().unwrap_or_default();
    if attempt < 1.0 || !crate::accounting::is_safe_integer(attempt) {
        return Err(invalid_evidence());
    }
    Ok(())
}

fn validate_terminal(effect: &mut PolicyEffect<'_>) -> Result<(), Value> {
    let status = effect("field", json!("status"))?;
    if !matches!(
        status.as_str(),
        Some("success" | "error" | "aborted" | "rejected" | "unknown")
    ) {
        return Err(invalid_evidence());
    }
    if effect("field", json!("durationMs"))?
        .as_f64()
        .is_none_or(|duration| duration < 0.0)
    {
        return Err(invalid_evidence());
    }
    let code = effect("optional", json!("errorCode"))?;
    if let Some(code) = code.get(0) {
        evidence_text(code.clone(), 128)?;
    }
    Ok(())
}

fn invalid_evidence() -> Value {
    crate::io::bridge::policy_fault("TypeError", "Invalid integration evidence")
}
