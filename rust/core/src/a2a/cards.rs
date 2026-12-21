use serde_json::{Value, json};

use super::messages::{field, insert, text};

pub(super) fn security(schemes: &Value, requirements: &Value) -> Result<(), String> {
    for requirement in requirements.as_array().into_iter().flatten() {
        for name in field(requirement, "schemes")
            .as_object()
            .into_iter()
            .flat_map(|entry| entry.keys())
        {
            let Some(scheme) = schemes.get(name) else {
                return Err(format!("A2A security requirement references unknown scheme '{name}'"));
            };
            if scheme.get("scheme").is_none() {
                return Err(format!("A2A security scheme '{name}' has no concrete definition"));
            }
        }
    }
    Ok(())
}

pub(super) fn card(agent: &Value, options: &Value) -> Result<Value, String> {
    let schemes = options
        .get("securitySchemes")
        .filter(|v| !v.is_null())
        .cloned()
        .unwrap_or_else(|| json!({}));
    let requirements = options
        .get("securityRequirements")
        .filter(|v| !v.is_null())
        .cloned()
        .unwrap_or_else(|| json!([]));
    security(&schemes, &requirements)?;
    let name = text(agent, "name");
    let description = agent
        .get("description")
        .and_then(Value::as_str)
        .map_or_else(|| format!("{name} powered by ai-agent-sdk"), str::to_owned);
    let input_modes = ["text/plain", "image/*", "application/json"];
    let output_modes = ["text/plain"];
    let mut card = json!({
        "name": name, "description": description,
        "supportedInterfaces": [{
            "url": field(options, "url"),
            "protocolBinding": options.get("protocolBinding").and_then(Value::as_str).unwrap_or("JSONRPC"),
            "tenant": "", "protocolVersion": "1.0"
        }],
        "version": options.get("version").and_then(Value::as_str).unwrap_or("1.0.0"),
        "capabilities": {"streaming": true, "pushNotifications": false, "extensions": [], "extendedAgentCard": false},
        "securitySchemes": schemes, "securityRequirements": requirements,
        "defaultInputModes": input_modes, "defaultOutputModes": output_modes,
        "skills": [{
            "id": field(agent, "id"), "name": name, "description": description,
            "tags": options.get("tags").filter(|v| !v.is_null()).cloned()
                .unwrap_or_else(|| json!([field(agent, "id")])),
            "examples": options.get("examples").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| json!([])),
            "inputModes": input_modes, "outputModes": output_modes, "securityRequirements": requirements
        }],
        "signatures": []
    });
    for key in ["provider", "documentationUrl", "iconUrl"] {
        if let Some(value) = options.get(key) {
            insert(&mut card, key, value.clone());
        }
    }
    Ok(card)
}

pub(super) fn private_hostname(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    let host = value.trim_start_matches('[').trim_end_matches(']');
    if !host.contains('.')
        || host.contains(':')
        || [".localhost", ".local", ".internal", ".home.arpa"]
            .iter()
            .any(|suffix| host.ends_with(suffix))
    {
        return true;
    }
    let Ok(ip) = host.parse::<std::net::Ipv4Addr>() else {
        return false;
    };
    let [first, second, _, _] = ip.octets();
    matches!(first, 0 | 10 | 127 | 224..=255)
        || matches!(
            (first, second),
            (100, 64..=127) | (169, 254) | (172, 16..=31) | (192, 168) | (198, 18 | 19)
        )
}

pub(super) fn endpoint(url: &Value, options: &Value, label: &str) -> Result<(), String> {
    if field(url, "credentials") == true {
        return Err(format!("A2A {label} URL must not contain credentials"));
    }
    let protocol = text(url, "protocol");
    if !matches!(protocol, "https:" | "http:") {
        return Err(format!("A2A {label} URL must use http or https"));
    }
    if field(options, "requireHttps") == true && protocol != "https:" {
        return Err(format!("A2A {label} URL must use https under the configured policy"));
    }
    let origin = field(url, "origin");
    if let Some(origins) = options.get("allowedOrigins").and_then(Value::as_array)
        && !origins.contains(origin)
    {
        return Err(format!("A2A endpoint origin '{}' is not allowed", text(url, "origin")));
    }
    let host = text(url, "hostname");
    if field(options, "allowPrivateNetwork") == false && private_hostname(host) {
        return Err(format!("A2A endpoint host '{host}' is private or local"));
    }
    Ok(())
}
