use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::{Value, json};

/// Capture middleware from the inside out before opening the composed stream.
pub fn stream_middleware(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let count = host("length", Value::Null)?.as_u64().unwrap_or_default();
    for index in (0..count).rev() {
        host("wrap", json!(index))?;
    }
    host("open", Value::Null)
}

pub fn positive(value: &Value, label: &str) -> PolicyResult {
    if value
        .as_f64()
        .is_some_and(|number| (1.0..=9_007_199_254_740_991.0).contains(&number) && number.fract() == 0.0)
    {
        return Ok(value.clone());
    }
    Err(policy_fault(
        "RangeError",
        format!("ModelRegistry {label} must be a positive safe integer"),
    ))
}

pub(crate) const INVALID_NAME_LENGTH: u32 = 0;

pub fn adapter_info(route: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    if host("idIsString", Value::Null)? == true
        && &host("id", Value::Null)? == route
        && host("nameIsString", Value::Null)? == true
        && host("nameLength", Value::Null)? != INVALID_NAME_LENGTH
    {
        return Ok(Value::Null);
    }
    invalid_metadata(route)
}

pub(super) fn invalid_metadata(route: &Value) -> PolicyResult {
    let route = route.as_str().unwrap_or_default();
    let message = format!("adapter metadata for route \"{route}\" must preserve its id and carry a non-empty name");
    Err(json!({"name": "ModelError", "message": message, "code": "INVALID_ADAPTER"}))
}

pub fn defaults(host: &mut PolicyEffect<'_>) -> PolicyResult {
    for (key, label) in [
        ("contextWindow", "defaults.contextWindow"),
        ("maxTokens", "defaults.maxTokens"),
    ] {
        let key = json!(key);
        if host("present", key.clone())? == true {
            positive(&host("number", key)?, label)?;
        }
    }
    let modalities = json!("inputModalities");
    if host("present", modalities)? == true {
        let length = host("modalitiesLength", Value::Null)?;
        if length == 0 || host("uniqueModalities", Value::Null)? != host("modalitiesLength", Value::Null)? {
            return Err(policy_fault(
                "RangeError",
                "ModelRegistry defaults.inputModalities must be non-empty and unique",
            ));
        }
    }
    for key in ["contextWindow", "maxTokens", "inputModalities"] {
        let key = json!(key);
        if host("present", key.clone())? == true {
            let operation = if key == "inputModalities" { "copyList" } else { "copy" };
            host(operation, key)?;
        }
    }
    Ok(Value::Null)
}

/// A route skips the registry stream only while its adapter inherits these.
#[cfg(feature = "js-glue")]
pub(crate) const INHERITED: [&str; 4] = ["prepareCall", "resolveModel", "providerInfo", "providerRetryPolicy"];
#[cfg(feature = "js-glue")]
pub(crate) const PACKET_MARKER: &str = "@alvin0/ai-agent-sdk/provider-http-history-packet";

/// A single admission captures limits and the availability of live host
/// resources. A direct lookup is possible only without observation or defaults.
pub fn admission(packet: &str) -> String {
    static DEFAULTS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    if packet == r#"[["undefined"],["undefined"],"undefined","undefined","undefined",false]"# {
        return DEFAULTS.get_or_init(|| admission_packet(packet)).clone();
    }
    admission_packet(packet)
}

fn admission_packet(packet: &str) -> String {
    use crate::history::storage::limit_value;
    let Ok((models, bytes, observation, defaults, identity, inherited)) =
        serde_json::from_str::<(Value, Value, String, String, String, bool)>(&crate::js_json_utf16::encode(packet))
    else {
        return json!({"error":{"kind":"TypeError","message":"invalid registry limit packet"}}).to_string();
    };
    let result = || -> PolicyResult {
        let limit = |field: &Value, default: u64, name: &str| {
            let v = limit_value(field);
            if v.is_null() {
                Ok(json!(default))
            } else {
                positive(&v, name)
            }
        };
        use crate::composition::registry::catalog::{DEFAULT_BYTES, DEFAULT_MODELS};
        let models = limit(&models, u64::from(DEFAULT_MODELS), "maxCatalogModels")?;
        let bytes = limit(&bytes, u64::from(DEFAULT_BYTES), "maxCatalogBytes")?;
        let retry = super::config::retry(&Value::Null, &mut |_, _| Err(Value::Null))?;
        let absent = |tag: &str| matches!(tag, "undefined" | "null");
        let mode = if !absent(&defaults) {
            "supplied"
        } else if inherited {
            "validateEmpty"
        } else {
            "empty"
        };
        Ok(json!({"maxCatalogModels":models,"maxCatalogBytes":bytes,"retry":retry,
        "resource":absent(&identity).then(||json!({"sdkName":"ai-agent-sdk","runtime":"unknown"})),
        "defaults":mode,"dispatch":observation=="undefined"&&defaults=="undefined"}))
    };
    result()
        .unwrap_or_else(|error| json!({"error":{"kind":error.get("name"),"message":error.get("message")}}))
        .to_string()
}

#[test]
fn registry_limit_tags_preserve_non_numbers() {
    for field in [
        r#"["string","1"]"#,
        r#"["boolean",true]"#,
        r#"["number","NaN"]"#,
        r#"["object"]"#,
    ] {
        let packet = format!(r#"[{field},["undefined"],"undefined","undefined","undefined",false]"#);
        assert!(admission(&packet).contains("RangeError"));
    }
}
