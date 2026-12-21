use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

const PATH_FIELDS: [&str; 4] = ["path", "file", "filename", "file_path"];

/// Read only until the first string path and redact controls before truncating
/// to the JavaScript code-unit limit.
pub fn path_hint(host: &mut Effect<'_>) -> Result<Value, Fault> {
    for field in PATH_FIELDS {
        let value = host("property", json!(field))?;
        if let Some(units) = value.as_array() {
            let hint: Vec<u64> = units
                .iter()
                .take(120)
                .map(|unit| unit.as_u64().unwrap_or_default())
                .map(|unit| if unit < 32 { 32 } else { unit })
                .collect();
            return Ok(json!(hint));
        }
    }
    Ok(Value::Null)
}
