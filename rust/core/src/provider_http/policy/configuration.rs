use super::{Fault, Host, js_trim, string};
use crate::composition::registry::catalog::{DEFAULT_BYTES, DEFAULT_MODELS};
use crate::provider_http::discovery::{BACKOFF_MS, FRESH_MS, STALE_MS};
use serde_json::{Map, Value, json};

const TRANSPORT: &[(&str, Option<u32>, Bound)] = &[
    ("requestTimeoutMs", None, Bound::Positive),
    ("maxRequestBytes", Some(super::MAX_REQUEST_BYTES), Bound::Integer),
    ("maxResponseBytes", Some(33_554_432), Bound::Integer),
    ("maxResponseChunks", Some(100_000), Bound::Integer),
    ("maxErrorBodyBytes", Some(super::MAX_ERROR_BYTES), Bound::Integer),
    ("requestLoggerTimeoutMs", Some(5_000), Bound::Positive),
];
const CATALOG_SIZE: &[(&str, Option<u32>, Bound)] = &[
    ("maxCatalogModels", Some(DEFAULT_MODELS), Bound::Integer),
    ("maxCatalogBytes", Some(DEFAULT_BYTES), Bound::Integer),
];
const CATALOG_TIME: &[(&str, Option<u32>, Bound)] = &[
    ("catalogTtlMs", Some(FRESH_MS), Bound::Positive),
    ("catalogStaleTtlMs", Some(STALE_MS), Bound::NonNegative),
    ("catalogFailureBackoffMs", Some(BACKOFF_MS), Bound::NonNegative),
];

#[cfg(feature = "js-glue")]
pub(crate) fn catalog_defaults() -> impl Iterator<Item = (&'static str, u64)> {
    CATALOG_TIME
        .iter()
        .chain(CATALOG_SIZE)
        .filter_map(|&(name, value, _)| value.map(|n| (name, u64::from(n))))
}

#[derive(Clone, Copy)]
enum Bound {
    Positive,
    Integer,
    NonNegative,
}

impl Bound {
    fn validate(self, value: &Value, field: &str) -> Result<(), Fault> {
        let valid = value.as_f64().is_some_and(|number| match self {
            Self::Positive => number.is_finite() && number > 0.0,
            Self::Integer => number.fract() == 0.0 && number > 0.0 && number <= 9_007_199_254_740_991.0,
            Self::NonNegative => number.is_finite() && number >= 0.0,
        });
        if valid {
            return Ok(());
        }
        let requirement = match self {
            Self::Positive => "a positive finite number",
            Self::Integer => "a positive safe integer",
            Self::NonNegative => "a non-negative finite number",
        };
        Err(Fault::range(format!("{field} must be {requirement}")))
    }
}

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let source = input.get(0).unwrap_or(&Value::Null);
    let opaque = input.get(1) == Some(&Value::Bool(true));
    match operation {
        "transportLimits" => Ok(Value::Object(bounds(source, opaque, TRANSPORT, host)?)),
        "connectionOptions" => connection_options(source, opaque, host),
        "sseLimits" => sse_limits(host),
        "configuration" => configuration(source, opaque, host),
        "boundedCatalog" => bounded_catalog(input, host),
        "identifier" => {
            let max = input.get(1).and_then(Value::as_u64).unwrap_or_default();
            let label = string(input.get(2));
            let valid = source
                .as_str()
                .is_some_and(|s| !s.is_empty() && js_trim(s) == s && s.len() as u64 <= max);
            if valid {
                Ok(source.clone())
            } else {
                Err(Fault::type_error(format!("{label} must be a bounded non-empty string")))
            }
        }
        _ => {
            let bound = if operation == "positiveInteger" {
                Bound::Integer
            } else {
                Bound::Positive
            };
            bound.validate(source, string(input.get(1)))?;
            Ok(source.clone())
        }
    }
}

fn bounds(
    source: &Value,
    opaque: bool,
    fields: &[(&str, Option<u32>, Bound)],
    host: &mut Host<'_>,
) -> Result<Map<String, Value>, Fault> {
    let mut output = Map::new();
    for (field, default, bound) in fields {
        let raw = if opaque {
            host.call("option", json!(field))?
        } else {
            source
                .get(*field)
                .filter(|value| default.is_none() || !value.is_null())
                .cloned()
                .map_or_else(|| json!([]), |value| json!([value]))
        };
        let value = raw
            .get(0)
            .cloned()
            .unwrap_or_else(|| default.map_or(Value::Null, |n| json!(n)));
        if raw.get(0).is_some() || default.is_some() {
            bound.validate(&value, field)?;
        }
        output.insert((*field).to_owned(), value);
    }
    Ok(output)
}

