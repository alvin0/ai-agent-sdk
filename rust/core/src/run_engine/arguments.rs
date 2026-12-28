//! The arguments of a tool that the engine runs itself.
use super::{
    protocol::ToolFailure,
    wire::{WireFault, decode},
};
use serde_json::{Value, json};

/// A model can leave out the arguments of a call that needs none.
pub(super) fn read(raw: &str) -> Result<Value, ToolFailure> {
    let raw = crate::provider_http::policy::js_trim(raw);
    if raw.is_empty() {
        return Ok(json!({}));
    }
    decode(raw).map_err(|error| match error {
        WireFault::Input(error) => ToolFailure {
            extra: Default::default(),
            code: "MALFORMED_ARGUMENTS".into(),
            message: format!(
                "arguments were not valid JSON: {}",
                crate::js_json::syntax::message(raw, &error)
            ),
        },
        error => ToolFailure {
            extra: Default::default(),
            code: "INVALID_ARGUMENTS".into(),
            message: format!("invalid arguments: {error}"),
        },
    })
}
