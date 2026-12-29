use super::validation::{OPTIONAL_CORRELATION, traceparent_matches, valid_id};
use serde_json::{Value, json};

pub(super) fn identity(fields: &Value) -> bool {
    let Some(parent) = fields.get("parentSpanId") else {
        return false;
    };
    fields.get("traceId").is_some_and(|id| valid_id(id, 32))
        && fields.get("spanId").is_some_and(|id| valid_id(id, 16))
        && (parent.is_null() || valid_id(parent, 16))
        && fields.get("runId").is_some_and(nonempty)
}

pub(super) fn packet(input: &Value) -> Option<Value> {
    let fields = input.get("correlation")?;
    if !identity(fields) || input.get("hasEnd")? != true {
        return None;
    }
    let header = input.get("traceparent")?;
    if !traceparent_matches(&json!([header, fields.get("traceId")?, fields.get("spanId")?])) {
        return None;
    }
    for key in OPTIONAL_CORRELATION {
        if fields.get(key).is_some_and(|value| !nonempty(value)) {
            return None;
        }
    }
    Some(json!({"correlation": fields, "traceparent": header}))
}

fn nonempty(value: &Value) -> bool {
    value.as_str().is_some_and(|value| !value.is_empty())
}
