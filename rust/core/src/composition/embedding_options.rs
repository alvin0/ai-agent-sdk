use super::{bounded_text, facade_constants::DEFAULT_EMBEDDING_CONCURRENCY};
use crate::embedding::usable_limit;
use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) const CONFIGURATION: &str = crate::embedding::errors::CONFIGURATION_INVALID;

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    match operation {
        "embeddingConcurrency" => concurrency(input),
        "embeddingHandleDefaults" => defaults(input, host),
        "embeddingCacheCandidate" => Ok(candidate(input)),
        "embeddingCacheOptions" => cache_options(host),
        "embeddingPluginDefinition" => definition(host),
        "embeddingPluginSelection" => selection(input, host),
        "embeddingMethods" => methods(host),
        "embeddingCacheKeyFields" => cache_key(input, host),
        "embeddingPlannerBounds" => planner_bounds(host),
        "embeddingIterator" => {
            if host("async", Value::Null)? == true {
                Ok(json!(0))
            } else if host("sync", Value::Null)? == true {
                Ok(json!(1))
            } else {
                Err(configuration("embedding batch source must be iterable"))
            }
        }
        "embeddingRetryOptions" => {
            if input.get("mode").is_some_and(|mode| mode == "always")
                && input.get("signal") == Some(&Value::Bool(false))
            {
                return Err(configuration("an always retry policy requires an AbortSignal"));
            }
            Ok(Value::Null)
        }
        _ => Err(policy_fault("Error", "Unknown embedding options operation")),
    }
}

fn configuration(message: impl Into<String>) -> Value {
    json!({"code": CONFIGURATION, "message": message.into()})
}

fn cache_options(host: &mut PolicyEffect<'_>) -> PolicyResult {
    if host("present", Value::Null)? != true {
        return Ok(Value::Null);
    }
    if host("scope", Value::Null)?.as_str().is_none_or(str::is_empty) {
        return Err(configuration(
            "Embedding cache requires a non-empty `scope`; there is no default security scope",
        ));
    }
    for field in ["store", "get", "set"] {
        if host(field, Value::Null)? != true {
            return Err(configuration(
                "Embedding cache requires a `store` exposing `get` and `set`",
            ));
        }
    }
    Ok(Value::Null)
}

fn identifier(value: Value, field: &str) -> PolicyResult {
    if value.as_str().is_some_and(|text| !text.is_empty()) {
        Ok(value)
    } else {
        Err(configuration(format!(
            "embedding handle requires a non-empty `{field}`"
        )))
    }
}

fn fallback(mut identity: Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let extent = host("fallback", Value::Null)?;
    if extent.is_null() {
        return Ok(identity);
    }
    if extent != true {
        return Err(configuration(
            "embedding fallback declaration must be a non-empty array",
        ));
    }
    loop {
        let entry = host("next", Value::Null)?;
        if entry.is_null() {
            break;
        }
        if entry != true {
            return Err(configuration(
                "each embedding fallback entry must declare a model and an identity",
            ));
        }
        identifier(host("model", Value::Null)?, "fallback.model")?;
        let entry = identifier(host("identity", Value::Null)?, "fallback.compatibilityIdentity")?;
        if !identity.is_null() && identity != entry {
            return Err(configuration(
                "embedding fallback models must all declare the same compatibilityIdentity",
            ));
        }
        identity = entry;
    }
    Ok(identity)
}

fn concurrency(input: &Value) -> PolicyResult {
    match input.as_f64() {
        Some(value) if usable_limit(value) => Ok(input.clone()),
        _ if input.is_null() => Ok(json!(DEFAULT_EMBEDDING_CONCURRENCY)),
        _ => Err(configuration("embedding concurrency must be a positive integer")),
    }
}

fn defaults(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let value = |key: &str| input.get(key).cloned().unwrap_or_default();
    if !matches!(value("batchLimits").as_str(), Some("undefined" | "object")) {
        return Err(configuration("`batchLimits` must be an object when it is provided"));
    }
    let provider = identifier(value("provider"), "provider")?;
    let model = identifier(value("model"), "model")?;
    let limit = concurrency(&value("concurrency"))?
        .as_f64()
        .unwrap_or_default()
        .min(f64::from(u32::MAX));
    if value("cache") == true {
        cache_options(&mut |key, _| host("cache", json!(key)))?;
    }
    let mut identity = value("compatibilityIdentity");
    if !identity.is_null() {
        identity = identifier(identity, "compatibilityIdentity")?;
    }
    if value("fallback") == true {
        identity = fallback(identity, host)?;
    }
    let truncation = input
        .get("truncation")
        .filter(|value| !value.is_null())
        .cloned()
        .unwrap_or_else(|| json!("reject"));
    let mut output = json!({"provider":provider,"model":model,"truncation":truncation,"concurrency":limit});
    if let Some(record) = output.as_object_mut().filter(|_| !identity.is_null()) {
        record.insert("identity".into(), identity);
    }
    Ok(output)
}

fn candidate(input: &Value) -> Value {
    let facts = crate::embedding::engine::VectorFacts {
        index: 0.,
        width: input.get("width").and_then(Value::as_f64),
        invalid: input
            .get("invalid")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok()),
        truncated: false,
    };
    json!(facts.cacheable(input.get("dimensions").and_then(Value::as_f64).unwrap_or_default()))
}

