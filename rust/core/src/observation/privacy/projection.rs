//! Bounded event facts may be retained without a second projection
//! only when the full sanitizer would preserve every field.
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

const ENVELOPE: [&str; 11] = [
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
];

fn unchanged(record: &Value) -> bool {
    stable_fields(record, true)
}

fn stable_fields(record: &Value, nested: bool) -> bool {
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
                    Value::Object(_) if nested && matches!(key.as_str(), "reported" | "fields") => {
                        stable_fields(v, false)
                    }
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
                "sdkName" | "runtime" | "runtimeId" | "sdkVersion" | "serviceName" | "serviceVersion"
            ) && v.as_str().is_some_and(|s| s.len() <= MAX_STRING)
        })
    {
        return None;
    }
    Some(())
}

pub(in crate::observation) fn prepare(event: &Value, resource: &Value) -> Option<(Value, usize)> {
    if event.is_object() && defer(event, resource) {
        let mut output = event.clone();
        output.as_object_mut()?.insert("resource".into(), resource.clone());
        let size = bytes(&output);
        return (size <= MAX_BYTES).then_some((output, size));
    }
    check_resource(event, resource)?;
    flat(event, resource.clone())
}

// A bus admits a sanitized resource, while the local report retains the supplied resource.
// Keep the same field order and omission of non-string optional names as State::resource.
pub(in crate::observation) fn bus(event: &Value) -> Option<(Value, usize)> {
    let resource = event.get("resource")?;
    let version = resource.get("sdkVersion")?.as_str()?;
    let runtime = resource.get("runtime")?;
    if resource.get("sdkName")? != "ai-agent-sdk"
        || version.is_empty()
        || version.len() > MAX_STRING
        || !matches!(runtime.as_str()?, "browser" | "edge" | "node" | "unknown")
    {
        return None;
    }
    let mut output = Map::with_capacity(5);
    output.insert("sdkName".into(), "ai-agent-sdk".into());
    output.insert("sdkVersion".into(), version.into());
    for key in ["serviceName", "serviceVersion"] {
        if let Some(text) = resource.get(key).and_then(Value::as_str) {
            if text.len() > MAX_STRING {
                return None;
            }
            output.insert(key.into(), text.into());
        }
    }
    output.insert("runtime".into(), runtime.clone());
    flat(event, Value::Object(output))
}

fn flat(event: &Value, resource: Value) -> Option<(Value, usize)> {
    if !super::super::local::canonical_date(event.get("occurredAt")?.as_str()?)
        || event.get("schemaVersion")?.as_u64() != Some(1)
        || !valid_id(event.get("eventId")?, 32)
        || !delivery_correlation(event)
        || !unchanged(event.get("correlation")?)
        || !unchanged(event.get("data")?)
    {
        return None;
    }
    discriminators(event.get("name")?, event.get("phase")?, event.get("priority")?).ok()?;
    clock(event.get("sequence")?, event.get("monotonicMs")?).ok()?;
    let mut output = Map::with_capacity(11);
    for key in ENVELOPE {
        output.insert(key.to_owned(), event.get(key)?.clone());
    }
    output.insert("resource".into(), resource);
    let output = Value::Object(output);
    let size = bytes(&output);
    (size <= MAX_BYTES).then_some((output, size))
}

// The estimate reserves six bytes per UTF-8 byte for escaping and ample room for
// punctuation, numeric values and fixed field names. Deferral never changes the
// result of an event size check. Large or non-flat events use the full sanitizer.
fn reserve(record: &Value, remaining: &mut usize) -> Option<()> {
    reserve_fields(record, remaining, true)
}

fn reserve_fields(record: &Value, remaining: &mut usize, nested: bool) -> Option<()> {
    let fields = record.as_object()?;
    for (key, value) in fields {
        let size = match value {
            Value::String(text) => text.len().saturating_mul(6),
            Value::Number(_) | Value::Bool(_) | Value::Null => 32,
            Value::Object(_) if nested => {
                reserve_fields(value, remaining, false)?;
                2
            }
            _ => return None,
        };
        let field = key.len().saturating_mul(6).saturating_add(size).saturating_add(8);
        *remaining = remaining.checked_sub(field)?;
    }
    Some(())
}

struct Fields<'a> {
    id: &'a Value,
    sequence: &'a Value,
    name: &'a Value,
    phase: &'a Value,
    at: &'a Value,
    monotonic: &'a Value,
    resource: &'a Value,
    correlation: &'a Value,
    data: &'a Value,
}

impl<'a> Fields<'a> {
    fn read(event: &'a Value) -> Option<Self> {
        if let Some(parts) = event.as_array() {
            let [id, sequence, name, phase, at, monotonic, resource, correlation, data] = parts.as_slice() else {
                return None;
            };
            return Some(Self {
                id,
                sequence,
                name,
                phase,
                at,
                monotonic,
                resource,
                correlation,
                data,
            });
        }
        // Session tickets already have the canonical envelope. Arbitrary host
        // events may contain extra properties or a different property order.
        if !event.as_object()?.keys().map(String::as_str).eq(ENVELOPE)
            || event.get("schemaVersion")?.as_u64() != Some(1)
            || event.get("priority")? != "critical"
        {
            return None;
        }
        Some(Self {
            id: event.get("eventId")?,
            sequence: event.get("sequence")?,
            name: event.get("name")?,
            phase: event.get("phase")?,
            at: event.get("occurredAt")?,
            monotonic: event.get("monotonicMs")?,
            resource: event.get("resource")?,
            correlation: event.get("correlation")?,
            data: event.get("data")?,
        })
    }

    fn eligible(&self, resource: &Value) -> Option<()> {
        if self.resource != resource
            || resource.get("sdkName")? != "ai-agent-sdk"
            || resource.get("sdkVersion")?.as_str()?.is_empty()
            || !matches!(
                resource.get("runtime")?.as_str()?,
                "browser" | "edge" | "node" | "unknown"
            )
            || !valid_id(self.id, 32)
            || !super::super::local::canonical_date(self.at.as_str()?)
            || !super::envelope::valid_correlation(self.correlation)
            || !unchanged(self.correlation)
            || !unchanged(self.data)
        {
            return None;
        }
        discriminators(self.name, self.phase, &Value::String("critical".into())).ok()?;
        clock(self.sequence, self.monotonic).ok()?;
        let mut remaining = MAX_BYTES.checked_sub(1024)?;
        reserve(resource, &mut remaining)?;
        reserve(self.correlation, &mut remaining)?;
        reserve(self.data, &mut remaining)
    }
}

/// Check whether a captured SDK event can be stored unchanged.
pub(in crate::observation) fn defer(event: &Value, resource: &Value) -> bool {
    Fields::read(event)
        .and_then(|fields| fields.eligible(resource))
        .is_some()
}
