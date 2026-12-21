use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::{Value, json};

fn configuration(message: impl Into<String>) -> Value {
    policy_fault("EmbeddingError", message)
}

pub(super) fn capacity(input: &Value) -> PolicyResult {
    if input.is_null() {
        return Ok(json!(64));
    }
    if input.as_f64().is_some_and(|limit| limit >= 0.0 && limit.fract() == 0.0) {
        return Ok(input.clone());
    }
    Err(configuration("`maxCachedHandles` must be a non-negative integer"))
}

pub(super) fn capture(input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    if input != "object" {
        return Err(configuration("`embeddingModel()` requires an options object"));
    }
    let fallback = effect("fallback", Value::Null)? != "undefined";
    for field in ["provider", "model"] {
        identifier(field, effect("required", json!(field))?)?;
    }
    for field in ["dimensions", "truncation", "expectedSpace", "concurrency"] {
        effect("optional", json!(field))?;
    }
    for field in ["batchLimits", "cache"] {
        let kind = effect("optional", json!(field))?;
        if kind != "absent" {
            if kind != "object" {
                return Err(configuration(format!(
                    "`{field}` must be an object when it is provided"
                )));
            }
            effect("clone", json!(field))?;
        }
    }
    let compatibility = effect("compatibilityIdentity", Value::Null)?;
    if let Some(value) = compatibility.get("value") {
        identifier("compatibilityIdentity", value.clone())?;
    }
    if fallback {
        if effect("fallbackArray", Value::Null)? != true {
            return Err(configuration("`fallback` must be an array when it is provided"));
        }
        effect("cloneFallback", Value::Null)?;
    }
    Ok(Value::Null)
}

fn identifier(field: &str, value: Value) -> Result<(), Value> {
    if value.as_str().is_some_and(|identifier| !identifier.is_empty()) {
        Ok(())
    } else {
        Err(configuration(format!(
            "`embeddingModel()` requires a non-empty `{field}`"
        )))
    }
}

pub(super) fn key(input: &Value) -> PolicyResult {
    let Some(options) = input.as_array() else {
        return Ok(Value::Null);
    };
    let [
        provider,
        model,
        dimensions,
        truncation,
        space,
        concurrency,
        limits,
        cache,
        identity,
        fallback,
    ] = options.as_slice()
    else {
        return Ok(Value::Null);
    };
    if !optional(dimensions, Value::is_number)
        || !optional(truncation, Value::is_string)
        || !optional(space, Value::is_string)
        || !optional(concurrency, Value::is_number)
        || !optional(limits, valid_limits)
        || !optional(cache, valid_cache)
        || !optional(fallback, valid_fallback)
    {
        return Ok(Value::Null);
    }
    let key = json!([
        provider,
        model,
        dimensions,
        truncation,
        space,
        concurrency,
        limits,
        cache,
        identity,
        fallback
    ]);
    Ok(key)
}

fn optional(value: &Value, valid: impl FnOnce(&Value) -> bool) -> bool {
    value.is_null() || valid(value)
}

fn valid_limits(value: &Value) -> bool {
    let Some([items, tokens, bytes, estimator]) = value.as_array().map(Vec::as_slice) else {
        return false;
    };
    [items, tokens, bytes]
        .into_iter()
        .all(|value| optional(value, Value::is_number))
        && optional(estimator, Value::is_string)
}

fn valid_cache(value: &Value) -> bool {
    matches!(value.as_array().map(Vec::as_slice), Some([scope, store]) if scope.is_string() && store.is_string())
}

fn valid_fallback(value: &Value) -> bool {
    value.as_array().is_some_and(|rows| rows.iter().all(valid_cache))
}

pub(super) fn capture_key(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut fields = input.as_array().cloned().unwrap_or_default();
    for name in ["dimensions", "truncation", "expectedSpace", "concurrency"] {
        fields.push(host("value", json!(name))?);
    }
    let mut limits = Value::Null;
    if host("present", json!("batchLimits"))? == true {
        limits = json!([
            host("limit", json!("maxItems"))?,
            host("limit", json!("maxTokens"))?,
            host("limit", json!("maxBytes"))?,
            host("limit", json!("estimateTokens"))?,
        ]);
    }
    fields.push(limits);
    fields.push(if host("present", json!("cache"))? == true {
        host("cache", Value::Null)?
    } else {
        Value::Null
    });
    fields.push(host("value", json!("compatibilityIdentity"))?);
    fields.push(if host("present", json!("fallback"))? == true {
        host("fallback", Value::Null)?
    } else {
        Value::Null
    });
    let key = key(&Value::Array(fields))?;
    Ok(if key.is_null() {
        Value::Null
    } else {
        json!(key.to_string())
    })
}
