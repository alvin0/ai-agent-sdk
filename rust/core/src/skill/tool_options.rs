use super::options::DEFAULTS;
use crate::{
    io::bridge::{PolicyEffect, PolicyResult, policy_fault},
    js_json_utf16::text_size,
};
use serde_json::{Map, Value, json};

pub(crate) const OPTIONS: [(&str, u32, u32, u32); 10] = [
    ("maxCatalogChars", DEFAULTS.max_catalog_chars, 512, 100_000),
    ("searchLimit", DEFAULTS.search_limit, 1, 100),
    ("maxWholeResourceChars", DEFAULTS.max_whole_resource_chars, 256, 40_000),
    ("maxManifestChars", DEFAULTS.max_manifest_chars, 256, 40_000),
    ("maxSearchResultChars", DEFAULTS.max_search_result_chars, 256, 40_000),
    ("maxSearchResources", DEFAULTS.max_search_resources, 1, 256),
    ("maxSearchInputChars", DEFAULTS.max_search_input_chars, 256, 10_240_000),
    ("operationTimeoutMs", 1, 1, 2_147_483_647),
    ("maxSkills", DEFAULTS.max_skills, 1, 100_000),
    (
        "maxDiscoveryBytes",
        DEFAULTS.max_discovery_bytes,
        1024,
        128 * 1024 * 1024,
    ),
];

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    if operation == "toolOptions" {
        return options(host);
    }
    if !input.get("object").and_then(Value::as_bool).unwrap_or_default() {
        return Err(policy_fault("TypeError", "arguments must be an object"));
    }
    match input.get("tool").and_then(Value::as_str) {
        Some("load") => Ok(json!({ "skillId": text(host, "skillId", false)? })),
        Some("search") => {
            let query = text(host, "query", false)?;
            if query.as_str().is_some_and(|query| text_size(query).0 > 1024) {
                return Err(policy_fault("RangeError", "query must not exceed 1024 characters"));
            }
            Ok(json!({ "query": query, "skillId": text(host, "skillId", false)? }))
        }
        Some("read") => {
            let mut args = json!({
                "skillId": text(host, "skillId", false)?,
                "path": text(host, "path", false)?,
                "section": text(host, "section", true)?,
                "offset": argument_number(host, "offset", 0, 9_007_199_254_740_991)?,
            });
            if host("present", json!("maxChars"))?.as_bool() == Some(true)
                && let Some(args) = args.as_object_mut()
            {
                args.insert("maxChars".into(), argument_number(host, "maxChars", 1, 40_000)?);
            }
            Ok(args)
        }
        _ => Err(policy_fault("TypeError", "Unknown skill tool")),
    }
}

fn options(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut options = Map::new();
    for (key, default, min, max) in OPTIONS {
        if key == "operationTimeoutMs" && host("present", json!(key))?.as_bool() != Some(true) {
            continue;
        }
        let value = host("get", json!(key))?;
        let value = if value.is_null() { json!(default) } else { value };
        let value = check(key, value.as_u64(), min, max)?;
        options.insert(key.into(), json!(value));
    }
    Ok(Value::Object(options))
}

pub(super) fn check(key: &str, value: Option<u64>, min: u32, max: u32) -> Result<u64, Value> {
    value
        .filter(|n| (u64::from(min)..=u64::from(max)).contains(n))
        .ok_or_else(|| {
            policy_fault(
                "RangeError",
                format!("skill {key} must be an integer between {min} and {max}"),
            )
        })
}

fn text(host: &mut PolicyEffect<'_>, key: &str, nullable: bool) -> PolicyResult {
    let value = host("get", json!(key))?;
    if (nullable && value.is_null())
        || value.as_str().is_some_and(|text| {
            text.chars()
                .any(|ch| !u16::try_from(u32::from(ch)).is_ok_and(crate::js_text::is_js_whitespace))
        })
    {
        return Ok(value);
    }
    Err(policy_fault("TypeError", format!("{key} must be a non-empty string")))
}

fn argument_number(host: &mut PolicyEffect<'_>, key: &str, min: u64, max: u64) -> PolicyResult {
    let value = host("get", json!(key))?;
    let value = if value.is_null() { json!(0) } else { value };
    integer(&value, min, max).map(|value| json!(value)).ok_or_else(|| {
        policy_fault(
            "RangeError",
            format!("{key} must be an integer between {min} and {max}"),
        )
    })
}

fn integer(value: &Value, min: u64, max: u64) -> Option<u64> {
    value.as_u64().filter(|value| (min..=max).contains(value))
}
