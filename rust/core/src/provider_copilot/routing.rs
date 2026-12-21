use super::{catalog::put, sdk, text};
use crate::provider_http::policy::{Fault, Host};
use serde_json::{Value, json};

pub(crate) fn router(input: &Value) -> Result<Value, Fault> {
    if let Some(overrides) = input.get("overrides").and_then(Value::as_object) {
        for (model, endpoint) in overrides {
            if !matches!(endpoint.as_str(), Some("responses" | "chat-completions")) {
                return Err(sdk(
                    "COPILOT_ENDPOINT_OVERRIDE_INVALID",
                    format!(
                        "Copilot endpoint override for model '{model}' must be one of 'responses', 'chat-completions'"
                    ),
                ));
            }
        }
    }
    let prefixes = input.get("prefixes").and_then(Value::as_array).map_or_else(
        || vec!["codex-".to_owned(), "gpt-5".to_owned()],
        |list| {
            list.iter()
                .filter_map(Value::as_str)
                .filter(|prefix| !prefix.is_empty())
                .map(str::to_lowercase)
                .collect()
        },
    );
    Ok(json!({ "prefixes": prefixes, "overrides": input.get("overrides") }))
}

pub(crate) fn route(input: &Value) -> Value {
    let model = text(input.get("model"));
    let settings = input.get("settings");
    let override_value = settings
        .and_then(|value| value.get("overrides"))
        .and_then(|value| value.get(model));
    let (endpoint, source) = if let Some(endpoint) = override_value.and_then(Value::as_str) {
        (endpoint, "override")
    } else if let Some(endpoint) = input.get("declared").and_then(Value::as_str) {
        (endpoint, "catalog")
    } else if settings
        .and_then(|value| value.get("prefixes"))
        .and_then(Value::as_array)
        .is_some_and(|list| {
            let lower = model.to_lowercase();
            list.iter()
                .filter_map(Value::as_str)
                .any(|prefix| lower.starts_with(prefix))
        })
    {
        ("responses", "allowlist")
    } else {
        ("chat-completions", "default")
    };
    let protocol = match endpoint {
        "responses" => Some("openai-responses"),
        "chat-completions" => Some("openai-chat-completions"),
        _ => None,
    };
    json!({ "model": model, "endpoint": endpoint, "source": source, "protocolId": protocol })
}

pub(super) fn dialect(input: &Value, responses: bool) -> Value {
    let keys: &[&str] = if responses {
        &[
            "sampling",
            "maxOutputTokens",
            "structuredOutputs",
            "store",
            "include",
            "reasoningSummary",
            "promptCacheKey",
        ]
    } else {
        &[
            "sampling",
            "tools",
            "streamUsage",
            "systemRole",
            "parallelToolCalls",
            "reasoningFormat",
            "promptCacheKey",
        ]
    };
    let mut result = json!({});
    for &key in keys {
        if let Some(value) = input
            .get(key)
            .filter(|value| key != "reasoningSummary" || value.as_str() != Some("none"))
        {
            put(&mut result, key, value.clone());
        }
    }
    if !responses {
        for (source, target, enabled) in [
            ("maxOutputTokens", "maxTokensField", "max_tokens"),
            ("structuredOutputs", "structuredOutputs", "json-schema"),
        ] {
            let value = if super::truthy(input.get(source)) {
                json!(enabled)
            } else {
                json!(false)
            };
            put(&mut result, target, value);
        }
    }
    result
}

pub(super) fn dispatch(operation: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let report = operation == "endpointPath";
    let choice = host.call("decide", json!(report))?;
    let endpoint = if report {
        let _ = host.call("report", Value::Null);
        host.call("endpoint", Value::Null)?
    } else {
        choice
    };
    let responses = endpoint == "responses";
    let side = if responses { "responses" } else { "chat" };
    if operation == "translate" {
        return host.call("translate", json!(side));
    }
    if host.call("cachedDialect", json!(side))? == true {
        return host.call("invoke", json!([side, null, null]));
    }
    let defaults = host.call("defaults", json!([side, responses]))?;
    let projection = project(responses, host)?;
    host.call("invoke", json!([side, defaults, projection]))
}

pub(super) fn headers(present: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut entries = Vec::with_capacity(2);
    for (index, side) in ["responses", "chat"].into_iter().enumerate() {
        if present.get(index) != Some(&Value::Bool(true)) {
            entries.push(json!({}));
            continue;
        }
        let defaults = host.call("defaults", json!([side, false]))?;
        let projection = project(index == 0, host)?;
        entries.push(host.call("headers", json!([side, defaults, projection]))?);
    }
    Ok(json!(entries.first() == entries.get(1)))
}

pub(super) fn project(responses: bool, host: &mut Host<'_>) -> Result<Value, Fault> {
    let keys: &[&str] = if responses {
        &[
            "sampling",
            "maxOutputTokens",
            "structuredOutputs",
            "store",
            "include",
            "reasoningSummary",
            "promptCacheKey",
        ]
    } else {
        &[
            "sampling",
            "maxOutputTokens",
            "structuredOutputs",
            "tools",
            "streamUsage",
            "systemRole",
            "parallelToolCalls",
            "reasoningFormat",
            "promptCacheKey",
        ]
    };
    Ok(dialect(&host.call("projection", json!(keys))?, responses))
}
