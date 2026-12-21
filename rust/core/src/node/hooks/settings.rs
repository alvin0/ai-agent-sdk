use crate::io::{
    Value,
    bridge::{PolicyEffect, PolicyResult},
};
use serde_json::{Map, json};
use std::collections::{BTreeSet, HashSet};

use super::{field, text, trim};
const PROJECT: &str = "${HOOK_PROJECT_DIR}";

fn fault(message: impl Into<String>) -> Value {
    json!({ "message": message.into() })
}

fn message(error: &Value) -> &str {
    error.get("message").and_then(Value::as_str).unwrap_or_default()
}

fn settings(input: &Value, effect: &mut PolicyEffect<'_>) -> Result<Vec<(Value, Value)>, Value> {
    let mut files = Vec::new();
    let project = text(input, "projectDir");
    for path in field(input, "files")
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let path = effect("resolve", json!([project, path.replace(PROJECT, project)]))?;
        let data = effect("read", path.clone())?;
        let data = data.as_str().unwrap_or_default();
        let parsed = super::parse_object(data);
        if parsed.is_null() {
            effect("malformed", path.clone())?;
            return Err(fault("Settings must be a JSON object"));
        }
        files.push((path, parsed));
    }
    Ok(files)
}

fn diagnostic(effect: &mut PolicyEffect<'_>, file: &Value, event: Option<&str>, message: &str) -> Result<(), Value> {
    let mut diag = json!({ "file": file, "message": message });
    if let Some(event) = event {
        super::put(&mut diag, "event", json!(event));
    }
    effect("diagnostic", diag).map(|_| ())
}

fn matcher(value: Option<&Value>, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let Some(value) = value else {
        return Ok(json!({ "value": "*", "identity": "*" }));
    };
    let Some(value) = value.as_str() else {
        return Err(fault("matcher must be a string"));
    };
    if matches!(value, "" | "*") {
        return Ok(json!({ "value": "*", "identity": "*" }));
    }
    if value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_ ,|-".contains(&b))
    {
        let values: BTreeSet<_> = value
            .split([',', '|'])
            .map(trim)
            .filter(|value| !value.is_empty())
            .collect();
        let value = if values.is_empty() {
            "*".to_owned()
        } else {
            values.into_iter().collect::<Vec<_>>().join("|")
        };
        return Ok(json!({ "value": value, "identity": value }));
    }
    let pair = effect("matcher", json!(value))?;
    if pair.get("error").is_some() {
        return Err(fault(text(&pair, "error")));
    }
    Ok(pair)
}

fn common(input: &Value, matcher: &Value) -> PolicyResult {
    let async_flag = input.get("async").unwrap_or(&Value::Bool(false));
    if !async_flag.is_boolean() {
        return Err(fault("async must be a boolean"));
    }
    let failure = input.get("onFailure").and_then(Value::as_str).unwrap_or("ignore");
    let failure = match failure {
        "ignore" | "continue" => "ignore",
        "block" => "block",
        _ => return Err(fault("onFailure must be continue, ignore, or block")),
    };
    let timeout = if let Some(seconds) = input.get("timeout") {
        let Some(seconds) = seconds.as_f64().filter(|seconds| seconds.is_finite() && *seconds > 0.0) else {
            return Err(fault("timeout must be a positive number of seconds"));
        };
        let timeout = (seconds * 1000.0).ceil();
        if !(1.0..=2_147_483_647.0).contains(&timeout) {
            return Err(fault(
                "Hook timeoutMs must be a positive integer within Node timer limits",
            ));
        }
        json!(timeout)
    } else {
        json!(60_000)
    };
    Ok(json!({ "matcher": field(matcher, "value"), "timeoutMs": timeout, "async": async_flag, "onFailure": failure }))
}

fn command(input: &Value, text: &str, context: &Value) -> PolicyResult {
    if let Some(args) = input.get("args") {
        if input.get("shell").is_some() {
            return Err(fault("Cannot combine args with shell"));
        }
        let Some(args) = strings(args) else {
            return Err(fault(
                "args must be an array of strings and cannot be combined with shell",
            ));
        };
        let project = self::text(context, "projectDir");
        let args: Vec<_> = args.iter().map(|value| value.replace(PROJECT, project)).collect();
        return Ok(json!({ "command": text.replace(PROJECT, project), "args": args }));
    }
    let shell = input
        .get("shell")
        .filter(|value| !value.is_null())
        .cloned()
        .unwrap_or_else(|| json!("bash"));
    if shell != true && shell != "bash" && shell != "powershell" {
        return Err(fault("Invalid command shell"));
    }
    let command = if shell == "powershell" {
        text.replace(PROJECT, "${env:HOOK_PROJECT_DIR}")
    } else if shell == true && field(context, "windows") == true {
        text.replace(PROJECT, "%HOOK_PROJECT_DIR%")
    } else {
        text.to_owned()
    };
    Ok(json!({ "command": command, "shell": shell }))
}

