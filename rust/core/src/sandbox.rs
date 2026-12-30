pub mod backend;
pub mod commands;
pub mod contract;
mod dispatch;
pub mod environment;
mod exec;
mod fence;
mod grants;
mod json;
pub mod node;
pub mod sampling;
pub use node::call as node_policy;
mod outcome;
mod path;
mod policy;
mod resources;
mod restrictions;
mod shell;

use std::cmp::Ordering;

use serde_json::{Value, json};

pub use policy::{mode_rank, scalar_choice};
pub use resources::decide as decide_resources;

/// Run one portable sandbox operation. The only synchronous host effect is
/// locale comparison of paths. JSON preserves host UTF-16 string identity.
pub fn call(operation: &str, input: &str, mut compare: impl FnMut(&str) -> Ordering) -> String {
    if operation == "restrictionIndex" {
        return restrictions::index(input).unwrap_or_default().to_string();
    }
    if operation == "resolveRestrictionGroups"
        && let Some(packet) = restrictions::project(input)
    {
        return packet;
    }
    let mut collate = |left: &str, right: &str| compare(&json::into_js(json!([left, right]).to_string()));
    let result = serde_json::from_str::<Vec<Value>>(&json::into_rust(input))
        .map_err(|error| error.to_string())
        .and_then(|args| dispatch::call(operation, &args, &mut collate));
    let reply = match result {
        Ok(value) => json!({ "value": value }),
        Err(error) => json!({ "error": error }),
    };
    json::into_js(reply.to_string())
}

/// Parse JSON input whose strings may contain isolated UTF-16 surrogates.
pub fn parse_json(input: &str) -> Result<Value, serde_json::Error> {
    serde_json::from_str(&json::into_rust(input))
}

/// Serialize a value for the JavaScript sandbox transport.
pub fn transport_json(value: &Value) -> String {
    json::into_js(value.to_string())
}
