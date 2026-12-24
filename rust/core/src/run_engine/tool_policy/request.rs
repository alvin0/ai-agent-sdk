//! The request that the approver of the application gets.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApprovalRequest {
    approval_request_id: String,
    provider_call_id: String,
    run_id: String,
    conversation_id: String,
    call_id: String,
    tool_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    args: Option<Value>,
    /// Any value that the callback gave as its reason.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    reason: Option<Value>,
    turn: u32,
    step: u32,
}

impl ApprovalRequest {
    pub(in crate::run_engine) fn observation_identity(&self) -> (&str, &str) {
        (&self.call_id, &self.tool_name)
    }
}

/// `null` is a value, not a missing field.
fn present<'de, D: serde::Deserializer<'de>>(decoder: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(decoder).map(Some)
}
