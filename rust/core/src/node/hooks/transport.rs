use crate::io::{
    AbortController, AbortSignal, ByteStream, Host, HostError, HttpRequest, Value,
    bridge::{PolicyEffect, PolicyResult, callback_error},
};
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
    fault("HTTP hook failed", Some(cause))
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
    if !(200..300).contains(&response.status) {
        return Err(fault(format!("HTTP hook returned status {}", response.status), None));
    }
    let overflow = || fault(format!("HTTP hook response exceeded {limit} bytes"), None);
    if response
        .headers
        .iter()
        .any(|(name, value)| name.eq_ignore_ascii_case("content-length") && too_large(value, limit))
    {
        return Err(overflow());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.body.next_chunk().await.map_err(format_failure)? {
        if (body.len() as u64).saturating_add(chunk.len() as u64) > limit {
            return Err(overflow());
        }
        body.extend(chunk);
    }
    let body = String::from_utf8_lossy(&body);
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

pub async fn http(host: &impl Host, input: &Value, signal: &AbortSignal) -> PolicyResult {
    if let Some(reason) = signal.reason() {
        return Err(fault("HTTP hook failed", Some(reason)));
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
            Some(reason) => Err(fault("HTTP hook aborted", Some(reason))),
            None => response,
        },
        Either::Right((timer, _)) => match timer {
            Err(HostError::Aborted(reason)) => Err(fault("HTTP hook aborted", Some(reason))),
            _ => {
                let failure = fault(format!("HTTP hook timed out after {timeout} ms"), None);
                controller.abort(failure.clone());
                Err(failure)
            }
        },
    }
}