fn configuration(source: &Value, opaque: bool, host: &mut Host<'_>) -> Result<Value, Fault> {
    let sizes = bounds(source, opaque, CATALOG_SIZE, host)?;
    let models = if opaque {
        host.call("models", json!(sizes))?
    } else if let Some(models) = source.get("models") {
        bounded_catalog(
            &json!([models, sizes.get("maxCatalogModels"), sizes.get("maxCatalogBytes")]),
            host,
        )?
    } else {
        Value::Null
    };
    let spread = if opaque {
        host.call("spread", Value::Null)?
    } else {
        source.clone()
    };
    let time = bounds(source, opaque, CATALOG_TIME, host)?;
    let auth = if opaque {
        host.call("auth", Value::Null)?
    } else {
        let auth = source.get("auth").cloned().unwrap_or_default();
        Value::Array(crate::provider_http::snapshot::schemes(auth, |value| {
            Ok::<_, Fault>(value.as_array().cloned())
        })?)
    };
    let mut output = spread.as_object().cloned().unwrap_or_default();
    output.extend(time);
    output.extend(sizes);
    output.insert("auth".into(), auth);
    if !models.is_null() {
        output.insert("models".into(), models);
    }
    if opaque {
        let optional = host.call("records", Value::Null)?;
        // Rehydration uses the host's original spread, including symbol properties.
        output.insert("records".into(), optional);
    }
    Ok(Value::Object(output))
}

fn bounded_catalog(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let source = input.get(0).unwrap_or(&Value::Null);
    let max_models = input.get(1).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let max_bytes = input.get(2).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let opaque = input.get(3) == Some(&Value::Bool(true));
    let length = if opaque {
        host.call("length", Value::Null)?.as_f64()
    } else {
        source.as_array().map(|models| length_number(models.len()))
    };
    let length = length.ok_or_else(|| Fault::type_error("model catalog must be an array"))?;
    validate_count(length, max_models)?;
    let bytes = if opaque {
        host.call("bytes", Value::Null)?.as_f64().unwrap_or(f64::NAN)
    } else {
        length_number(source.to_string().len())
    };
    validate_bytes(bytes, max_bytes)?;
    Ok(source.clone())
}

pub(crate) fn validate_count(length: f64, max_models: f64) -> Result<(), Fault> {
    if length > max_models {
        return Err(Fault::range(format!(
            "model catalog exceeds maxCatalogModels ({max_models})"
        )));
    }
    Ok(())
}

pub(crate) fn validate_bytes(bytes: f64, max_bytes: f64) -> Result<(), Fault> {
    if bytes > max_bytes {
        return Err(Fault::range(format!(
            "model catalog exceeds maxCatalogBytes ({max_bytes})"
        )));
    }
    Ok(())
}

pub(crate) fn length_number(length: usize) -> f64 {
    u32::try_from(length).map_or(f64::INFINITY, f64::from)
}

// Preflight only immutable captured data. A rejected preflight is deferred to
// the operation where validation, error classes and callbacks are observable.
pub(super) fn plan(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let source = input.get("fields").unwrap_or(&Value::Null);
    let fields = connection_options(source, false, host)?;
    let Ok(transport) = bounds(&fields, false, TRANSPORT, host) else {
        return Ok(Value::Null);
    };
    let discovery = input.get("discovery") == Some(&Value::Bool(true));
    Ok(json!({
        "baseUrl": super::normalized_base(source.get("baseUrl")),
        "emptyCatalog": super::super::configured::empty_catalog(discovery),
        "timeout": source.get("requestTimeoutMs").or_else(|| input.get("timeout")),
        "fields": fields,
        "transport": transport,
    }))
}

fn connection_options(source: &Value, opaque: bool, host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut output = Map::new();
    for (field, default) in CONNECTION_FIELDS {
        let value = if opaque {
            host.call("option", json!(field))?.get(0).cloned()
        } else {
            source.get(field).cloned()
        };
        let value = if default.is_some() {
            value.filter(|v| !v.is_null()).or_else(|| default.map(|v| json!(v)))
        } else {
            value
        };
        if let Some(value) = value {
            output.insert(field.into(), value.clone());
        }
    }
    Ok(Value::Object(output))
}

fn sse_limits(host: &mut Host<'_>) -> Result<Value, Fault> {
    let image = host.call("image", Value::Null)? == Value::Bool(true);
    stream_limits(image, None, host)
}

pub(super) fn stream_limits(image: bool, input: Option<&Value>, host: &mut Host<'_>) -> Result<Value, Fault> {
    let options = [
        ("maxSseEvents", Some(100_000), Bound::Integer),
        (
            "maxSseEventChars",
            Some(crate::provider_http::bounds::event_chars(image)),
            Bound::Integer,
        ),
    ];
    let values = bounds(input.unwrap_or(&Value::Null), input.is_none(), &options, host)?;
    Ok(json!({ "maxEvents": values.get("maxSseEvents"), "maxEventChars": values.get("maxSseEventChars") }))
}

const CONNECTION_FIELDS: [(&str, Option<u32>); 12] = [
    ("streamIdleTimeoutMs", Some(300_000)),
    ("requestTimeoutMs", None),
    ("maxRequestBytes", Some(super::MAX_REQUEST_BYTES)),
    ("maxResponseBytes", Some(33_554_432)),
    ("maxResponseChunks", Some(100_000)),
    ("maxSseEvents", None),
    ("maxSseEventChars", None),
    ("maxErrorBodyBytes", Some(super::MAX_ERROR_BYTES)),
    ("allowInsecureHttp", None),
    ("requestLoggerTimeoutMs", None),
    ("defaultMaxTokens", None),
    ("defaultContextWindow", None),
];