fn strings(value: &Value) -> Option<Vec<&str>> {
    value.as_array()?.iter().map(Value::as_str).collect()
}

fn http(input: &Value, url: &str, project: &str, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let url = effect("url", json!(url.replace(PROJECT, project)))?;
    if url.get("error").is_some() {
        return Err(fault(text(&url, "error")));
    }
    if !matches!(text(&url, "protocol"), "http:" | "https:") {
        return Err(fault("Hook URL must use HTTP or HTTPS"));
    }
    let allowed = field(input, "allowedEnvVars");
    let allowed = if allowed.is_null() {
        Vec::new()
    } else {
        strings(allowed).ok_or_else(|| fault("allowedEnvVars must be an array of strings"))?
    };
    let headers = if let Some(headers) = input.get("headers") {
        if !headers.is_object() {
            return Err(fault("headers must be an object"));
        }
        if headers
            .as_object()
            .into_iter()
            .flat_map(Map::values)
            .any(|value| !value.is_string())
        {
            return Err(fault("Header values must be strings"));
        }
        let header = effect("headers", headers.clone())?;
        if header.get("error").is_some() {
            return Err(fault(text(&header, "error")));
        }
        field(&header, "headers").clone()
    } else {
        json!({})
    };
    let allow: BTreeSet<_> = allowed.into_iter().collect();
    Ok(json!({ "url": field(&url, "href"), "headers": headers, "allowedEnvVars": allow }))
}

fn registration(input: &Value, matcher: &Value, context: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    if !input.is_object() {
        return Err(fault("Hook handler must be an object"));
    }
    let common = common(input, matcher)?;
    let transport = match text(input, "type") {
        "command" if !trim(text(input, "command")).is_empty() => command(input, text(input, "command"), context)?,
        "http" if field(input, "url").is_string() => {
            http(input, text(input, "url"), text(context, "projectDir"), effect)?
        }
        _ => return Err(fault("Expected a command hook with command or an HTTP hook with url")),
    };
    let identity = json!([
        field(matcher, "identity"),
        field(&common, "timeoutMs"),
        field(&common, "async"),
        field(&common, "onFailure"),
        transport
    ])
    .to_string();
    Ok(json!({ "common": common, "transport": transport, "identity": identity }))
}

fn group(
    values: &Value,
    context: &Value,
    effect: &mut PolicyEffect<'_>,
    (file, event): (&Value, &str),
) -> Result<Vec<Value>, Value> {
    let Some(groups) = values.as_array() else {
        diagnostic(effect, file, Some(event), "Expected an array of matcher groups")?;
        return Ok(Vec::new());
    };
    let mut rows = Vec::new();
    for group in groups {
        let Some(hooks) = field(group, "hooks").as_array() else {
            diagnostic(effect, file, Some(event), "Expected a matcher group with a hooks array")?;
            continue;
        };
        let matcher = match matcher(group.get("matcher"), effect) {
            Ok(matcher) => matcher,
            Err(error) => {
                diagnostic(effect, file, Some(event), message(&error))?;
                continue;
            }
        };
        for hook in hooks {
            match registration(hook, &matcher, context, effect) {
                Ok(value) => rows.push(value),
                Err(error) => diagnostic(effect, file, Some(event), message(&error))?,
            }
        }
    }
    Ok(rows)
}

pub(super) fn plan(input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut seen = HashSet::new();
    let files = settings(input, effect)?;
    let mut rows = Vec::new();
    if files.iter().any(|(_, file)| field(file, "disableAllHooks") == true) {
        return Ok(json!(rows));
    }
    let events = field(input, "events").as_array();
    for (file, settings) in files {
        let Some(hooks) = settings.get("hooks") else { continue };
        let Some(hooks) = hooks.as_object() else {
            diagnostic(effect, &file, None, "hooks must be an object")?;
            continue;
        };
        let mut known = Vec::new();
        for (name, groups) in hooks {
            if events.is_some_and(|events| events.contains(&json!(name))) {
                known.push((name, groups));
            } else {
                diagnostic(effect, &file, Some(name), "Unknown hook event")?;
            }
        }
        for (name, groups) in known {
            let fresh = group(groups, input, effect, (&file, name))?
                .into_iter()
                .filter(|row| seen.insert((name.clone(), text(row, "identity").to_owned())));
            rows.extend(fresh.map(|row| {
                json!({ "event": name, "file": file, "common": field(&row, "common"),
                "transport": field(&row, "transport") })
            }));
        }
    }
    Ok(json!(rows))
}
