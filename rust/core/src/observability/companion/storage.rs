mod browser;
pub(crate) mod journal;
mod journal_options;
mod transaction;

pub use transaction::transact;

use crate::io::bridge::sync_policy::{Fault, Host};
use crate::observation::string;
use serde_json::{Value, json};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    Ok(match operation {
        "storage.positive" => return positive(input),
        "journal.limits" | "journal.runtimeOptions" => return journal_options::dispatch(operation, host),
        "browser.identity" => browser_identity(input),
        "browser.databaseName" => {
            let name = crate::provider_http::policy::js_trim(string(Some(input)));
            if !(1..=128).contains(&crate::js_json_utf16::text_size(name).0) {
                return Err(Fault::invalid(
                    "IndexedDB observation databaseName must contain 1-128 characters",
                ));
            }
            json!(name)
        }
        "browser.fits" => json!(
            number(input, "eventCount") < number(input, "maxEvents")
                && number(input, "totalBytes") + number(input, "incomingBytes") <= number(input, "maxBytes")
        ),
        "browser.evictionUsage" => {
            let mut usage = input.get("usage").cloned().unwrap_or_default();
            transaction::update_usage(&mut usage, -1, -number(input, "bytes"));
            usage
        }
        "browser.visibility" => json!(input == "hidden"),
        "storage.admitLifecycle" => {
            json!(input.get(0) == Some(&Value::Bool(false)) && input.get(1) == Some(&Value::Bool(false)))
        }
        "browser.evictable" => json!(["verbose", "normal"]),
        "storage.effect" => return host(string(Some(input)), Value::Null),
        operation if operation.starts_with("journal.") => return journal_policy(operation, input, host),
        operation if operation.starts_with("browser.") => return browser::dispatch(operation, input),
        _ => return Err(Fault::invalid("unknown observation storage policy operation")),
    })
}

fn positive(input: &Value) -> Result<Value, Fault> {
    let value = input.get("value").and_then(Value::as_f64);
    if !value.is_some_and(|value| (1.0..=9_007_199_254_740_991.0).contains(&value) && value.fract() == 0.0) {
        let field = string(input.get("field"));
        return Err(Fault::new(
            "RangeError",
            format!("{field} must be a positive safe integer"),
        ));
    }
    Ok(input.get("value").cloned().unwrap_or_default())
}

fn journal_policy(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    Ok(match operation {
        "journal.boundary" => match string(Some(input)) {
            "operational" => json!(["none"]),
            "audit" | "reliable" => json!(["local-durable"]),
            _ => return Err(Fault::invalid("journal mode is invalid")),
        },
        "journal.segmentId" => {
            let id: String = string(Some(input))
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                .collect();
            if !(8..=64).contains(&id.len()) {
                return Err(Fault::invalid("journal segmentId must yield 8-64 safe characters"));
            }
            json!(id)
        }
        "journal.delete" => json!(
            input.get("acknowledged") == Some(&Value::Bool(true))
                && (input
                    .get("now")
                    .and_then(Value::as_f64)
                    .is_none_or(|now| now - number(input, "mtimeMs") >= number(input, "retentionMs"))
                    || number(input, "retained") > number(input, "maxRetainedBytes"))
        ),
        "journal.rotate" => json!(
            input.get("day") != input.get("currentDay")
                || (number(input, "bytes") > 0.0
                    && number(input, "bytes") + number(input, "incomingBytes") > number(input, "maxSegmentBytes"))
        ),
        "journal.sync" => json!(
            if number(input, "unsyncedCritical") >= number(input, "syncRecordCount") {
                "immediate"
            } else if input.get("scheduled") == Some(&Value::Bool(true)) {
                "pending"
            } else {
                "timer"
            }
        ),
        "journal.segment" => json!(provider_segment(string(Some(input)))),
        "journal.id" => {
            if !safe_id(string(Some(input))) {
                return Err(Fault::invalid("journal id is invalid"));
            }
            input.clone()
        }
        _ => return journal::dispatch(operation, input, host),
    })
}

pub(super) fn safe_id(text: &str) -> bool {
    let mut bytes = text.bytes();
    text.len() <= 64
        && bytes.next().is_some_and(|byte| byte.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn number(value: &Value, key: &str) -> f64 {
    value.get(key).and_then(Value::as_f64).unwrap_or_default()
}

fn provider_segment(value: &str) -> String {
    if value.is_empty() {
        return "_unknown".into();
    }
    let safe: String = value
        .encode_utf16()
        .map(|unit| {
            let character = char::from_u32(u32::from(unit)).unwrap_or('_');
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if safe.starts_with('.') {
        format!("_{}", safe.trim_start_matches('.'))
    } else {
        safe
    }
}

fn browser_identity(input: &Value) -> Value {
    if let Some(event_id) = input.get("eventId") {
        let correlation = input.get("correlation").unwrap_or(&Value::Null);
        json!({ "itemKind": "event", "id": event_id,
            "runId": correlation.get("runId"), "sequence": input.get("sequence"), "priority": input.get("priority") })
    } else {
        let run_id = string(input.get("runId"));
        json!({ "itemKind": "run-record", "runId": run_id, "sequence": -1,
            "id": format!("run:{run_id}"), "priority": "critical" })
    }
}
