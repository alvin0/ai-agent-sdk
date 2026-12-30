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

pub(crate) const DEFAULT_PENDING: u32 = 1024;

pub(crate) fn pending_limit(name: &str, limit: Option<u64>) -> Result<u64, String> {
    let value = limit.unwrap_or(u64::from(DEFAULT_PENDING));
    if (1..=9_007_199_254_740_991).contains(&value) {
        Ok(value)
    } else {
        Err(format!("{name} maxPending must be a positive safe integer"))
    }
}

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

/// Receipts of the durable approval journal.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Receipt<D> {
    Opened,
    Saved,
    Decided(D),
}

/// Work requested from the broker and its store.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Journal<D> {
    SavePending,
    AwaitDecision,
    SaveDecision(D),
}

impl<D> Receipt<D> {
    pub(crate) fn next(self) -> Journal<D> {
        match self {
            Self::Opened => Journal::SavePending,
            Self::Saved => Journal::AwaitDecision,
            Self::Decided(value) => Journal::SaveDecision(value),
        }
    }
}

/// A decision can be saved only after both the pending record and the decision are available.
pub async fn persist<D: Clone, E, Save: Future<Output = Result<(), E>>>(
    save_pending: impl Future<Output = Result<(), E>>,
    decide: impl Future<Output = Result<D, E>>,
    save_decision: impl FnOnce(D) -> Save,
) -> Result<D, E> {
    let mut pending = std::pin::pin!(save_pending);
    let mut answer = std::pin::pin!(decide);
    let mut request: Journal<D> = Receipt::Opened.next();
    loop {
        request = match request {
            Journal::SavePending => {
                pending.as_mut().await?;
                Receipt::Saved.next()
            }
            Journal::AwaitDecision => Receipt::Decided(answer.as_mut().await?).next(),
            Journal::SaveDecision(value) => {
                save_decision(value.clone()).await?;
                return Ok(value);
            }
        };
    }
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
