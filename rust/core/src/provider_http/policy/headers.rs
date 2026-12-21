use super::{Fault, Host, string};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

const INVALID: &str = "HTTP_HEADER_INVALID";
const COLLISION: &str = "HTTP_HEADER_COLLISION";
const RESERVED: &str = "HTTP_HEADER_RESERVED";

const FORBIDDEN: &[&str] = &[
    "connection",
    "content-length",
    "host",
    "proxy-authorization",
    "proxy-authenticate",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

pub(in crate::provider_http) fn sensitive(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "authorization",
        "apikey",
        "api-key",
        "api_key",
        "token",
        "secret",
        "cookie",
        "accountid",
        "account-id",
        "account_id",
        "signature",
    ]
    .iter()
    .any(|word| lower.contains(word))
}

pub(super) fn redact(input: &Value) -> Value {
    let provenance = input.get(1).and_then(Value::as_array);
    Value::Object(
        input
            .get(0)
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(name, value)| {
                let matched = provenance
                    .into_iter()
                    .flatten()
                    .any(|entry| string(Some(entry)).to_lowercase() == name.to_lowercase());
                (
                    name.clone(),
                    if matched || sensitive(name) {
                        json!("[REDACTED]")
                    } else {
                        value.clone()
                    },
                )
            })
            .collect(),
    )
}

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    if operation == "unionAuth" {
        return union(input, host);
    }
    if operation == "captureHeaders" {
        let layer = input.get(0).unwrap_or(&Value::Null);
        let (name, headers) = capture(layer, host)?;
        return Ok(json!({ "layer": name, "headers": headers }));
    }
    let mut headers = Map::new();
    let mut sensitive_names = Vec::new();
    for layer in input.get(0).and_then(Value::as_array).into_iter().flatten() {
        let (name, captured) = capture(layer, host)?;
        for (key, value) in captured {
            ownership(&key, &name)?;
            headers.insert(key.clone(), value);
            if name != "auth" {
                sensitive_names.retain(|name| name != &key);
            } else if !sensitive_names.contains(&key) {
                sensitive_names.push(key);
            }
        }
    }
    Ok(json!({ "headers": headers, "sensitiveHeaderNames": sensitive_names }))
}

pub(crate) const SOURCES: [(&str, &str); 6] = [
    ("transport", "transport"),
    ("attribution", "sdk-attribution"),
    ("protocol", "wire-protocol"),
    ("route", "endpoint"),
    ("model", "endpoint"),
    ("agent", "endpoint"),
];

pub(super) fn configured(host: &mut Host<'_>) -> Result<Value, Fault> {
    host.call("prepare", Value::Null)?;
    let mut layers = Vec::with_capacity(SOURCES.len());
    for (source, layer) in SOURCES {
        let input = host.call("source", json!([source, layer]))?;
        layers.push(capture(&input, host)?);
    }
    for (name, headers) in &layers {
        for key in headers.keys() {
            ownership(key, name)?;
        }
    }
    Ok(json!(layers))
}

fn capture(layer: &Value, host: &mut Host<'_>) -> Result<(String, Map<String, Value>), Fault> {
    let owned;
    let mut layer = layer;
    if layer.is_number() {
        owned = host.call("layer", layer.clone())?;
        layer = &owned;
    }
    let name = string(layer.get("layer")).to_owned();
    if let Some(entries) = layer.get("captured").and_then(Value::as_array) {
        let headers = entries
            .iter()
            .filter_map(|entry| Some((entry.get(0)?.as_str()?.to_owned(), entry.get(1)?.clone())))
            .collect();
        return Ok((name, headers));
    }
    let source = layer.get("headers").unwrap_or(&Value::Null);
    let mut headers = Map::new();
    if source.is_number() {
        let owned = host.call("headerKeys", source.clone())?;
        match owned.as_str() {
            Some("record") => return Err(Fault::sdk(INVALID, "Headers must be a record")),
            Some("plain") => return Err(Fault::sdk(INVALID, "Headers must be a plain record")),
            _ => {}
        }
        for key in owned.as_array().into_iter().flatten() {
            let Some(key) = key.as_str() else {
                return Err(Fault::sdk(INVALID, "Header names must be strings"));
            };
            let entry = host.call("headerValue", json!([source, key]))?;
            if entry.is_null() {
                return Err(Fault::sdk(INVALID, "Header values must not use accessors"));
            }
            let lower = string(entry.get("name")).to_owned();
            let length = entry.get("length").and_then(Value::as_u64);
            insert(
                &mut headers,
                lower,
                entry.get("handle").cloned().unwrap_or_default(),
                length,
            )?;
        }
    } else {
        let record = source
            .as_object()
            .ok_or_else(|| Fault::sdk(INVALID, "Headers must be a record"))?;
        for (key, value) in record {
            let length = value
                .as_str()
                .filter(|value| !value.contains(['\r', '\n', '\0']))
                .map(|value| value.encode_utf16().count() as u64);
            insert(&mut headers, key.to_lowercase(), value.clone(), length)?;
        }
    }
    Ok((name, headers))
}

pub(crate) fn insert(
    headers: &mut Map<String, Value>,
    name: String,
    value: Value,
    length: Option<u64>,
) -> Result<(), Fault> {
    if name.is_empty() || name.len() > 256 || !name.bytes().all(token) || length.is_none_or(|n| n > 16_384) {
        return Err(Fault::sdk(INVALID, "Header name or value is invalid"));
    }
    if headers.contains_key(&name) {
        return Err(Fault::sdk(COLLISION, "Header names must be unique case-insensitively"));
    }
    headers.insert(name, value);
    Ok(())
}

fn token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

pub(crate) fn ownership(name: &str, layer: &str) -> Result<(), Fault> {
    if FORBIDDEN.contains(&name) || name.starts_with("sec-") || name.starts_with("proxy-") {
        return Err(Fault::sdk(RESERVED, "Header name is reserved by the transport"));
    }
    if layer != "auth" && sensitive(name) {
        return Err(Fault::sdk(RESERVED, "Credential headers must be supplied by auth"));
    }
    Ok(())
}

fn union(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let kind = string(input.get(1));
    let mut owners = HashMap::new();
    let mut result = Map::new();
    for (index, entry) in input.get(0).and_then(Value::as_array).into_iter().flatten().enumerate() {
        let fields = if entry.is_number() {
            host.call("authEntries", entry.clone())?
        } else {
            entry.clone()
        };
        for (name, value) in fields.as_object().into_iter().flatten() {
            let lower = name.to_lowercase();
            if owners.insert(lower.clone(), index).is_some_and(|owner| owner != index) {
                return Err(Fault::sdk(
                    COLLISION,
                    format!("Two auth schemes both produced the `{lower}` {kind}"),
                ));
            }
            // A __proto__ assignment did not create an own property.
            if name != "__proto__" {
                result.insert(name.clone(), value.clone());
            }
        }
    }
    Ok(Value::Object(result))
}
