use super::JsonField;
use serde_json::{Value, json};
use std::net::Ipv4Addr;

use super::dispatch::error;

pub(super) fn endpoint(input: &Value) -> Result<Value, Value> {
    let endpoint = input.field("endpoint");
    let options = input.field("options");
    let scheme = endpoint.field("protocol").as_str();
    let host = endpoint.field("hostname").as_str().unwrap_or_default();
    let origin = endpoint.field("origin").as_str().unwrap_or_default();
    if endpoint.field("hasCredentials").as_bool() == Some(true) {
        return Err(error("TypeError", "MCP HTTP endpoint URL must not contain credentials"));
    }
    if !matches!(scheme, Some("http:" | "https:")) {
        return Err(error("TypeError", "MCP HTTP endpoint URL must use http or https"));
    }
    if options.field("allowPrivateNetwork").as_bool() != Some(true) && private_hostname(host) {
        return Err(error(
            "TypeError",
            format!("MCP HTTP endpoint host '{host}' is private or local"),
        ));
    }
    if options.field("requireHttps").as_bool() == Some(true) && scheme != Some("https:") {
        return Err(error(
            "TypeError",
            "MCP HTTP endpoint URL must use https under the configured policy",
        ));
    }
    if options
        .field("allowedOrigins")
        .as_array()
        .is_some_and(|allowed| !allowed.iter().any(|url| url == origin))
    {
        return Err(error(
            "TypeError",
            format!("MCP HTTP endpoint origin '{origin}' is not allowed"),
        ));
    }
    Ok(Value::Null)
}

fn private_hostname(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    !host.contains('.')
        || host.contains(':')
        || [".localhost", ".local", ".internal", ".home.arpa"]
            .iter()
            .any(|suffix| host.ends_with(suffix))
        || host.parse::<Ipv4Addr>().is_ok_and(private_ipv4)
}

fn private_ipv4(ip: Ipv4Addr) -> bool {
    let [first, second, _, _] = ip.octets();
    matches!(
        (first, second),
        (0 | 10 | 127 | 224..=255, _) | (100, 64..=127) | (169, 254) | (172, 16..=31) | (192, 168) | (198, 18..=19)
    )
}

pub(super) fn response(input: &Value) -> Result<Value, Value> {
    if let Some(endpoint_value) = input.get("endpoint") {
        endpoint(input)?;
        if endpoint_value.field("origin") != input.field("requestOrigin") {
            return Err(error(
                "Error",
                "MCP HTTP transport response escaped the validated origin",
            ));
        }
    }
    body_limit(input)
}

pub(super) fn body_limit(input: &Value) -> Result<Value, Value> {
    let limit = input.field("limit").as_u64().unwrap_or_default();
    if input
        .field("bytes")
        .as_f64()
        .is_some_and(|bytes| bytes > input.field("limit").as_f64().unwrap_or_default())
    {
        return Err(error(
            "Error",
            format!("MCP HTTP response exceeds the {limit}-byte limit"),
        ));
    }
    Ok(Value::Null)
}

pub(super) fn redirect(input: &Value) -> Result<Value, Value> {
    if input.field("opaque").as_bool() == Some(true) {
        return Err(error("Error", "MCP HTTP transport rejected an opaque redirect"));
    }
    let status = input.field("status").as_u64().unwrap_or_default();
    if !matches!(status, 301 | 302 | 303 | 307 | 308) {
        return Ok(Value::Null);
    }
    if input.field("allowed").as_bool() != Some(true) {
        return Err(error("Error", "MCP HTTP transport rejected a redirect"));
    }
    let limit = input.field("maxHops").as_u64().unwrap_or_default();
    if input.field("hop").as_u64().unwrap_or_default() >= limit {
        return Err(error(
            "Error",
            format!("MCP HTTP transport exceeded the {limit}-redirect limit"),
        ));
    }
    if input.field("location").is_null() {
        return Err(error(
            "Error",
            "MCP HTTP transport received a redirect without a location",
        ));
    }
    let method = input.field("method").as_str().unwrap_or_default();
    let to_get = status == 303 || (matches!(status, 301 | 302) && method.eq_ignore_ascii_case("POST"));
    Ok(json!({ "switchToGet": to_get }))
}
