//! Accounting outcomes at the turn boundary, shared by direct turn drivers.
use crate::run_engine::report::Status;

/// The operation associated with the next application effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountHook {
    /// A callback in progress.
    Open(&'static str),
    /// The tool checkpoint callback runs before the operation is opened.
    AfterCheckpoint,
    /// No operation for this effect.
    None,
}

impl AccountHook {
    /// Select a turn operation for a wire effect or the corresponding typed host action.
    pub fn select(kind: &str, terminal: Option<&str>) -> Self {
        match kind {
            "beforeStep" => Self::Open("beforeStep"),
            "requestError" => Self::Open("onRequestError"),
            "afterToolBatch" => Self::Open("afterToolBatch"),
            "checkpointModel" => Self::Open("checkpoint"),
            "checkpointTool" => Self::AfterCheckpoint,
            "terminalHook" if terminal == Some("beforeCompletion") => Self::Open("beforeCompletion"),
            "terminalHook" if terminal == Some("onTurnEnd") => Self::Open("onTurnEnd"),
            _ => Self::None,
        }
    }

    /// The host reports a callback failure independently of any turn-level failure.
    pub fn hook_result<T>(failure: Option<T>, callback_failed: bool) -> Option<T> {
        failure.filter(|_| callback_failed)
    }

    /// A deep turn includes an internal completion check if no user callback performed it.
    pub fn complete(deep: bool, checked: bool) -> Option<&'static str> {
        (deep && !checked).then_some("onTurnEnd")
    }

    /// True when this callback performs the completion check.
    pub fn checks(self) -> bool {
        self == Self::Open("onTurnEnd")
    }
}

impl Status {
    /// The terminal outcome of a caller-owned turn.
    pub fn turn_failure(failed: bool, aborted: bool) -> Self {
        if aborted {
            Self::Aborted
        } else if failed {
            Self::Error
        } else {
            Self::Success
        }
    }

    /// A denial completes the wait normally. Withdrawal or cancellation takes precedence over a rejection.
    pub fn approval(failed: bool, withdrawn: bool, aborted: bool) -> Self {
        Self::turn_failure(failed, withdrawn || aborted)
    }

    /// Wire name of the terminal state.
    pub fn label(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Error => "error",
            Self::Aborted => "aborted",
            Self::Rejected => "rejected",
            Self::Unknown => "unknown",
        }
    }
}
