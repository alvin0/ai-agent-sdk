use serde_json::{Value, json};

pub(super) fn normalize(input: &Value) -> Value {
    match check(input.as_str().unwrap_or_default()) {
        Ok(value) => json!({ "ok": true, "value": value }),
        Err(reason) => json!({ "ok": false, "reason": reason }),
    }
}

fn check(raw: &str) -> Result<&str, &'static str> {
    let value = crate::provider_http::policy::js_trim(raw);
    if value.is_empty() {
        Err("empty")
    } else if value.bytes().all(|byte| (b'!'..=b'~').contains(&byte)) {
        Ok(value)
    } else {
        Err("illegalCharacters")
    }
}

#[cfg(feature = "js-glue")]
pub(crate) fn refusal(reason: &str, provider: &str, reference: &str) -> String {
    if reason == "empty" {
        format!("{provider}: the API key resolved from {reference} is blank; set {reference} to the raw key")
    } else {
        format!(
            "{provider}: the API key resolved from {reference} contains characters no HTTP header can carry; \
             set {reference} to the raw key alone"
        )
    }
}
