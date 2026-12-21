use super::Value;
use serde_json::{Map, json};

pub(super) fn shape(outcome: &mut Value) {
    let Some(data) = outcome.as_object_mut() else { return };
    if data.get("phase").is_none_or(|value| value != "failed") {
        return;
    }
    let reason = data.get("reason").and_then(Value::as_str).unwrap_or_default();
    let cause = data.get("error").cloned().unwrap_or_default();
    let mut fault = Map::new();
    if reason == "attempt" {
        let message = cause
            .get("message")
            .cloned()
            .unwrap_or_else(|| json!("Embedding adapter failed"));
        let code = cause
            .get("failureCode")
            .cloned()
            .unwrap_or_else(|| json!(crate::embedding::errors::UNKNOWN));
        fault.extend([("message".into(), message), ("code".into(), code)]);
        for (source, target) in [
            ("status", "status"),
            ("requestId", "requestId"),
            ("retryAfter", "providerRetryAfterMs"),
            ("original", "original"),
        ] {
            if let Some(value) = cause.get(source).filter(|value| !value.is_null()) {
                fault.insert(target.into(), value.clone());
            }
        }
        fault.insert("cause".into(), cause);
    } else {
        let message = if reason == "duringSleep" {
            fault.insert("cause".into(), cause);
            "embedding call aborted while waiting to retry"
        } else {
            "embedding call aborted before dispatch"
        };
        fault.extend([
            ("message".into(), json!(message)),
            ("code".into(), json!(crate::embedding::errors::ABORTED)),
        ]);
    }
    data.insert("error".into(), Value::Object(fault));
}
