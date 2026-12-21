use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

pub(super) fn is_native(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if host("hasType", Value::Null)? != Value::Bool(true) {
        return Ok(Value::Bool(false));
    }
    Ok(json!(host("type", Value::Null)? == "native"))
}
