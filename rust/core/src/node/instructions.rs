pub use super::instructions_defaults::*;
use super::{field, put};
pub mod format;
use format::dedupe;
mod discovery;
pub mod project;

use crate::{
    io::{
        Value,
        bridge::{PolicyEffect, PolicyResult, policy_fault},
    },
    js_text::is_js_whitespace,
};
use serde_json::json;
use std::cmp::Ordering;

pub use discovery::run;

fn trim(value: &str) -> &str {
    value.trim_matches(|c: char| u16::try_from(u32::from(c)).is_ok_and(is_js_whitespace))
}

fn text<'a>(input: &'a Value, name: &str) -> &'a str {
    input.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn array<'a>(input: &'a Value, name: &str) -> &'a [Value] {
    input.get(name).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn number(input: &Value, name: &str, fallback: u64) -> Result<u64, Value> {
    let Some(value) = input.get(name) else {
        return Ok(fallback);
    };
    value
        .as_f64()
        .filter(|value| value.is_finite() && *value > 0.0)
        .map(|value| format!("{:.0}", value.floor()).parse().unwrap_or(u64::MAX))
        .ok_or_else(|| policy_fault("TypeError", format!("{name} must be a positive finite number")))
}

fn options(input: &Value) -> PolicyResult {
    let mut resolved = json!({
        "id": SECTION_ID, "cwd": field(input, "cwd"), "projectRootMarkers": ROOT_MARKERS,
        "fileNames": FILE_NAMES, "perDirectory": "first", "nested": true,
        "intro": INTRO, "retractionText": RETRACTION,
    });
    let options = field(input, "options");
    let max = number(options, "maxBytes", MAX_BYTES)?;
    for key in [
        "id",
        "cwd",
        "fileNames",
        "projectRootMarkers",
        "perDirectory",
        "nested",
        "intro",
        "retractionText",
        "globalFile",
    ] {
        if let Some(value) = options.get(key).filter(|value| !value.is_null()) {
            put(&mut resolved, key, value.clone());
        }
    }
    let names: Vec<_> = array(&resolved, "fileNames")
        .iter()
        .filter_map(Value::as_str)
        .filter(|name| !matches!(*name, "" | "." | "..") && !name.contains(['/', '\\']))
        .collect();
    if names.is_empty() {
        return Err(policy_fault(
            "TypeError",
            "fileNames must contain at least one plain file name",
        ));
    }
    let names = json!(names);
    put(&mut resolved, "fileNames", names);
    put(&mut resolved, "maxBytes", json!(max));
    put(
        &mut resolved,
        "maxFileBytes",
        json!(number(options, "maxFileBytes", max)?),
    );
    put(
        &mut resolved,
        "maxNestedDirs",
        json!(number(options, "maxNestedDirs", MAX_NESTED_DIRS)?),
    );
    put(
        &mut resolved,
        "maxTrackedScopes",
        json!(number(options, "maxTrackedScopes", MAX_TRACKED_SCOPES)?),
    );
    Ok(resolved)
}

fn touch(input: &Value) -> Value {
    json!(touch_path(
        field(input, "failed").as_bool() == Some(true),
        text(input, "rawArguments")
    ))
}

/// Default path detection for successful non-skill file calls.
pub fn touch_path(failed: bool, raw_arguments: &str) -> Option<String> {
    if failed {
        return None;
    }
    let args: Value = serde_json::from_str(raw_arguments).ok()?;
    if field(&args, "skillId").is_string() {
        return None;
    }
    ["file_path", "filePath", "path"]
        .iter()
        .map(|key| trim(text(&args, key)))
        .find(|path| !path.is_empty())
        .map(str::to_owned)
}

fn render(files: &[Value], config: &Value) -> Value {
    let limit = field(config, "maxBytes").as_u64().unwrap_or_default();
    json!(format::plan(files, text(config, "intro"), limit))
}

/// Order nested paths by depth and then by UTF-16 path units.
pub fn compare(left: &str, right: &str, separator: &str) -> Ordering {
    left.split(separator)
        .count()
        .cmp(&right.split(separator).count())
        .then_with(|| left.encode_utf16().cmp(right.encode_utf16()))
}

fn by_scope(input: &Value) -> Value {
    let scope = field(input, "scope");
    json!(format!("{}\0{}", text(scope, "agentId"), text(scope, "conversationId")))
}

fn state(operation: &str, input: &Value) -> Value {
    let mut scopes = array(input, "scopes").to_vec();
    let key = by_scope(input);
    let index = scopes.iter().position(|scope| field(scope, "key") == &key);
    if operation == "loaded" {
        return index
            .and_then(|index| scopes.get(index))
            .map_or_else(|| json!([]), |entry| field(entry, "loaded").clone());
    }
    let mut entry = index.map(|index| scopes.drain(index..=index).next().unwrap_or_default());
    if operation == "begin" {
        entry = Some(entry.unwrap_or_else(|| {
            json!({
                "key": key, "id": field(input, "id"), "dirs": [], "reported": false, "loaded": [],
            })
        }));
        scopes.extend(entry.clone());
        let max = field(input, "maxTrackedScopes")
            .as_u64()
            .and_then(|value| usize::try_from(value).ok())
            .unwrap_or(usize::MAX);
        scopes.drain(..scopes.len().saturating_sub(max));
    } else if let (Some(index), Some(mut entry)) = (index, entry.take()) {
        if field(&entry, "id") == field(input, "id") {
            put(&mut entry, "loaded", field(input, "loaded").clone());
        }
        scopes.insert(index, entry);
    }
    json!({ "entry": entry, "scopes": scopes })
}

pub fn policy(operation: &str, input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    match operation {
        "options" => options(input),
        "touch" => Ok(touch(input)),
        "dedupe" => Ok(json!(dedupe(array(input, "files")))),
        "render" => Ok(render(array(input, "files"), field(input, "config"))),
        "compare" => Ok(json!(
            match compare(text(input, "left"), text(input, "right"), text(input, "sep")) {
                Ordering::Less => -1,
                Ordering::Equal => 0,
                Ordering::Greater => 1,
            }
        )),
        "begin" | "loaded" | "complete" => Ok(state(operation, input)),
        "track" => discovery::track(input, effect),
        "ancestors" | "descendants" => discovery::path_policy(operation, input, effect),
        _ => Err(policy_fault(
            "Error",
            format!("Unknown instruction policy: {operation}"),
        )),
    }
}
