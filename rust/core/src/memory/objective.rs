use serde_json::{Value, json};

use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};

const MARKER: &str = "…[objective truncated]";

pub(super) fn collect(max_chars: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let max = max_chars
        .as_u64()
        .ok_or_else(|| policy_fault("TypeError", "Invalid objective limit"))?;
    let mut length = 0;
    let mut append = Value::Null;
    loop {
        let next = host("nextText", append)?;
        let Some(units) = next.as_u64() else {
            return host("finish", json!([MARKER, null]));
        };
        let separator = u64::from(length > 0);
        let remaining = max.saturating_sub(length);
        if separator + units <= remaining {
            append = json!([separator, units, 0]);
            length += separator + units;
        } else {
            let room = remaining.saturating_sub(separator);
            let marker = u64::try_from(MARKER.encode_utf16().count()).unwrap_or_default();
            let available = room.saturating_sub(marker);
            append = json!([separator.min(remaining), available, room - available]);
            return host("finish", json!([MARKER, append]));
        }
    }
}
