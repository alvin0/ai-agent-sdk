//! Invocation facts borrowed from a publication, owned only for the lifetime of an application hook.
use super::{Cancel, Error, Usage};
use crate::run_engine::{
    Completion, EffectId, FailureDiagnostic, HistoryEvent, history_log::Snapshot, history_surface::Operation,
    session::hook_timing::Timing,
};
use serde::Serialize;
use std::{sync::Arc, time::Duration};

/// A point-in-time view of committed history, before projection into provider messages.
#[derive(Clone, Serialize)]
pub struct HookSnapshot {
    version: u8,
    entries: Arc<[HookEntry]>,
}

impl Default for HookSnapshot {
    fn default() -> Self {
        Self {
            version: 1,
            entries: Arc::default(),
        }
    }
}

/// A history event with its original position and effect on the visible conversation.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookEntry {
    /// One-based original sequence number.
    pub seq: u64,
    /// Event as recorded, including tool calls still in flight.
    pub event: HistoryEvent<u64, Usage>,
    /// Projection operation, normally append.
    pub surface_op: Operation,
    #[serde(skip)]
    kind: &'static str,
}

impl HookEntry {
    /// Stable event name, such as `user` or `tool-call`.
    pub fn kind(&self) -> &'static str {
        self.kind
    }
}

impl HookSnapshot {
    /// Read the retained rows, oldest first. Empty before the first recorded input.
    pub fn entries(&self) -> &[HookEntry] {
        &self.entries
    }

    pub(in crate::run_engine::session) fn capture(snapshot: Snapshot<'_>) -> Self {
        let entries = snapshot
            .entries
            .iter()
            .map(|row| HookEntry {
                seq: u64::from(row.seq.value()),
                kind: row.kind(),
                event: row.event(),
                surface_op: row.surface_op.clone(),
            })
            .collect();
        Self {
            version: snapshot.version,
            entries,
        }
    }
}

/// A single application hook issued by the engine. No deadline unless requested.
#[derive(Default)]
pub struct HookFrame {
    /// History at issue, empty for callbacks that do not receive it.
    pub snapshot: HookSnapshot,
    /// Whether only confirmation tools are available.
    pub finalizing: bool,
    /// The private cancellation scope. Never use this signal for subsequent work.
    pub cancel: Cancel,
    pub(in crate::run_engine::session) timing: Option<Timing>,
}

impl HookFrame {
    /// Delay until the invocation should be interrupted. None by default.
    pub fn timeout(&self) -> Option<Duration> {
        self.timing
            .as_ref()?
            .timeout_ms
            .map(|ms| Duration::from_millis(u64::from(ms)))
    }

    /// Signal cancellation and obtain the time allowed for cleanup.
    pub fn interrupt(&self) -> Duration {
        self.cancel.cancel("turn hook timed out");
        let ms = self.timing.as_ref().map_or(30_000, |timer| timer.teardown_ms);
        Duration::from_millis(crate::run_engine::hook_port::teardown_wait(ms))
    }

    /// Resolve a timeout after polling for bounded teardown.
    pub fn expired(&self, settled: bool) -> Error {
        let Some(timer) = self.timing.as_ref() else {
            return Error::host("missing hook timer");
        };
        let (code, message) = crate::run_engine::hook_port::expiry(
            &timer.name,
            u64::from(timer.timeout_ms.unwrap_or_default()),
            timer.teardown_ms,
            settled,
        );
        Error::Hook {
            code: code.into(),
            message,
        }
    }
}

impl Error {
    pub(in crate::run_engine) fn hook_diagnostic(self) -> FailureDiagnostic {
        match self {
            Self::Hook { code, message } => FailureDiagnostic::new("HookError", message, Some(code)),
            other => FailureDiagnostic::new("HookError", other.to_string(), None),
        }
    }
}

impl Completion {
    /// Fail the run when a regular turn hook rejects. Checkpoints have their own failure receipts.
    pub fn hook_failed(id: EffectId, error: Error) -> Self {
        Self::Failure {
            id,
            error: 0,
            diagnostic: Some(error.hook_diagnostic()),
            call_id: None,
            aborted: false,
            skills: false,
        }
    }

    /// Report persistence of a tool invocation before allowing the body to run.
    pub fn tool_checkpoint(id: EffectId, result: Result<(), Error>) -> Self {
        let diagnostic = result.err().map(Error::hook_diagnostic);
        Self::ToolCheckpoint {
            id,
            failure: diagnostic.as_ref().map(|d| d.message().into()),
            diagnostic,
        }
    }
}
