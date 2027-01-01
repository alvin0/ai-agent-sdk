use super::{Fault, Host, string};
use serde_json::{Value, json};
use std::fmt::Write;

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let value = string(input.get(0));
    match operation {
        "appendQuery" => {
            let encoded = input
                .get(1)
                .and_then(Value::as_str)
                .map_or_else(|| encode(input.get(1)), str::to_owned);
            if encoded.is_empty() {
                return Ok(json!(value));
            }
            let has_query = input
                .get(0)
                .and_then(Value::as_bool)
                .unwrap_or_else(|| value.contains('?'));
            Ok(json!(append(value.to_owned(), has_query, encoded)))
        }
        "redactQuery" => redact(value, input.get(1), host, input.get(2) == Some(&Value::Bool(true))),
        _ => endpoint(
            value,
            string(input.get(1)),
            input.get(2) == Some(&Value::Bool(true)),
            host,
        ),
    }
}

fn append(mut target: String, has_query: bool, encoded: String) -> String {
    target.push(if has_query { '&' } else { '?' });
    target.push_str(&encoded);
    target
}

#[cfg(any(
    feature = "wire-responses",
    feature = "wire-openai-chat-completions",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub(in crate::provider_http) fn configured(target: String, query: &[(String, String)]) -> String {
    if query.is_empty() {
        return target;
    }
    let encoded = encode_pairs(query.iter().map(|(key, value)| (key.as_str(), value.as_str())));
    let has_query = target.contains('?');
    append(target, has_query, encoded)
}

fn encode(fields: Option<&Value>) -> String {
    if let Some(pairs) = fields.and_then(Value::as_array) {
        return encode_pairs(pairs.iter().map(|pair| (string(pair.get(0)), string(pair.get(1)))));
    }
    encode_pairs(
        fields
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(key, value)| (key.as_str(), string(Some(value)))),
    )
}

fn encode_pairs<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let mut encoded = String::new();
    for (key, value) in pairs {
        if !encoded.is_empty() {
            encoded.push('&');
        }
        escape(key, &mut encoded);
        encoded.push('=');
        escape(value, &mut encoded);
    }
    encoded
}

fn escape(value: &str, encoded: &mut String) {
    for byte in value.bytes() {
        match byte {
            b' ' => encoded.push('+'),
            b'*' | b'-' | b'.' | b'_' => encoded.push(char::from(byte)),
            byte if byte.is_ascii_alphanumeric() => encoded.push(char::from(byte)),
            _ => {
                let _ = write!(encoded, "%{byte:02X}");
            }
        }
    }
}

fn redact(url: &str, sensitive: Option<&Value>, host: &mut Host<'_>, opaque: bool) -> Result<Value, Fault> {
    let names: Vec<_> = sensitive
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|value| string(Some(value)).to_lowercase())
        .collect();
    if names.is_empty() {
        return Ok(json!(url));
    }
    if opaque {
        let keys = host.call("queryKeys", json!(url))?;
        if keys.is_null() {
            return Ok(json!(url));
        }
        let matches: Vec<_> = keys
            .as_array()
            .into_iter()
            .flatten()
            .filter(|key| names.contains(&string(Some(key)).to_lowercase()))
            .collect();
        return host.call("replaceQuery", json!(matches));
    }
    Ok(json!(redact_absolute_query(url, &names)))
}

fn redact_absolute_query(url: &str, names: &[String]) -> String {
    let Some((base, tail)) = url.split_once('?') else {
        return url.to_owned();
    };
    let (query, hash) = tail
        .split_once('#')
        .map_or((tail, String::new()), |(q, h)| (q, format!("#{h}")));
    let mut seen = std::collections::HashSet::new();
    let mut rewritten = false;
    let mut entries = Vec::new();
    for entry in query.split('&').filter(|part| !part.is_empty()) {
        let (key, value) = entry.split_once('=').unwrap_or((entry, ""));
        let key = unescape(key);
        if names.contains(&key.to_lowercase()) {
            rewritten = true;
            if seen.insert(key.clone()) {
                entries.push((key, "[REDACTED]".to_owned()));
            }
        } else {
            entries.push((key, unescape(value)));
        }
    }
    if !rewritten {
        return url.to_owned();
    }
    let encoded = encode_pairs(entries.iter().map(|(key, value)| (key.as_str(), value.as_str())));
    format!("{base}?{encoded}{hash}")
}

fn unescape(input: &str) -> String {
    let mut bytes = input.bytes().peekable();
    let mut output = Vec::new();
    while let Some(byte) = bytes.next() {
        if byte == b'+' {
            output.push(b' ');
        } else if byte == b'%' {
            let mut probe = bytes.clone();
            let pair = probe.next().and_then(|high| hex(high).zip(probe.next().and_then(hex)));
            if let Some((high, low)) = pair {
                output.push(high * 16 + low);
                bytes = probe;
            } else {
                output.push(byte);
            }
        } else {
            output.push(byte);
        }
    }
    String::from_utf8_lossy(&output).into_owned()
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn endpoint(base: &str, path: &str, insecure: bool, host: &mut Host<'_>) -> Result<Value, Fault> {
    let invalid = |message| Fault {
        code: Some("INVALID_REQUEST"),
        ..Fault::new("ModelError", message)
    };
    let base = host.call("baseUrl", json!(base))?;
    validate_root(
        base.get("credentials").and_then(Value::as_bool) == Some(true),
        base.get("queryOrFragment").and_then(Value::as_bool) == Some(true),
        string(base.get("protocol")),
        insecure,
    )
    .map_err(invalid)?;
    let href = append_path(string(base.get("href")), path);
    let endpoint = host.call("endpointUrl", json!(href))?;
    if endpoint.get("origin") != base.get("origin") {
        return Err(invalid("provider endpoint path must remain on the configured origin"));
    }
    Ok(endpoint)
}

/// Decide whether a parsed API root may receive a credential and generation request.
/// Protocol includes the trailing colon. Plain HTTP requires explicit permission.
pub fn validate_root(
    credentials: bool,
    query_or_fragment: bool,
    protocol: &str,
    insecure: bool,
) -> Result<(), &'static str> {
    if credentials {
        return Err("provider baseUrl must not contain credentials");
    }
    if query_or_fragment {
        return Err("provider baseUrl must not contain a query or fragment");
    }
    if !(protocol == "https:" || insecure && protocol == "http:") {
        return Err("provider baseUrl must use HTTPS unless allowInsecureHttp is explicitly enabled");
    }
    Ok(())
}

/// Append a protocol path to the API root, removing trailing slashes.
pub fn append_path(root: &str, path: &str) -> String {
    format!("{}{path}", root.trim_end_matches('/'))
}
