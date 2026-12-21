use super::{Outcome, TextMode, execution, fault, host_failure, malformed, providers, put, string};
use crate::decision::get;
use crate::io::{AbortSignal, ByteStream, Host, HostError, HttpRequest, ReadChunk};
use serde_json::{Value, json};

pub(super) async fn run(host: &impl Host, plan: &Value, parent: &AbortSignal, text: TextMode) -> Outcome {
    let label = string(get(plan, "label"));
    execution::deadline(
        host,
        parent,
        (get(plan, "timeout").as_u64(), &format!("{label} request timed out")),
        |signal| async move {
            let mut attempt = Attempt::default();
            let result = request(host, plan, &signal, (&mut attempt, text)).await;
            let result = signal.reason().map_or(result, Err);
            if attempt.admitted {
                let end = attempt.end(label, result.as_ref().err());
                host.call("endAttempt", end, &AbortSignal::default())
                    .await
                    .map_err(host_failure)?;
            }
            finish(plan, result?, text)
        },
    )
    .await
}

fn finish(plan: &Value, mut result: Value, text: TextMode) -> Outcome {
    if let Some((questions, id)) = plan.get("questions").zip(result.get("requestId").cloned()) {
        let mut value = get(&result, "value").clone();
        put(&mut value, "providerRequestId", id);
        let rounded = get(plan, "kind") == "typesafe";
        put(
            &mut result,
            "value",
            super::result::validate(&value, questions, rounded, text)?,
        );
    }
    Ok(result)
}

#[derive(Default)]
struct Attempt {
    admitted: bool,
    sent: bool,
    status: Option<u16>,
    request_id: Option<String>,
    usage: Option<Value>,
}

impl Attempt {
    fn capture_response(&mut self, status: u16, headers: &[(String, String)], text: TextMode) {
        self.status = Some(status);
        self.request_id = header(headers, "x-request-id")
            .or_else(|| header(headers, "request-id"))
            .filter(|id| !id.is_empty() && text.lengths(id).0 <= 256)
            .map(str::to_owned);
    }

    fn end(self, label: &str, failure: Option<&Value>) -> Value {
        let code = failure.map(|failure| {
            failure
                .get("code")
                .or_else(|| get(failure, "providerFailure").get("code"))
                .and_then(Value::as_str)
                .unwrap_or("UNKNOWN")
        });
        let mut end = json!({
            "dispatchState": if self.sent { "sent" } else { "not-sent" },
            "status": match code { None => "success", Some("ABORTED") => "aborted", Some(_) => "error" },
        });
        if let Some(status) = self.status {
            put(&mut end, "httpStatus", json!(status));
        }
        if let Some(id) = self.request_id {
            put(&mut end, "providerRequestId", json!(id));
        }
        if let Some(usage) = self.usage {
            put(&mut end, "reported", usage);
            put(&mut end, "usageFinal", json!(true));
        }
        if let Some(code) = code {
            put(
                &mut end,
                "error",
                json!({ "type": "ModelError", "message": format!("{label} request failed"), "code": code }),
            );
        }
        end
    }
}

async fn request(
    host: &impl Host,
    plan: &Value,
    signal: &AbortSignal,
    (attempt, text): (&mut Attempt, TextMode),
) -> Outcome {
    let label = string(get(plan, "label"));
    let body = plan
        .get("body")
        .and_then(Value::as_str)
        .map(|body| text.restore(body.into(), false));
    let method = if body.is_some() { "POST" } else { "GET" };
    let url = format!("{}/{}", string(get(plan, "baseUrl")), string(get(plan, "path")));
    let credential = host
        .call("credential", Value::Null, signal)
        .await
        .map_err(host_failure)?;
    let head = host
        .call(
            "startAttempt",
            json!({ "provider": get(plan, "provider"), "model": get(plan, "model"), "method": method }),
            signal,
        )
        .await
        .map_err(host_failure)?;
    attempt.admitted = !head.is_null();
    if let Some(reason) = signal.reason() {
        return Err(reason);
    }
    let request = http_request(plan, &head, &credential, (url, method, body.as_deref()));
    attempt.sent = true;
    let response = host.fetch(request, signal).await.map_err(|error| match error {
        HostError::Aborted(reason) => reason,
        _ => fault("TRANSPORT", format!("{label} transport failed")),
    })?;
    attempt.capture_response(response.status, &response.headers, text);
    if !(200..300).contains(&response.status) {
        let retry_after = header(&response.headers, "retry-after").map(str::to_owned);
        let status = response.status;
        drop(response);
        return Err(http_error(
            host,
            (label, status),
            (attempt.request_id.as_deref(), retry_after),
            signal,
        )
        .await?);
    }
    let raw = read(
        response.body,
        header(&response.headers, "content-length"),
        plan,
        (signal, text),
    )
    .await?;
    let value = decode(host, plan, raw, (signal, &mut attempt.usage, text)).await?;
    let mut result = json!({ "value": value });
    if let Some(id) = &attempt.request_id {
        put(&mut result, "requestId", json!(id));
    }
    Ok(result)
}

