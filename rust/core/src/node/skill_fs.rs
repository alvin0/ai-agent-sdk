mod discover;
mod effects;
pub mod file;
mod metadata;
mod resources;

use super::{field, put};
use crate::io::{
    Value,
    bridge::{PolicyResult, policy_fault},
};
use serde_json::{Map, json};

fn space(c: char) -> bool {
    u16::try_from(u32::from(c)).is_ok_and(crate::js_text::is_js_whitespace)
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    field(value, key).as_str().unwrap_or_default()
}

fn normalize(value: &str) -> String {
    value.strip_prefix('\u{feff}').unwrap_or(value).replace("\r\n", "\n")
}

fn unquote(value: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = value.strip_prefix(quote).and_then(|value| value.strip_suffix(quote)) {
            return inner;
        }
    }
    value
}

fn delimiter(input: &str) -> Option<&str> {
    let body = input.strip_prefix("---\n")?;
    let (index, _) = body.match_indices("\n---").find(|(index, _)| {
        body.get(*index + 4..)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with('\n'))
    })?;
    let end = index + 8;
    input.get(..end + usize::from(input.get(end..).is_some_and(|tail| tail.starts_with('\n'))))
}

fn front(value: &str, path: &str) -> PolicyResult {
    let parse = || {
        let body = value.strip_prefix("---\n")?;
        let (header, rest) = body.split_once("\n---")?;
        Some((header, rest.trim_matches(space)))
    };
    let Some((header, body)) = parse() else {
        return Err(policy_fault(
            "Error",
            format!("skill '{path}' must start with YAML front matter"),
        ));
    };
    let mut fields = Map::new();
    let mut section = "";
    for line in header.split('\n') {
        if line.trim_start_matches(space).starts_with('#') {
            continue;
        }
        let Some((key, raw)) = line.split_once(':') else {
            continue;
        };
        let (key, raw) = (key.trim_matches(space), raw.trim_matches(space));
        let indented = line.chars().next().is_some_and(space);
        if !indented && raw.is_empty() {
            section = key;
            continue;
        }
        let key = if indented && !section.is_empty() {
            format!("{section}.{key}")
        } else {
            key.to_owned()
        };
        fields.insert(key, json!(unquote(raw)));
    }
    Ok(json!({ "metadata": fields, "body": body }))
}

const DEFAULT_PROVIDER: &str = "filesystem";
const MAX_DEPTH: usize = 16;
const MAX_NODES: usize = 4_096;
const KEY: &str = "allow_implicit_invocation";

fn children(value: &Value) -> impl Iterator<Item = &Value> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .chain(value.as_object().into_iter().flat_map(Map::values))
}

fn inspect(value: &Value, path: &str) -> Result<bool, Value> {
    let mut stack = vec![(value, 0)];
    let mut count = 0;
    let mut found = false;
    while let Some((item, depth)) = stack.pop() {
        count += 1;
        if count > MAX_NODES {
            return Err(policy_fault(
                "RangeError",
                format!("skill metadata '{path}' exceeds {MAX_NODES} YAML nodes"),
            ));
        }
        if depth > MAX_DEPTH {
            return Err(policy_fault(
                "RangeError",
                format!("skill metadata '{path}' exceeds YAML depth {MAX_DEPTH}"),
            ));
        }
        found |= item.get(KEY).is_some();
        let mut next: Vec<_> = children(item).collect();
        stack.extend(next.drain(..).rev().map(|child| (child, depth + 1)));
    }
    Ok(found)
}

fn implicit(value: &Value, path: &str) -> PolicyResult {
    let found = inspect(value, path)?;
    let error = |message| policy_fault("TypeError", format!("skill metadata '{path}' {message}"));
    if value.is_null() {
        return Ok(Value::Null);
    }
    if !value.is_object() {
        return Err(error("must be a YAML mapping"));
    }
    let Some(policy) = value.get("policy") else {
        return if found {
            Err(error("must place allow_implicit_invocation under policy"))
        } else {
            Ok(Value::Null)
        };
    };
    if !policy.is_object() {
        return Err(error("policy must be a YAML mapping"));
    }
    let Some(allow) = policy.get(KEY) else {
        return if found {
            Err(error("has an invalid allow_implicit_invocation policy"))
        } else {
            Ok(Value::Null)
        };
    };
    if !allow.is_boolean() {
        return Err(error("policy.allow_implicit_invocation must be true or false"));
    }
    Ok(allow.clone())
}

fn boolean(fields: &Value, key: &str, fallback: bool) -> Result<bool, Value> {
    let Some(value) = fields.get(key) else {
        return Ok(fallback);
    };
    match value.as_str() {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        _ => Err(policy_fault(
            "TypeError",
            format!("skill front matter '{key}' must be true or false"),
        )),
    }
}

fn shape(input: &Value) -> PolicyResult {
    let fields = field(input, "fields");
    let id = text(fields, "name");
    let mut result = json!({
        "id": id,
        "name": fields.get("display-name").and_then(Value::as_str).unwrap_or(id),
        "description": text(fields, "description"),
        "invocation": {
            "modelInvocable": !boolean(fields, "disable-model-invocation", false)? && field(input, "implicit") != false,
            "userInvocable": boolean(fields, "user-invocable", true)?,
        },
    });
    if let Some(value) = fields.get("metadata.when_to_use") {
        put(&mut result, "whenToUse", value.clone());
    }
    Ok(result)
}

fn config(input: &Value) -> PolicyResult {
    let mut config = json!({ "id": field(input, "id").as_str().unwrap_or(DEFAULT_PROVIDER) });
    for (key, fallback, max) in [("maxCandidates", 1024, 10_000), ("maxRootEntries", 4096, 100_000)] {
        let value = field(input, key);
        if value.is_null() {
            put(&mut config, key, json!(fallback));
        } else if value.as_u64().is_some_and(|n| (1..=max).contains(&n)) {
            put(&mut config, key, value.clone());
        } else {
            return Err(policy_fault(
                "RangeError",
                format!("{key} must be an integer between 1 and {max}"),
            ));
        }
    }
    Ok(config)
}

fn locator(input: &Value) -> Result<&Value, Value> {
    let value = field(input, "locator");
    if field(value, "skillFile").is_string() && field(value, "directory").is_string() {
        return Ok(value);
    }
    let id = text(input, "id");
    Err(policy_fault(
        "TypeError",
        format!("filesystem skill '{id}' has an invalid locator"),
    ))
}

pub async fn run(
    host: &impl crate::io::Host,
    operation: &str,
    input: &Value,
    signal: &crate::io::AbortSignal,
) -> PolicyResult {
    let fs = effects::Fs { host, signal };
    match operation {
        "list" => discover::list(&fs, input).await,
        "load" => metadata::load(&fs, input).await,
        "resource" => resources::read(&fs, input).await,
        _ => Err(policy_fault(
            "Error",
            format!("Unknown filesystem skill task: {operation}"),
        )),
    }
}

pub fn policy(operation: &str, input: &Value) -> PolicyResult {
    let value = text(input, "text");
    let path = text(input, "path");
    match operation {
        "config" => config(input),
        "normalize" => Ok(json!(normalize(value))),
        "frontPrefix" => Ok(json!(delimiter(&normalize(value)))),
        "frontMatter" => front(value, path),
        "implicit" => implicit(field(input, "value"), path),
        "shape" => shape(input),
        _ => Err(policy_fault(
            "Error",
            format!("Unknown filesystem skill policy: {operation}"),
        )),
    }
}

pub fn catalog_revision(serialized: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(serialized.as_bytes()))
}
