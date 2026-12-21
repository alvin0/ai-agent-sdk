//! An already materialized, flat embedding event has no host descriptors.
//! Admit it directly only when privacy would preserve every field unchanged.
//! Anything requiring projection goes through the normal sanitizer.
use super::{CONTENT, MAX_BYTES, MAX_FIELDS, MAX_KEY, MAX_STRING, SECRET, envelope::delivery_correlation};
use crate::{
    js_json_utf16::units,
    observation::{
        local::bytes,
        validation::{clock, discriminators, valid_id},
    },
    observation_keys::{normalize_observation_key, observation_key_flags, redact_inline_secrets},
};
use serde_json::{Map, Value};

fn unchanged(record: &Value) -> bool {
    record.as_object().is_some_and(|fields| {
        fields.len() <= MAX_FIELDS
            && fields.iter().all(|(key, v)| {
                if key.len() > MAX_KEY
                    || observation_key_flags(&normalize_observation_key(key)) & (CONTENT | SECRET) != 0
                {
                    return false;
                }
                match v {
                    Value::String(text) => {
                        text.len() <= MAX_STRING
                            && (!text.contains(['B', 'b', ':', '=']) || redact_inline_secrets(&units(text)).is_none())
                    }
                    Value::Number(n) => n.as_f64().is_some_and(f64::is_finite),
                    Value::Bool(_) | Value::Null => true,
                    _ => false,
                }
            })
    })
}

fn check_resource(event: &Value, resource: &Value) -> Option<()> {
    if event.get("resource")? != resource
        || resource.get("sdkName")? != "ai-agent-sdk"
        || !matches!(
            resource.get("runtime")?.as_str()?,
            "browser" | "edge" | "node" | "unknown"
        )
        || resource.get("sdkVersion")?.as_str()?.is_empty()
        || !resource.as_object()?.iter().all(|(key, v)| {
            matches!(
                key.as_str(),
                "sdkName" | "runtime" | "sdkVersion" | "serviceName" | "serviceVersion"
            ) && v.as_str().is_some_and(|s| s.len() <= MAX_STRING)
        })
    {
        return None;
    }
    Some(())
}

pub(in crate::observation) fn prepare(event: &Value, resource: &Value) -> Option<(Value, usize)> {
    if !matches!(
        event.get("name")?.as_str()?,
        "sdk.embedding.batch" | "sdk.embedding.call"
    ) || !super::super::local::canonical_date(event.get("occurredAt")?.as_str()?)
        || event.get("schemaVersion")?.as_u64() != Some(1)
        || !valid_id(event.get("eventId")?, 32)
        || !delivery_correlation(event)
        || !unchanged(event.get("correlation")?)
        || !unchanged(event.get("data")?)
    {
        return None;
    }
    check_resource(event, resource)?;
    discriminators(event.get("name")?, event.get("phase")?, event.get("priority")?).ok()?;
    clock(event.get("sequence")?, event.get("monotonicMs")?).ok()?;
    let mut output = Map::with_capacity(11);
    for key in [
        "schemaVersion",
        "eventId",
        "sequence",
        "name",
        "phase",
        "occurredAt",
        "monotonicMs",
        "priority",
        "resource",
        "correlation",
        "data",
    ] {
        output.insert(key.to_owned(), event.get(key)?.clone());
    }
    let output = Value::Object(output);
    let size = bytes(&output);
    (size <= MAX_BYTES).then_some((output, size))
}
