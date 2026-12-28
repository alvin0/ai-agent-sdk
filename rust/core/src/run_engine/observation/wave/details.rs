use super::{Data, Status};
use crate::run_engine::{Effect, Step, ToolResult, protocol::ToolFailure};
use serde_json::{Map, Value, json};

pub(super) fn tool_data(error: Option<&ToolFailure>) -> Data {
    error.map_or_else(Map::new, |error| {
        Map::from_iter([(
            "error".into(),
            json!({ "type": "ToolError", "code": error.code, "message": error.message }),
        )])
    })
}

/// The step still resolves context sections.
pub(super) fn resolves_context(step: &Step) -> bool {
    step.effects.iter().any(|effect| {
        matches!(
            effect,
            Effect::ResolveContext { .. }
                | Effect::ResolveProgramContexts { .. }
                | Effect::CaptureModelCatalog { context_only: true, .. }
        )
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
