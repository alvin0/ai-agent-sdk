use super::{auth_http2_defaults::*, field};
use crate::io::{
    AbortSignal, Host, Value,
    bridge::{PolicyResult, callback_error, policy_fault},
};
use serde_json::{Map, json};

const CREDENTIAL_HEADERS: &[&str] = &["authorization", "cookie"];
const BODY_HEADERS: &[&str] = &["content-type", "content-length", "content-encoding", "content-language"];
const CONNECTION_HEADERS: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-connection",
    "transfer-encoding",
    "upgrade",
    "host",
];
const UNPROCESSED: &[&str] = &[
    "NGHTTP2_REFUSED_STREAM",
    "ERR_HTTP2_GOAWAY_SESSION",
    "ERR_HTTP2_INVALID_SESSION",
];

fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    field(input, key).as_str().unwrap_or_default()
}

fn request_headers(input: &Value) -> Value {
    let mut headers = Map::new();
    headers.insert(":method".into(), field(input, "method").clone());
    headers.insert(":path".into(), field(input, "path").clone());
    for row in field(input, "headers")
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
    {
        let Some(name) = row.first().and_then(Value::as_str) else {
            continue;
        };
        let Some(value) = row.get(1) else { continue };
        if CONNECTION_HEADERS.contains(&name) || (name == "te" && value != "trailers") {
            continue;
        }
        headers.insert(name.to_owned(), value.clone());
    }
    headers
        .entry("accept-encoding")
        .or_insert(json!(DEFAULT_ACCEPT_ENCODING));
    headers.entry("user-agent").or_insert(json!(DEFAULT_USER_AGENT));
    if let Some(bytes) = field(input, "bytes").as_u64() {
        headers.insert("content-length".into(), json!(bytes.to_string()));
    }
    Value::Object(headers)
}

fn response_headers(input: &Value) -> Value {
    let mut result = Vec::new();
    for (name, value) in input.as_object().into_iter().flatten() {
        if name.starts_with(':') {
            continue;
        }
        if let Some(array) = value.as_array() {
            result.extend(array.iter().filter_map(Value::as_str).map(|value| json!([name, value])));
        } else if let Some(value) = value.as_str() {
            result.push(json!([name, value]));
        } else if !value.is_null() {
            result.push(json!([name, value.to_string()]));
        }
    }
    json!(result)
}

fn redirect_plan(input: &Value) -> Value {
    let method = text(input, "method");
    let status = field(input, "status").as_u64().unwrap_or_default();
    let to_get = (status == 303 && method != "HEAD") || (matches!(status, 301 | 302) && method == "POST");
    let mut remove: Vec<&str> = Vec::new();
    if field(input, "crossOrigin") == true {
        remove.extend(CREDENTIAL_HEADERS);
    }
    if to_get {
        remove.extend(BODY_HEADERS);
    }
    json!({ "toGet": to_get, "remove": remove, "replay": to_get || field(input, "stream") != true })
}

fn eligible(input: &Value) -> bool {
    field(input, "protocol") == "https:"
        && field(input, "until").as_f64().unwrap_or_default() <= field(input, "now").as_f64().unwrap_or_default()
}

fn capacity(input: &Value) -> f64 {
    let max = field(input, "max").as_f64().unwrap_or(1.0).floor().max(1.0);
    max.min(field(input, "remote").as_f64().unwrap_or(max))
}

pub fn policy(operation: &str, input: &Value) -> PolicyResult {
    match operation {
        "requestHeaders" => Ok(request_headers(input)),
        "responseHeaders" => Ok(response_headers(input)),
        "emptyBody" => Ok(json!(
            field(input, "method") == "HEAD"
                || field(input, "status")
                    .as_u64()
                    .is_some_and(|status| matches!(status, 101 | 103 | 204 | 205 | 304))
        )),
        "decoder" => Ok(json!(
            match text(input, "encoding").trim().to_ascii_lowercase().as_str() {
                "gzip" | "x-gzip" => "gzip",
                "deflate" => "deflate",
                "br" => "br",
                _ => "",
            }
        )),
        "eligible" => Ok(json!(eligible(input))),
        "capacity" => Ok(json!(capacity(input))),
        "limits" => limits(input),
        "redirectPlan" => Ok(redirect_plan(input)),
        _ => Err(policy_fault("Error", format!("Unknown HTTP/2 policy: {operation}"))),
    }
}

