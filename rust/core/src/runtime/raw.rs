use std::pin::pin;

use futures_util::future::{Either, select};
use serde_json::json;

use crate::io::{AbortSignal, Host, HostError, Value};

pub async fn close_adapter(host: &impl Host, signal: &AbortSignal, timeout_ms: u64) -> Result<bool, HostError> {
    let closing = pin!(host.call("close", Value::Null, signal));
    let deadline = pin!(host.sleep(timeout_ms, signal));
    match select(closing, deadline).await {
        Either::Left((_, _)) => Ok(true),
        Either::Right((expired, _)) => expired.map(|()| false),
    }
}

pub fn adapter_failure_kind(aborted: bool, code: &str) -> &'static str {
    if aborted || code == "ABORTED" {
        "aborted"
    } else {
        "error"
    }
}

pub(super) fn failure(input: &Value) -> Value {
    let aborted = input.get("aborted").and_then(Value::as_bool).unwrap_or_default();
    let code = input.get("code").and_then(Value::as_str).unwrap_or_default();
    json!(adapter_failure_kind(aborted, code))
}
