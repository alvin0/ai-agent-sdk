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
    Observed {
        #[serde(rename = "timedOut")]
        timed_out: bool,
        aborted: bool,
        returned: bool,
        threw: bool,
        label: Option<String>,
        output: Option<Value>,
    },
}

impl From<CallbackReceipt> for Outcome {
    fn from(value: CallbackReceipt) -> Self {
        match value {
            CallbackReceipt::Returned { output } => Self {
                label: None,
                output: Ok(output),
            },
            CallbackReceipt::Observed {
                timed_out: false,
                aborted: false,
                returned: true,
                threw: false,
                output: Some(output),
                label,
            } => Self {
                label,
                output: Ok(output),
            },
            CallbackReceipt::Observed { label, .. } => Self {
                label,
                output: Err("the hook gave no output".into()),
            },
        }
    }
}
