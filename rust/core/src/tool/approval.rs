//! Admission and durable journal ordering for interactive tool approvals.

use crate::io::{AbortSignal, Host, HostError, Value};
use std::{fmt, future::Future};

#[derive(Debug, PartialEq, Eq)]
pub enum AdmissionError {
    Stale,
    Duplicate(String),
    Capacity(u64),
}

impl AdmissionError {
    pub fn message(&self, broker: &str) -> String {
        match self {
            Self::Stale => format!("{broker} request must be fresh and SDK-issued"),
            Self::Duplicate(id) => format!("{broker} request '{id}' is already pending"),
            Self::Capacity(max) => format!("{broker} broker reached its {max}-request limit"),
        }
    }
}

impl fmt::Display for AdmissionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message("approval"))
    }
}

impl std::error::Error for AdmissionError {}

/// Check admission in the order the broker observes identity, cancellation, and occupancy.
pub fn admit<E>(
    (fresh, max): (bool, u64),
    aborted: impl FnOnce() -> Result<bool, E>,
    duplicate: impl FnOnce() -> Result<Option<String>, E>,
    occupancy: impl FnOnce() -> Result<u64, E>,
) -> Result<Result<bool, AdmissionError>, E> {
    if !fresh {
        return Ok(Err(AdmissionError::Stale));
    }
    if aborted()? {
        return Ok(Ok(false));
    }
    if let Some(id) = duplicate()? {
        return Ok(Err(AdmissionError::Duplicate(id)));
    }
    if occupancy()? >= max {
        return Ok(Err(AdmissionError::Capacity(max)));
    }
    Ok(Ok(true))
}

/// A decision can be saved only after both the pending record and the decision are available.
pub async fn persist<D: Clone, E, Save: Future<Output = Result<(), E>>>(
    save_pending: impl Future<Output = Result<(), E>>,
    decide: impl Future<Output = Result<D, E>>,
    save_decision: impl FnOnce(D) -> Save,
) -> Result<D, E> {
    save_pending.await?;
    let decision = decide.await?;
    save_decision(decision.clone()).await?;
    Ok(decision)
}

/// Use a host journal and a decision future that observes the caller's cancellation signal.
pub async fn persist_with_host(
    host: &impl Host,
    signal: &AbortSignal,
    request: Value,
    decide: impl Future<Output = Result<Value, HostError>>,
) -> Result<Value, HostError> {
    let pending = request.clone();
    persist(
        async { host.call("savePending", pending, signal).await.map(drop) },
        decide,
        |decision| async move {
            host.call("saveDecision", serde_json::json!([request, decision]), signal)
                .await
                .map(drop)
        },
    )
    .await
}
