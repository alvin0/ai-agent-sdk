use crate::{
    io::bridge::policy::{Effect, Fault},
    js_text::is_js_whitespace,
};
use serde_json::{Value, json};

pub fn validate(root: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if root != true {
        return Err(Fault::new("Error", "submit_result arguments must be an object"));
    }
    if host("summaryIsString", Value::Null)? != true || !nonempty(&host("summary", Value::Null)?) {
        return Err(Fault::new("Error", "summary must be a non-empty string"));
    }
    if host("evidenceIsArray", Value::Null)? != true {
        return Err(evidence_error());
    }
    let length = host("evidenceLength", Value::Null)?.as_u64().unwrap_or_default();
    for index in 0..length {
        let value = host("evidenceItem", json!(index))?;
        if value != true && !nonempty(&value) {
            return Err(evidence_error());
        }
    }
    Ok(Value::Null)
}

fn nonempty(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|text| text.encode_utf16().any(|unit| !is_js_whitespace(unit)))
}

fn evidence_error() -> Fault {
    Fault::new("Error", "evidence must be an array of non-empty strings")
}
