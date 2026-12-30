//! Classify callback completion only after the host reports both cancellation sources.
use super::Outcome;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum CallbackReceipt {
    Returned {
        output: Value,
    },
    #[serde(rename_all = "camelCase")]
    Observed {
        timed_out: bool,
        aborted: bool,
        returned: bool,
        threw: bool,
        output: Option<Value>,
        /// When the hook started and when it ended.
        window: Option<Value>,
    },
}

impl From<CallbackReceipt> for Outcome {
    fn from(value: CallbackReceipt) -> Self {
        match value {
            CallbackReceipt::Returned { output } => Self {
                output: Some(super::Returned::Captured(output)),
                timed_out: false,
                aborted: false,
                window: None,
            },
            CallbackReceipt::Observed {
                timed_out,
                aborted,
                returned,
                threw,
                output,
                window,
            } => Self {
                output: output
                    .filter(|_| returned && !threw && !timed_out && !aborted)
                    .map(super::Returned::Captured),
                timed_out,
                aborted,
                window: window.and_then(|times| serde_json::from_value(times).ok()),
            },
        }
    }
}
