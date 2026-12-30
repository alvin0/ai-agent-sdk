use crate::io::{
    AbortController, AbortSignal, ByteStream, Host, HostError, HttpRequest, Value,
    bridge::{PolicyEffect, PolicyResult, callback_error},
};
use crate::run_engine::agent::{Error, HookOutput};
use futures_util::future::{Either, select};
use regex::Regex;
use serde_json::json;
use std::{pin::pin, sync::OnceLock};

use super::{field, text, trim};

pub(super) fn headers(input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut result = Vec::new();
    let allow = field(input, "allowed").as_array();
    let cwd = text(input, "cwd");
    static ENV: OnceLock<Option<Regex>> = OnceLock::new();
    let pattern = ENV.get_or_init(|| Regex::new(r"\$\{([a-zA-Z_][a-zA-Z0-9_]*)\}|\$([a-zA-Z_][a-zA-Z0-9_]*)").ok());
    let Some(pattern) = pattern else { return Ok(json!([])) };
    for (key, value) in field(input, "headers").as_object().into_iter().flatten() {
        let value = value.as_str().unwrap_or_default();
        let mut output = String::new();
        let mut end = 0;
        for mat in pattern.captures_iter(value) {
            let Some(token) = mat.get(0) else { continue };
            output.push_str(value.get(end..token.start()).unwrap_or_default());
            end = token.end();
            let Some(name) = mat.get(1).or_else(|| mat.get(2)).map(|name| name.as_str()) else {
                continue;
            };
            let granted = allow.is_some_and(|allow| allow.contains(&json!(name)));
            let project = field(input, "expand") == true && token.as_str() == "${HOOK_PROJECT_DIR}";
            if project || (granted && name == "HOOK_PROJECT_DIR") {
                output.push_str(cwd);
            } else if granted {
                let value = effect("env", json!(name))?;
                output.push_str(value.as_str().unwrap_or_default());
            }
        }
        output.push_str(value.get(end..).unwrap_or_default());
        result.push(json!([key, output]));
    }
    Ok(json!(result))
}

pub(super) fn invocation(input: &Value) -> Value {
    let command = text(input, "command");
    match text(input, "shell") {
        "bash" => json!({ "command": "bash", "args": ["-c", command], "shell": false }),
        "powershell" => {
            let executable = if field(input, "windows") == true {
                "powershell.exe"
            } else {
                "pwsh"
            };
            let script = format!(
                concat!(
                    "[Console]::OutputEncoding = $OutputEncoding = [System.Text.UTF8Encoding]::new($false)\n",
                    "{}\nif ($null -ne $LASTEXITCODE) {{ exit $LASTEXITCODE }}"
                ),
                command
            );
            let args = ["-NoProfile", "-NonInteractive", "-Command", &script];
            json!({ "command": executable, "args": args, "shell": false })
        }
        _ => json!({ "command": command, "args": input.get("args").cloned().unwrap_or_else(|| json!([])),
            "shell": field(input, "shell") == true }),
    }
}

pub(super) fn capture(input: &Value) -> Value {
    let code = field(input, "code");
    let limit = field(input, "limit");
    if code.is_null() {
        let signal = field(input, "childSignal").as_str().unwrap_or("an unknown signal");
        return json!({ "hookError": format!("Command hook terminated by {signal}") });
    }
    if code != 2 {
        for name in ["stdout", "stderr"] {
            if field(input, name) == true {
                return json!({ "hookError": format!("Command hook {name} exceeded {limit} bytes") });
            }
        }
    }
    Value::Null
}

pub(super) fn command_output(input: &Value) -> Value {
    let event = text(input, "event");
    let reason = trim(text(input, "stderr"));
    let code = field(input, "code");
    if code == 2 {
        return json!({ "value": super::exit(event, reason) });
    }
    if code != 0 {
        let detail = if reason.is_empty() {
            String::new()
        } else {
            format!(": {reason}")
        };
        return json!({ "hookError": format!("Command hook exited with code {code}{detail}") });
    }
    let output = text(input, "stdout");
    let parsed = super::parse_object(output);
    if parsed.is_null() {
        json!({ "value": super::plain(event, output) })
    } else {
        json!({ "output": parsed })
    }
}

fn fault(message: impl Into<String>, cause: Option<Value>) -> Value {
    json!({ "nodeFault": true, "message": message.into(), "cause": cause })
}

fn format_failure(error: HostError) -> Value {
    let cause = match error {
        HostError::Network(cause) => cause,
        other => callback_error(other),
    };
    fault(super::HTTP_FAILED, Some(cause))
}

