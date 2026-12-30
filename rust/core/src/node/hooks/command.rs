use super::{limits, transport, wire};
use crate::io::{AbortSignal, Host, HostError, Value};
use serde_json::json;

pub(crate) fn timeout_message(timeout: f64) -> String {
    format!("Command hook timed out after {timeout} ms")
}

/// Run the command protocol over an application-supplied process effect. The
/// effect owns the process tree and returns the captured exit status and text.
pub async fn command(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, HostError> {
    let options = input.get("options").unwrap_or(&Value::Null);
    let deadline = limit("timeout", options.get("timeoutMs"));
    let max_bytes = limit(
        "maxBytes",
        options.get("maxOutputBytes").filter(|value| !value.is_null()),
    );
    if let Some(fault) = [&deadline, &max_bytes]
        .into_iter()
        .find(|value| value.get("hookError").is_some())
    {
        return Ok(fault.clone());
    }
    let payload = json!({
        "invocation": transport::invocation(options),
        "cwd": input.get("cwd"),
        "wire": wire(input).to_string(),
        "timeoutMs": deadline,
        "maxOutputBytes": max_bytes,
    });
    let result = match signal.reason() {
        None => host.call("hooks.command", payload, signal).await,
        Some(reason) => Err(HostError::Aborted(reason)),
    };
    let result = match result {
        Ok(result) => result,
        Err(HostError::Timeout) => {
            return Ok(json!({"hookError": timeout_message(deadline.as_f64().unwrap_or_default())}));
        }
        Err(HostError::Aborted(reason)) => {
            return Ok(json!({"hookError": super::COMMAND_ABORTED, "cause": reason}));
        }
        Err(error) => return Err(error),
    };
    let capture = transport::capture(&json!({
        "code": result.get("code"), "childSignal": result.get("childSignal"),
        "stdout": result.get("stdoutOverflow"), "stderr": result.get("stderrOverflow"), "limit": max_bytes,
    }));
    if !capture.is_null() {
        return Ok(capture);
    }
    Ok(transport::command_output(&json!({
        "event": input.pointer("/fields/hookEventName"),
        "code": result.get("code"), "stdout": result.get("stdout"), "stderr": result.get("stderr"),
    })))
}

fn limit(operation: &str, value: Option<&Value>) -> Value {
    let input = value.map_or_else(|| json!({}), |value| json!({ "limit": value }));
    limits(operation, &input)
}

/// Decode the retained stream, leaving any byte-capped UTF-8 suffix buffered.
pub fn decode_capture(bytes: &[u8], overflow: bool) -> String {
    let mut output = String::new();
    let mut chunks = bytes.utf8_chunks().peekable();
    while let Some(chunk) = chunks.next() {
        output.push_str(chunk.valid());
        if !chunk.invalid().is_empty() {
            let incomplete = chunks.peek().is_none()
                && std::str::from_utf8(chunk.invalid()).is_err_and(|error| error.error_len().is_none());
            if !overflow || !incomplete {
                output.push(char::REPLACEMENT_CHARACTER);
            }
        }
    }
    output
}
