use crate::io::{AbortSignal, Host, HostError};
use serde_json::{Value, json};

const GENERATION_CHECKS: &[&str] = &[
    "inert-construction",
    "marker-kind-preflight",
    "marker-version-preflight",
    "duplicate-route-preflight",
    "transactional-rollback",
    "success-stream-order",
    "complete-usage",
    "observation-correlation-privacy",
    "idempotent-cleanup",
    "retry-success-accounting",
    "retry-exhaustion-accounting",
    "missing-usage-honesty",
    "malformed-usage-honesty",
    "in-flight-cancellation",
    "bounded-stream-failure",
    "failure-redaction",
    "cleanup-failure-containment",
    "empty-catalog",
    "failed-catalog-explicit-call",
];

/// Run generation conformance checks in report order. The host keeps the original
/// fixture objects and supplies support-safe assertion or timeout detail.
pub async fn run_generation(host: &impl Host, signal: &AbortSignal) -> Result<Value, HostError> {
    let mut checks = Vec::with_capacity(GENERATION_CHECKS.len());
    for id in GENERATION_CHECKS {
        let evidence = host.call("testkit.generationCheck", json!(id), signal).await?;
        let input = json!({ "id": id, "failed": evidence.get("failed"), "detail": evidence.get("detail") });
        checks.push(super::check(&input));
    }
    let embedding = host.call("testkit.embeddingChecks", Value::Null, signal).await?;
    checks.extend(embedding.as_array().into_iter().flatten().cloned());
    let statuses = Value::Array(checks.iter().filter_map(|check| check.get("status").cloned()).collect());
    let mut report = super::report(&statuses);
    if let Some(report) = report.as_object_mut() {
        report.insert("checks".into(), Value::Array(checks));
    }
    Ok(report)
}

/// Drive the embedding suite in the same order for Cargo and npm hosts.
pub async fn run_embedding(host: &impl Host, signal: &AbortSignal) -> Result<Value, HostError> {
    for id in super::scripting::EMBEDDING_CHECKS {
        host.call("testkit.embeddingCheck", json!(id), signal).await?;
    }
    Ok(Value::Null)
}