fn too_large(value: &str, limit: u64) -> bool {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .is_some_and(|length| length > limit as f64)
}

pub(super) fn take_body(input: &Value) -> bool {
    field(input, "status")
        .as_u64()
        .is_some_and(|status| (200..300).contains(&status))
        && !too_large(
            text(input, "length"),
            field(input, "limit").as_u64().unwrap_or_default(),
        )
}

async fn request(host: &impl Host, input: &Value, limit: u64, signal: &AbortSignal) -> PolicyResult {
    let headers = field(input, "headers")
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|pair| {
            let pair = pair.as_array()?;
            Some((pair.first()?.as_str()?.into(), pair.get(1)?.as_str()?.into()))
        })
        .collect();
    let request = HttpRequest {
        url: text(input, "url").into(),
        method: "POST".into(),
        headers,
        body: Some(text(input, "wire").as_bytes().to_vec()),
    };
    let mut response = host.fetch(request, signal).await.map_err(format_failure)?;
    let lengths = response
        .headers
        .into_iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case("content-length"))
        .map(|(_, value)| value);
    let mut body = Response::admit(response.status, lengths, limit)?;
    while let Some(chunk) = response.body.next_chunk().await.map_err(format_failure)? {
        body.append(&chunk)?;
    }
    body.decode()
}

/// Bounded HTTP hook reply. Construct only after headers have arrived.
pub struct Response {
    limit: u64,
    bytes: Vec<u8>,
}

impl Response {
    fn admit(status: u16, mut lengths: impl Iterator<Item = String>, limit: u64) -> Result<Self, Value> {
        if !(200..300).contains(&status) {
            return Err(fault(format!("HTTP hook returned status {status}"), None));
        }
        let body = Self {
            limit,
            bytes: Vec::new(),
        };
        if lengths.any(|value| too_large(&value, limit)) {
            return Err(body.overflow());
        }
        Ok(body)
    }
    fn overflow(&self) -> Value {
        fault(format!("HTTP hook response exceeded {} bytes", self.limit), None)
    }
    fn append(&mut self, chunk: &[u8]) -> Result<(), Value> {
        let len = self.bytes.len().saturating_add(chunk.len());
        if u64::try_from(len).unwrap_or(u64::MAX) > self.limit {
            return Err(self.overflow());
        }
        self.bytes.extend_from_slice(chunk);
        Ok(())
    }
    fn decode(self) -> PolicyResult {
        let body = String::from_utf8_lossy(&self.bytes);
        let body = body.strip_prefix('\u{feff}').unwrap_or(&body);
        if body.is_empty() {
            return Ok(Value::Null);
        }
        let result = super::parse_object(body);
        if result.is_null() {
            Err(fault("HTTP hook response must be one JSON object or empty", None))
        } else {
            Ok(result)
        }
    }

    /// Reject a bad status or overlong declared length before buffering any content.
    pub fn start(status: u16, length: Option<String>, limit: u64) -> Result<Self, Error> {
        Self::admit(status, length.into_iter(), limit).map_err(super::native::failure)
    }
    /// Append a read without ever retaining more than the admitted limit.
    pub fn push(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.append(bytes).map_err(super::native::failure)
    }
    /// Decode one response, then apply event-specific policy. Empty content yields a default reply.
    pub fn finish(
        self,
        request: &super::native::Payload,
        report: impl FnMut(super::native::HookDiagnostic),
    ) -> Result<HookOutput, Error> {
        request.output(&self.decode().map_err(super::native::failure)?, report)
    }
}

pub async fn http(host: &impl Host, input: &Value, signal: &AbortSignal) -> PolicyResult {
    if let Some(reason) = signal.reason() {
        return Err(fault(super::HTTP_FAILED, Some(reason)));
    }
    let limit = field(input, "limit").as_u64().unwrap_or_default();
    let timeout = field(input, "timeout").as_u64().unwrap_or_default();
    let controller = AbortController::child(signal);
    let response_signal = controller.signal();
    let mut request = pin!(request(host, input, limit, &response_signal));
    let mut timer = pin!(host.sleep(timeout, signal));
    let result = select(request.as_mut(), timer.as_mut()).await;
    match result {
        Either::Left((response, _)) => match signal.reason() {
            Some(reason) => Err(fault(super::HTTP_ABORTED, Some(reason))),
            None => response,
        },
        Either::Right((timer, _)) => match timer {
            Err(HostError::Aborted(reason)) => Err(fault(super::HTTP_ABORTED, Some(reason))),
            _ => {
                let failure = fault(super::http_timeout(timeout), None);
                controller.abort(failure.clone());
                Err(failure)
            }
        },
    }
}
