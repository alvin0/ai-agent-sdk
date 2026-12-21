use super::{journal_policy, positive};
use crate::io::bridge::sync_policy::{Fault, Host};
use crate::observation::string;
use serde_json::{Map, Value, json};

const LIMITS: [(&str, u64); 5] = [
    ("maxSegmentBytes", 64 * 1024 * 1024),
    ("maxRetainedBytes", 1024 * 1024 * 1024),
    ("acknowledgedRetentionMs", 7 * 24 * 60 * 60 * 1000),
    ("syncIntervalMs", 100),
    ("syncRecordCount", 256),
];

pub(super) fn dispatch(operation: &str, host: &mut Host<'_>) -> Result<Value, Fault> {
    if operation == "journal.limits" {
        return limits(host).map(Value::Object);
    }
    if host("isOptions", Value::Null)? != Value::Bool(true) {
        return Err(Fault::invalid("journal options are required"));
    }
    let mode = host("field", json!("mode"))?;
    let boundaries = journal_policy("journal.boundary", &mode, host)?;
    let mut id = host("field", json!("id"))?;
    if id.is_null() {
        id = json!("journal");
    }
    journal_policy("journal.id", &id, host)?;
    let root = host("field", json!("rootDir"))?;
    if crate::provider_http::policy::js_trim(string(Some(&root))).is_empty() {
        return Err(Fault::invalid(
            "observation journal rootDir must be explicit and non-empty",
        ));
    }
    for name in ["now", "segmentId"] {
        if host("validCallback", json!(name))? != Value::Bool(true) {
            return Err(Fault::invalid(format!("journal {name} must be a function")));
        }
    }
    let mut output = json!({
        "id": id, "rootDir": host("field", json!("rootDir"))?, "mode": host("field", json!("mode"))?,
    });
    if let Some(map) = output.as_object_mut() {
        map.extend(limits(host)?);
        map.insert("supportedBoundaries".into(), boundaries);
    }
    Ok(output)
}

fn limits(host: &mut Host<'_>) -> Result<Map<String, Value>, Fault> {
    let mut output = Map::new();
    for (field, default) in LIMITS {
        let mut value = host("limit", json!(field))?;
        if value.is_null() {
            value = json!(default);
        }
        output.insert(field.into(), positive(&json!({"value": value, "field": field}))?);
    }
    for name in ["now", "segmentId"] {
        host("captureCallback", json!(name))?;
    }
    Ok(output)
}
