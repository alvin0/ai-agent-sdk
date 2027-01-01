use super::{host_error, text};
use crate::io::{AbortController, AbortSignal, ByteStream, Host, HostError, HttpRequest, HttpResponse};
use crate::provider_http::{policy::Fault, race};
use serde_json::{Value, json};
use url::Url;

pub(crate) use super::constants::BASE_URL;
use super::constants::USER_AGENT;

pub(super) fn parse_url(raw: &str) -> Result<Url, Fault> {
    Url::parse(raw).map_err(|_| Fault::type_error("Invalid URL").with_details("ERR_INVALID_URL", json!({"input":raw})))
}

pub(super) fn endpoint(raw: &str, insecure: bool) -> Result<Url, Fault> {
    let url = parse_url(raw)?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some_and(|s| !s.is_empty())
        || !(url.scheme() == "https" || (insecure && url.scheme() == "http"))
    {
        return Err(Fault::type_error(
            "Antigravity endpoints must use HTTPS without credentials or fragments",
        ));
    }
    Ok(url)
}

pub(super) fn base_url(options: &Value) -> Result<String, Fault> {
    let url = endpoint(option(options, "baseUrl", BASE_URL), insecure(options))?;
    let url = url.to_string();
    Ok(url.strip_suffix('/').unwrap_or(&url).into())
}

pub(super) fn option<'a>(options: &'a Value, key: &str, default: &'a str) -> &'a str {
    options.get(key).and_then(Value::as_str).unwrap_or(default)
}

fn insecure(options: &Value) -> bool {
    options.get("allowInsecureHttp") == Some(&Value::Bool(true))
}

pub(super) fn timeout(options: &Value) -> Option<u64> {
    positive_integer(options, "requestTimeoutMs", 30_000, 2_147_483_647)
}

fn positive_integer(options: &Value, key: &str, default: u64, limit: u64) -> Option<u64> {
    match options.get(key) {
        Some(value) if !value.is_null() => {
            let number = value.as_u64()?;
            (number > 0 && number <= limit).then_some(number)
        }
        _ => Some(default),
    }
}

fn network(error: HostError) -> Value {
    match error {
        HostError::Aborted(_) => host_error(error),
        HostError::Redirect(_) => {
            Fault::sdk("ANTIGRAVITY_HTTP_ERROR", "Antigravity refused a redirected response").task_value()
        }
        HostError::Network(ref value) if value.get("agentSdkError") == Some(&Value::Bool(true)) => host_error(error),
        _ => Fault::sdk("TRANSPORT", "Antigravity request failed").task_value(),
    }
}

pub(super) fn status_error(status: u16) -> Value {
    let code = match status {
        401 => "ANTIGRAVITY_AUTH_REVOKED",
        403 => "ANTIGRAVITY_ACCESS_DENIED",
        429 => "RATE_LIMIT",
        _ => "ANTIGRAVITY_HTTP_ERROR",
    };
    Fault::new(
        "AntigravityHttpError",
        format!("Antigravity request failed (HTTP {status})"),
    )
    .with_details(code, json!({ "status": status }))
    .task_value()
}

fn malformed(message: &str) -> Value {
    Fault::sdk("MALFORMED_RESPONSE", message).task_value()
}

async fn read_json<B: ByteStream>(
    mut response: HttpResponse<B>,
    limit: u64,
    decode: crate::service_reply::Reply,
) -> Result<Value, Value> {
    if !(200..300).contains(&response.status) {
        return Err(status_error(response.status));
    }
    let media = response
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("content-type"))
        .and_then(|(_, value)| value.split(';').next())
        .map(str::trim);
    if media.is_none_or(|value| !value.eq_ignore_ascii_case("application/json")) {
        return Err(malformed("Antigravity returned a non-JSON response"));
    }
    if !response.body.is_present() {
        return Err(malformed("Antigravity returned no body"));
    }
    let mut chunks = 0;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.body.next_chunk().await.map_err(network)? {
        chunks += 1;
        let length = bytes.len().saturating_add(chunk.len());
        if length as u64 > limit || chunks > 16_384 {
            return Err(malformed("Antigravity response exceeds configured limits"));
        }
        bytes.extend(chunk);
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    decode
        .host(&String::from_utf8_lossy(bytes))
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| malformed("Antigravity returned invalid JSON"))
}

pub(super) async fn cloud_json(
    host: &impl Host,
    signal: &AbortSignal,
    options: &Value,
    request: HttpRequest,
) -> Result<Value, Value> {
    fetch(host, signal, options, (request, crate::service_reply::Reply::Cloud)).await
}

/// Read a complete JSON object without projecting out arbitrary extensions.
pub async fn request_json(
    host: &impl Host,
    signal: &AbortSignal,
    options: &Value,
    request: HttpRequest,
) -> Result<Value, Value> {
    fetch(host, signal, options, (request, crate::service_reply::Reply::Whole)).await
}

async fn fetch(
    host: &impl Host,
    signal: &AbortSignal,
    options: &Value,
    (mut request, decode): (HttpRequest, crate::service_reply::Reply),
) -> Result<Value, Value> {
    let limits = timeout(options).zip(positive_integer(
        options,
        "maxResponseBytes",
        1_048_576,
        9_007_199_254_740_991,
    ));
    let (timeout, limit) = limits.ok_or_else(|| Fault::type_error("Invalid Antigravity HTTP limits").task_value())?;
    request.url = endpoint(&request.url, insecure(options))
        .map_err(Fault::task_value)?
        .into();
    let controller = AbortController::child(signal);
    let bounded = controller.signal();
    let exchange = async {
        let response = bounded.race(host.fetch(request, &bounded)).await.map_err(network)?;
        bounded
            .race(async { Ok(read_json(response, limit, decode).await) })
            .await
            .map_err(network)?
    };
    match race(exchange, host.sleep(timeout, &bounded)).await {
        Ok(result) => result,
        Err(Ok(())) => {
            let error = Fault::sdk("TRANSPORT", "Antigravity request timed out").task_value();
            controller.abort(error.clone());
            Err(error)
        }
        Err(Err(error)) => Err(host_error(error)),
    }
}

pub(super) fn headers(access: &str, options: &Value) -> Vec<(String, String)> {
    let mut headers = vec![("authorization".into(), format!("Bearer {access}"))];
    headers.extend(public_headers(option(options, "userAgent", USER_AGENT)));
    headers
}

/// Shared Google request headers without the bearer token.
pub fn public_headers(user_agent: &str) -> [(String, String); 2] {
    [
        ("content-type".into(), "application/json".into()),
        ("user-agent".into(), user_agent.into()),
    ]
}

pub(super) fn request_from_value(input: &Value) -> Result<HttpRequest, Value> {
    let (url, method) = (text(input, "url").into(), option(input, "method", "GET").into());
    let headers = input.get("headers").cloned().unwrap_or_else(|| json!([]));
    let headers =
        serde_json::from_value(headers).map_err(|_| Fault::type_error("Invalid HTTP headers").task_value())?;
    let body = input
        .get("body")
        .and_then(Value::as_str)
        .map(|value| value.as_bytes().to_vec());
    Ok(HttpRequest {
        url,
        method,
        headers,
        body,
    })
}
