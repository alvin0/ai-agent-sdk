use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

const SCALARS: &[&str] = &[
    "provider",
    "model",
    "reasoningEffort",
    "temperature",
    "topP",
    "maxTokens",
    "contextWindow",
];
const LISTS: &[&str] = &["stop", "inputModalities"];

pub(super) fn equal(host: &mut Effect<'_>) -> Result<Value, Fault> {
    for (kind, fields) in [("scalar", SCALARS), ("list", LISTS)] {
        for field in fields {
            if host(kind, json!(field))? != Value::Bool(true) {
                return Ok(Value::Bool(false));
            }
        }
    }
    Ok(Value::Bool(true))
}