fn limits(input: &Value) -> PolicyResult {
    let mut values = Map::new();
    for (key, default) in [
        ("maxStreamsPerSession", 100),
        ("idleTimeoutMs", 30_000),
        ("connectTimeoutMs", 10_000),
        ("fallbackTtlMs", 300_000),
        ("bodyTimeoutMs", 300_000),
    ] {
        let value = field(input, key);
        if value.is_null() {
            values.insert(key.into(), json!(default));
        } else if value.as_f64().is_some_and(|value| value.is_finite() && value > 0.0) {
            values.insert(key.into(), value.clone());
        } else {
            return Err(policy_fault(
                "RangeError",
                "HTTP/2 fetch limits must be positive numbers",
            ));
        }
    }
    Ok(Value::Object(values))
}

async fn call(host: &impl Host, name: &str, value: Value, signal: &AbortSignal) -> PolicyResult {
    host.call(name, value, signal).await.map_err(callback_error)
}

enum Exchange {
    Fallback,
    Retry,
    Response(Value),
}

async fn exchange(
    host: &impl Host,
    input: &Value,
    signal: &AbortSignal,
    (redirected, retried): (bool, bool),
) -> Result<Exchange, Value> {
    let open = call(host, "node.http2.acquire", Value::Null, signal).await?;
    match text(&open, "failure") {
        "aborted" | "closed" => {
            return call(host, "node.http2.raise", open, signal)
                .await
                .map(Exchange::Response);
        }
        "unsupported" | "connect" => {
            let ttl = field(input, "fallbackTtlMs").as_f64().unwrap_or_default();
            let ttl = if field(&open, "failure") == "unsupported" {
                ttl
            } else {
                ttl.min(5000.0)
            };
            call(host, "node.http2.remember", json!(ttl), signal).await?;
            return Ok(Exchange::Fallback);
        }
        _ => {}
    }
    let response = call(host, "node.http2.exchange", json!(redirected), signal).await?;
    if field(&response, "failed") != true {
        return Ok(Exchange::Response(response));
    }
    if !retried
        && field(&response, "stream") != true
        && field(&response, "aborted") != true
        && UNPROCESSED
            .iter()
            .any(|marker| text(&response, "reason").contains(marker))
    {
        return Ok(Exchange::Retry);
    }
    call(host, "node.http2.raise", json!({ "failure": "stored" }), signal)
        .await
        .map(Exchange::Response)
}

async fn follow(host: &impl Host, response: Value, redirects: u32, signal: &AbortSignal) -> PolicyResult {
    let status = field(&response, "status").as_u64().unwrap_or_default();
    let location = field(&response, "location");
    let mode = text(&response, "redirect");
    if !matches!(status, 301 | 302 | 303 | 307 | 308) || location.is_null() || mode == "manual" {
        return Ok(Value::Bool(false));
    }
    call(host, "node.http2.cancel", Value::Null, signal).await?;
    let error = if mode == "error" {
        Some("unexpected redirect")
    } else if redirects >= 20 {
        Some("redirect count exceeded")
    } else {
        None
    };
    if let Some(message) = error {
        return call(host, "node.http2.raise", json!({ "message": message }), signal).await;
    }
    let next = call(host, "node.http2.next", location.clone(), signal).await?;
    let plan = redirect_plan(&json!({
        "method": field(&response, "method"), "stream": field(&response, "stream"),
        "status": status, "crossOrigin": next,
    }));
    if field(&plan, "replay") != true {
        return call(
            host,
            "node.http2.raise",
            json!({ "message": "cannot replay a streamed body" }),
            signal,
        )
        .await;
    }
    call(host, "node.http2.redirect", plan, signal).await?;
    Ok(Value::Bool(true))
}

pub async fn run(host: &impl Host, input: &Value, signal: &AbortSignal) -> PolicyResult {
    if field(input, "closed") == true {
        return call(host, "node.http2.raise", json!({ "failure": "closed" }), signal).await;
    }
    let url = call(host, "node.http2.url", Value::Null, signal).await?;
    if !eligible(&url) {
        return call(host, "node.http2.fallback", json!(false), signal).await;
    }
    call(host, "node.http2.prepare", Value::Null, signal).await?;
    let mut redirects = 0;
    let mut retried = false;
    loop {
        let url = call(host, "node.http2.url", json!(true), signal).await?;
        if !eligible(&url) {
            return call(host, "node.http2.fallback", json!(true), signal).await;
        }
        match exchange(host, input, signal, (redirects > 0, retried)).await? {
            Exchange::Fallback => return call(host, "node.http2.fallback", json!(true), signal).await,
            Exchange::Retry => retried = true,
            Exchange::Response(response) => {
                if follow(host, response, redirects, signal).await? != true {
                    return Ok(Value::Null);
                }
                redirects += 1;
                retried = false;
            }
        }
    }
}
