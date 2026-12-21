//! Classify callback completion only after the host reports both cancellation sources.
use super::ResultKind;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum CallbackReceipt {
    Returned {
        output: Value,
    },
    Failed {
        message: String,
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

impl From<CallbackReceipt> for ResultKind {
    fn from(value: CallbackReceipt) -> Self {
        match value {
            CallbackReceipt::Returned { output } => Self::Returned { output },
            CallbackReceipt::Failed { message } => Self::Failed { message },
            CallbackReceipt::Observed {
                timed_out: false,
                aborted: false,
                returned: true,
                threw: false,
                output: Some(output),
                ..
            } => Self::Returned { output },
            CallbackReceipt::Observed { label, .. } => Self::Threw { label },
        }
    }
}
