use super::{sdk, text};
use crate::provider_http::policy::{Fault, Host};
use serde_json::{Map, Value, json};

#[path = "option_fields.rs"]
mod fields;
use fields::{ADAPTER_OPTIONS, CACHE_LIMITS, EXCHANGE_OPTIONS};

pub(super) fn options(operation: &str, host: &mut Host<'_>) -> Result<Value, Fault> {
    let names = option_fields(operation).unwrap_or_default();
    let input = names.iter().map(|(key, _)| key).collect::<Vec<_>>();
    let values = host.call("options", json!(input))?;
    let mut output = Map::new();
    for ((_, target), value) in names.into_iter().zip(values.as_array().into_iter().flatten()) {
        if !value.is_null() {
            output.insert(target.into(), value.clone());
        }
    }
    Ok(Value::Object(output))
}

pub(crate) fn option_fields(operation: &str) -> Option<Vec<(&'static str, &'static str)>> {
    match operation {
        "copilot:adapterOptions" => Some(CACHE_LIMITS.iter().chain(ADAPTER_OPTIONS).copied().collect()),
        "copilot:exchangeOptions" => Some(EXCHANGE_OPTIONS.to_vec()),
        "copilot:catalogCacheOptions" => Some(CACHE_LIMITS.to_vec()),
        _ => None,
    }
}

pub(super) fn malformed_origin(name: &str) -> Fault {
    sdk(
        "COPILOT_ENDPOINT_ORIGIN_INVALID",
        format!("Copilot {name} is not an absolute URL"),
    )
}

pub(super) fn origin(operation: &str, input: &Value) -> Result<Value, Fault> {
    let field = text(input.get("field"));
    let endpoint = text(input.get("operation"));
    let url = input.get("url");
    let invalid = |message| sdk("COPILOT_ENDPOINT_ORIGIN_INVALID", message);
    if operation == "copilot:path" {
        let path = text(input.get("path"));
        if !path.starts_with('/') || path.starts_with("//") {
            return Err(invalid(format!("Copilot {field} path must start with a single '/'")));
        }
        return Ok(json!(format!("{}{path}", text(input.get("href")))));
    }
    let Some(url) = url.filter(|url| !url.is_null()) else {
        let name = if operation == "copilot:issuer" { field } else { endpoint };
        return Err(malformed_origin(name));
    };
    let origin = text(url.get("origin"));
    let href = text(url.get("href"));
    if operation == "copilot:pathOrigin" {
        if input.get("pinned") != url.get("origin") {
            return Err(invalid(format!("Copilot {field} path must stay on the pinned origin")));
        }
        return Ok(json!(href));
    }
    let name = if operation == "copilot:issuer" {
        field.to_owned()
    } else {
        format!("{endpoint} target")
    };
    if url.get("credentials").and_then(Value::as_bool) == Some(true) {
        return Err(invalid(format!("Copilot {name} must not contain credentials")));
    }
    if operation != "copilot:issuer" {
        if input.get("pinned") != url.get("origin") {
            let pinned = text(input.get("pinned"));
            return Err(invalid(format!(
                "Copilot {endpoint} target origin '{origin}' is not the pinned \
                {field} origin '{pinned}'"
            )));
        }
        return Ok(json!(href));
    }
    let secure = match text(url.get("protocol")) {
        "https:" => true,
        "http:" => input.get("allowInsecureIssuer").and_then(Value::as_bool) == Some(true),
        _ => false,
    };
    if !secure {
        return Err(invalid(format!(
            "Copilot {field} must use https unless allowInsecureIssuer is enabled"
        )));
    }
    Ok(json!({ "field": field, "href": href.trim_end_matches('/'), "origin": origin }))
}

pub(super) fn redirect(input: &Value) -> bool {
    input
        .get("status")
        .and_then(Value::as_u64)
        .is_some_and(|status| (300..400).contains(&status))
        || input.get("type").and_then(Value::as_str) == Some("opaqueredirect")
        || input.get("redirected").and_then(Value::as_bool) == Some(true)
        || input
            .get("url")
            .and_then(Value::as_str)
            .is_some_and(|url| !url.is_empty() && Some(url) != input.get("requestedUrl").and_then(Value::as_str))
}

pub(super) fn default_model(input: &Value) -> Result<Value, Fault> {
    let routes = input
        .get("routes")
        .and_then(Value::as_array)
        .filter(|routes| routes.len() == 1)
        .ok_or_else(|| Fault::new("TypeError", "A string defaultModel requires exactly one Copilot route"))?;
    let provider = routes.first().and_then(Value::as_str).unwrap_or("copilot");
    Ok(json!({ "provider": provider, "id": input.get("id") }))
}

pub(super) fn credential(input: &Value) -> Result<Value, Fault> {
    if super::nonempty(input.get("token")).is_none() {
        let label = text(input.get("label"));
        return Err(sdk(
            "MISSING_CREDENTIAL",
            format!("no GitHub Copilot credentials at {label}; run `npm run provider:copilot:login-device` to sign in"),
        ));
    }
    Ok(Value::Null)
}
