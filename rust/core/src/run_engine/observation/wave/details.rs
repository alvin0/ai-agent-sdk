use super::{Data, Outcome, Status};
use crate::run_engine::{ToolResult, protocol::ToolFailure};
use serde_json::{Map, Value, json};

pub(super) fn tool_data(error: Option<&ToolFailure>) -> Data {
    error.map_or_else(Map::new, |error| {
        Map::from_iter([(
            "error".into(),
            json!({ "type": "ToolError", "code": error.code, "message": error.message }),
        )])
    })
}

pub(super) fn tool_status(result: &ToolResult) -> Status {
    if result.is_error {
        Status::Error
    } else {
        Status::Success
    }
}

pub(super) fn fields(value: Value) -> Data {
    match value {
        Value::Object(data) => data,
        _ => Map::new(),
    }
}

pub(super) fn reason_name(outcome: &Outcome) -> &'static str {
    use crate::run_engine::Reason;
    match &outcome.reason {
        Reason::Completed => "completed",
        Reason::Aborted => "aborted",
        Reason::UsageUnavailable { .. } => "usage-unavailable",
        Reason::MaxTokens => "max-tokens",
        Reason::BudgetExhausted { .. } => "budget-exhausted",
        Reason::ConcludedByTool { .. } => "concluded-by-tool",
        Reason::Error { .. }
        | Reason::EventBufferOverflow
        | Reason::HistoryLimit { .. }
        | Reason::HostFailure { .. } => "error",
    }
}