fn text(value: Value, limit: usize) -> PolicyResult {
    bounded_text(&value, limit)
        .map(|_| value.clone())
        .ok_or_else(|| policy_fault("TypeError", "Invalid bounded composition text"))
}

fn texts(input: &Value, limit: usize, message: &str) -> Result<Vec<Value>, Value> {
    let rows = input
        .as_array()
        .ok_or_else(|| policy_fault("TypeError", "Expected a composition data array"))?;
    let rows = rows
        .iter()
        .map(|value| text(value.clone(), limit))
        .collect::<Result<Vec<_>, _>>()?;
    let unique: HashSet<_> = rows.iter().filter_map(Value::as_str).collect();
    if rows.is_empty() || unique.len() != rows.len() {
        return Err(policy_fault("TypeError", message));
    }
    Ok(rows)
}

fn definition(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let id = text(host("id", Value::Null)?, 256)?;
    let display_name = text(host("displayName", Value::Null)?, 1024)?;
    let family = host("family", Value::Null)?;
    let routes = texts(
        &host("routes", json!(128))?,
        256,
        "Provider route claims must be non-empty and unique",
    )?;
    let default = host("defaultModel", Value::Null)?;
    if !default.is_null() && !default.get("provider").is_some_and(|route| routes.contains(route)) {
        return Err(policy_fault("TypeError", "Provider default model route is not claimed"));
    }
    host("setup", Value::Null)?;
    let mut result = serde_json::Map::new();
    for (key, value) in [
        ("kind", json!("embedding-provider-plugin")),
        ("apiVersion", json!(1)),
        ("id", id),
        ("displayName", display_name),
        ("routes", json!(routes)),
        ("family", family),
        ("defaultModel", default),
    ] {
        if !value.is_null() {
            result.insert(key.to_owned(), value);
        }
    }
    Ok(Value::Object(result))
}

fn selection(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    if input == "logger" {
        for key in ["child", "info", "error"] {
            if host(key, Value::Null)? != true {
                return Err(policy_fault(
                    "TypeError",
                    "Composable embedding provider setup requires a runtime-bound logger",
                ));
            }
        }
        return Ok(Value::Null);
    }
    let routes = host("routes", json!(128))?;
    let routes = if routes.is_null() {
        Value::Null
    } else {
        let rows = texts(
            &routes,
            256,
            "Embedding adapter route selection must be non-empty and unique",
        )?;
        for route in &rows {
            if !input.as_array().is_some_and(|claims| claims.contains(route)) {
                return Err(policy_fault(
                    "TypeError",
                    "Embedding adapter route is not claimed by this plugin",
                ));
            }
        }
        json!(rows)
    };
    let models = host("models", json!(128))?;
    let models = if models.is_null() {
        Value::Null
    } else {
        json!(texts(
            &models,
            1024,
            "Embedding adapter model selection must be non-empty and unique"
        )?)
    };
    Ok(json!([routes, models]))
}

fn methods(host: &mut PolicyEffect<'_>) -> PolicyResult {
    host("abort", Value::Null)?;
    let count = host("claim", Value::Null)?;
    if count.is_null() {
        return Ok(Value::Null);
    }
    let count = count
        .as_u64()
        .ok_or_else(|| policy_fault("TypeError", "Invalid embedding preflight plan"))?;
    for index in 0..count {
        host("abort", Value::Null)?;
        host("capture", json!(index))?;
    }
    host("abort", Value::Null)?;
    Ok(Value::Null)
}

fn planner_bounds(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut bounds = Vec::new();
    for (key, default) in [("maxItems", 96.0), ("maxTokens", 100_000.0), ("maxBytes", 1_048_576.0)] {
        let value = host(key, Value::Null)?.as_f64().filter(|value| usable_limit(*value));
        bounds.push(value.unwrap_or(default));
    }
    Ok(json!(bounds))
}

fn cache_key(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let recipe = if input == "retrieval-query" {
        "queryRecipeRevision"
    } else {
        "documentRecipeRevision"
    };
    let recipe = host("recipe", json!(recipe))?;
    host("post", Value::Null)?;
    let prefix = host("prefix", Value::Null)?;
    let content = host("content", Value::Null)?;
    let bad_packet = || policy_fault("Error", "Invalid embedding cache-key packet");
    let [scope, identity, model, profile, dimensions, kind, revision]: &[Value; 7] = prefix
        .as_array()
        .and_then(|prefix| prefix.as_slice().try_into().ok())
        .ok_or_else(bad_packet)?;
    let fields = [
        scope.as_str(),
        identity.as_str(),
        Some(model.as_str().unwrap_or("none")),
        profile.as_str(),
        input.as_str(),
        recipe.as_str(),
        dimensions.as_str(),
        Some(kind.as_str().unwrap_or_default()),
        Some(revision.as_str().unwrap_or_default()),
    ];
    let content = content.as_array().ok_or_else(bad_packet)?;
    let fields = fields.into_iter().chain(content.iter().map(Value::as_str));
    let fields = fields.map(|field| field.map(|field| String::from_utf16_lossy(&crate::js_json_utf16::units(field))));
    crate::embedding::cache::key_fields(fields)
        .map(|key| json!(key))
        .ok_or_else(bad_packet)
}
