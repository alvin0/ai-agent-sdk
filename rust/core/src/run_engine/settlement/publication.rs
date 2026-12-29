//! The original failure, a failed release and a failed close are independent
//! receipts. The binding keeps their values and returns only the winning one.
use super::{Decision, terminal};

/// What to publish when delivery and teardown have both finished.
#[derive(serde::Serialize)]
pub struct Disposition {
    action: Decision,
    stopped: &'static str,
    retain: bool,
}

impl Disposition {
    /// A hook interruption leaves the previous outcome intact.
    pub fn from_receipts(failed: bool, release: bool, close: bool, interrupted_hook: bool) -> Self {
        Self {
            action: terminal(failed, release, close),
            stopped: "turn event consumer stopped",
            retain: !interrupted_hook,
        }
    }
}

/// An abort after a completed report must explain its changed status.
pub struct Interruption {
    /// Stable operation error code.
    pub code: &'static str,
    /// Name of the interrupted operation.
    pub stage: &'static str,
    /// Message safe to include in the usage report.
    pub message: &'static str,
    /// Replacement report status.
    pub status: &'static str,
}

impl Interruption {
    /// Leave reports already describing an interrupted run unchanged.
    pub fn after(status: Option<&str>) -> Option<Self> {
        matches!(status, Some("success" | "error")).then_some(Self {
            code: "OPERATION_FAILED",
            stage: "agent-run",
            message: "Agent operation failed",
            status: "aborted",
        })
    }
}
