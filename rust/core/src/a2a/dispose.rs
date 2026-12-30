//! Bounded diagnostic returned after shutting down a peer.
use crate::run_engine::resident::UsageCoverage;
use serde::Serialize;

/// The first result of attempting to settle active tasks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DisposeStatus {
    /// All tasks finished.
    Disposed,
    /// Work did not settle within the configured deadline.
    TimedOut,
    /// A worker failed to store its final task.
    Failed,
}

/// Stable shutdown outcome and whether disposal had already begun.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisposeReport {
    /// First disposal outcome.
    pub status: DisposeStatus,
    /// True on every call after the first.
    pub already_disposed: bool,
    /// Content-free support evidence, absent after success.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<DisposeError>,
}

/// Shutdown diagnostics never retain a caller's error or bill model attempts.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisposeError {
    /// Stable error code.
    pub code: &'static str,
    /// Operation that failed.
    pub stage: &'static str,
    /// Public explanation.
    pub message: &'static str,
    /// Always empty for shutdown.
    pub usage_coverage: UsageCoverage,
    /// Always zero for shutdown.
    pub possibly_billed_attempts_without_usage: u32,
}

impl DisposeStatus {
    /// Return the original result on subsequent calls, including its diagnostic.
    pub fn report(self, already_disposed: bool) -> DisposeReport {
        DisposeReport {
            status: self,
            already_disposed,
            error: self.diagnostic(),
        }
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn phase(value: &str) -> Self {
        match value {
            "disposed" => Self::Disposed,
            "timed-out" => Self::TimedOut,
            _ => Self::Failed,
        }
    }

    pub(crate) fn diagnostic(self) -> Option<DisposeError> {
        let (code, message) = match self {
            Self::Disposed => return None,
            Self::TimedOut => ("A2A_DISPOSE_TIMEOUT", "A2A executor cleanup timed out"),
            Self::Failed => ("A2A_DISPOSE_FAILED", "A2A executor cleanup failed"),
        };
        Some(DisposeError {
            code,
            message,
            stage: "a2a-dispose",
            usage_coverage: UsageCoverage::default(),
            possibly_billed_attempts_without_usage: 0,
        })
    }
}