fn http_request(
    plan: &Value,
    head: &Value,
    credential: &Value,
    (url, method, body): (String, &str, Option<&str>),
) -> HttpRequest {
    let mut headers = get(plan, "headers").as_object().cloned().unwrap_or_default();
    for (key, value) in get(plan, "publicHeaders")
        .as_object()
        .into_iter()
        .flatten()
        .chain(get(plan, "attribution").as_object().into_iter().flatten())
    {
        headers.insert(key.clone(), value.clone());
    }
    headers.insert("authorization".into(), json!(format!("Bearer {}", string(credential))));
    headers.insert("accept".into(), json!("application/json"));
    headers.insert("content-type".into(), json!("application/json"));
    if let Some(traceparent) = head.get("traceparent") {
        headers.insert("traceparent".into(), traceparent.clone());
    }
    HttpRequest {
        url,
        method: method.into(),
        headers: headers
            .into_iter()
            .map(|(key, value)| (key, string(&value).into()))
            .collect(),
        body: body.map(|body| body.as_bytes().to_vec()),
    }
}

async fn http_error(
    host: &impl Host,
    (label, status): (&str, u16),
    (id, retry_after): (Option<&str>, Option<String>),
    signal: &AbortSignal,
) -> Outcome {
    let mut error = fault(status_code(status), format!("{label} HTTP request failed ({status})"));
    put(&mut error, "status", json!(status));
    if let Some(id) = id {
        put(&mut error, "requestId", json!(id));
    }
    if let Some(value) = retry_after {
        let delay = host
            .call("retryAfter", json!(value), signal)
            .await
            .map_err(host_failure)?;
        if delay.as_f64().is_some_and(|delay| delay > 0.0 && delay.is_finite()) {
            put(&mut error, "providerRetryAfterMs", delay);
        }
    }
    Ok(error)
}

async fn decode(
    host: &impl Host,
    plan: &Value,
    raw: Value,
    (signal, reported, text): (&AbortSignal, &mut Option<Value>, TextMode),
) -> Outcome {
    let provider = providers::Provider::read(get(plan, "kind"));
    // Keep billable counters even if sanitizing the answers fails.
    if let Some(provider) = provider.filter(|_| plan.get("questions").is_some()) {
        let usage = providers::usage(provider, &raw)?;
        if !usage.is_null() {
            *reported = Some(usage);
        }
        providers::decode(provider, &raw, get(plan, "questions"), (None, text))
    } else if get(plan, "customDecode") == true {
        let usage = host.call("usage", raw.clone(), signal).await.map_err(host_failure)?;
        if !usage.is_null() {
            *reported = Some(usage);
        }
        host.call("decode", raw, signal).await.map_err(host_failure)
    } else {
        Ok(raw)
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn status_code(status: u16) -> &'static str {
    match status {
        401 | 403 => "AUTH",
        429 => "RATE_LIMIT",
        500.. => "SERVER",
        _ => "INVALID_REQUEST",
    }
}

async fn read(
    mut body: impl ByteStream,
    length: Option<&str>,
    plan: &Value,
    (signal, text): (&AbortSignal, TextMode),
) -> Outcome {
    let label = string(get(plan, "label"));
    let max = get(plan, "maxResponse").as_u64().unwrap_or(4_194_304);
    let over_limit = || malformed(format!("{label} response exceeds byte limit"));
    if length
        .and_then(|length| length.trim().parse::<f64>().ok())
        .is_some_and(|n| n > max as f64)
    {
        return Err(over_limit());
    }
    if !body.is_present() {
        return Err(malformed(format!("{label} returned an empty response")));
    }
    let mut bytes = Vec::new();
    const CHUNK_LIMIT: usize = 100_000;
    let mut chunks = 0_usize;
    let mut validated = 0;
    loop {
        let max_empty = (CHUNK_LIMIT + 1 - chunks).min(256);
        let chunk = signal
            .race(body.next_chunk_run(max_empty))
            .await
            .map_err(|error| match error {
                HostError::Aborted(reason) => reason,
                HostError::Network(value) | HostError::Callback(value) if get(&value, "isModelError") == true => value,
                _ => malformed(format!("{label} returned an unreadable JSON response")),
            })?;
        let Some(chunk) = chunk else {
            break;
        };
        let bytes_chunk = match chunk {
            ReadChunk::Empty(count) => {
                chunks = chunks.saturating_add(count);
                None
            }
            ReadChunk::Bytes(chunk) => {
                chunks += 1;
                if bytes.len().saturating_add(chunk.len()) as u64 > max {
                    return Err(over_limit());
                }
                Some(chunk)
            }
        };
        if chunks > CHUNK_LIMIT {
            return Err(malformed(format!("{label} response exceeds chunk limit")));
        }
        let Some(chunk) = bytes_chunk else {
            continue;
        };
        bytes.extend(chunk);
        let tail = bytes.get(validated..).unwrap_or_default();
        match std::str::from_utf8(tail) {
            Ok(_) => validated = bytes.len(),
            Err(error) if error.error_len().is_none() => validated += error.valid_up_to(),
            Err(_) => return Err(malformed(format!("{label} returned an unreadable JSON response"))),
        }
    }
    parse_body(&bytes, label, text)
}

fn parse_body(bytes: &[u8], label: &str, mode: TextMode) -> Outcome {
    let text =
        std::str::from_utf8(bytes).map_err(|_| malformed(format!("{label} returned an unreadable JSON response")))?;
    mode.parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|_| malformed(format!("{label} returned invalid JSON")))
}
