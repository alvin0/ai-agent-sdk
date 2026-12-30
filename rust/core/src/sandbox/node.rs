pub mod aliases;
pub mod bwrap;
pub mod confined_open;
pub mod doctor;
mod facade_defaults;
pub(crate) use facade_defaults::WINDOWS_UNAVAILABLE_REASON;
pub mod local;
pub(super) mod process;
pub mod profile;
pub mod runner;
mod runner_facts;
pub mod seatbelt;

use regex::Regex;
use serde_json::{Value, json};
use std::sync::OnceLock;

pub(crate) use facade_defaults::{BASELINE, ENV_MARKER, MODE_ENV_MARKER};

fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    const TERMS: &[&str] = &[
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "CREDENTIAL",
        "CREDENTIALS",
        "PRIVATE_KEY",
        "API_KEY",
        "ACCESS_KEY",
        "SESSION",
        "COOKIE",
        "AUTH",
    ];
    TERMS.iter().any(|term| {
        name.match_indices(term).any(|(offset, found)| {
            let end = offset + found.len();
            (offset == 0 || name.as_bytes().get(offset - 1) == Some(&b'_'))
                && (end == name.len() || name.as_bytes().get(end) == Some(&b'_'))
        })
    })
}

pub(super) fn bwrap_version(value: &str) -> bool {
    static VERSION: OnceLock<Option<Regex>> = OnceLock::new();
    let value: String = value
        .chars()
        .map(|character| {
            if u16::try_from(u32::from(character)).is_ok_and(crate::js_text::is_js_whitespace) {
                ' '
            } else {
                character.to_ascii_lowercase()
            }
        })
        .collect();
    VERSION
        .get_or_init(|| Regex::new(r"(?:bubblewrap|bwrap) +([0-9]+)\.([0-9]+)\.([0-9]+)").ok())
        .as_ref()
        .and_then(|pattern| pattern.captures(&value))
        .is_some_and(|parts| {
            let version: Vec<_> = parts
                .iter()
                .skip(1)
                .flatten()
                .map(|part| part.as_str().parse::<u64>().unwrap_or(u64::MAX))
                .collect();
            version.as_slice() >= runner::MINIMUM_SAFE_VERSION.as_slice()
        })
}

pub(super) fn keep(name: &str, inherit: bool, allowed: bool) -> bool {
    !secret_name(name) && (inherit || BASELINE.contains(&name) || allowed)
}

fn environment(args: &[Value]) -> Value {
    let names = args.first().and_then(Value::as_array).into_iter().flatten();
    let allow = args.get(1).and_then(Value::as_array);
    let inherit = args.get(2).and_then(Value::as_bool).unwrap_or(false);
    let keep: Vec<_> = names
        .enumerate()
        .filter_map(|(index, key)| {
            let name = key.as_str()?;
            keep(name, inherit, allow.is_some_and(|allow| allow.contains(key))).then_some(index)
        })
        .collect();
    json!(keep)
}

/// Synchronous policy for the Node sandbox adapter, independent of host capabilities.
pub fn call(operation: &str, args: &[Value]) -> Result<Value, String> {
    let arg = |index| args.get(index).unwrap_or(&Value::Null);
    Ok(match operation {
        "node.env" => json!({ ENV_MARKER: arg(0), MODE_ENV_MARKER: arg(1) }),
        "node.inside" => json!(arg(0).as_str().is_some_and(|value| !value.is_empty())),
        "node.secret" => json!(secret_name(arg(0).as_str().unwrap_or_default())),
        "node.filterEnv" => environment(args),
        "node.bwrapVersion" => json!(bwrap_version(arg(0).as_str().unwrap_or_default())),
        _ => return process::call(operation, args),
    })
}
