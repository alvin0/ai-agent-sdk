use crate::io::{
    AbortController, AbortSignal, Host, Value,
    bridge::{PolicyEffect, PolicyResult, callback_error, policy_fault},
};
use crate::node::field;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use sha2::{Digest, Sha256};

const LIMIT: usize = 1_048_576;
const LOCK_TIMEOUT: u64 = 30_000;

fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    field(input, key).as_str().unwrap_or_default()
}

fn trim(value: &str) -> &str {
    value.trim_matches(|c: char| u16::try_from(u32::from(c)).is_ok_and(crate::js_text::is_js_whitespace))
}

fn fault(code: &str, message: impl Into<String>) -> Value {
    json!({ "name": "AgentSdkError", "code": code, "message": message.into() })
}

fn invalid(message: impl Into<String>) -> Value {
    fault("INVALID_CREDENTIAL", message)
}

fn provider(input: &Value) -> &'static str {
    match text(input, "provider") {
        "codex" => "Codex",
        "copilot" => "Copilot",
        _ => "Antigravity",
    }
}

fn auth_path(input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let explicit = field(input, "explicit").as_str();
    let environment = if explicit.is_some_and(usable_path) {
        Value::Null
    } else {
        effect("env", Value::Null)?
    };
    let selected = select_path(
        explicit,
        environment.as_str(),
        text(input, "defaultPath"),
        provider(input),
    )?;
    effect("resolve", json!(selected))
}

fn usable_path(path: &str) -> bool {
    !trim(path).is_empty()
}

pub(crate) fn select_path<'a>(
    explicit: Option<&'a str>,
    environment: Option<&'a str>,
    fallback: &'a str,
    provider: &str,
) -> Result<&'a str, Value> {
    let path = explicit
        .filter(|path| usable_path(path))
        .or_else(|| environment.filter(|path| usable_path(path)))
        .unwrap_or(fallback);
    let selected = if provider == "Antigravity" { trim(path) } else { path };
    if selected.contains('\0') {
        return Err(policy_fault(
            "TypeError",
            format!("{provider} credential path must not contain NUL"),
        ));
    }
    Ok(selected)
}

fn account(input: &Value) -> PolicyResult {
    match input.get("name") {
        None => {
            return Err(policy_fault(
                "TypeError",
                "Cannot read properties of undefined (reading 'includes')",
            ));
        }
        Some(Value::Null) => {
            return Err(policy_fault(
                "TypeError",
                "Cannot read properties of null (reading 'includes')",
            ));
        }
        Some(Value::Number(_) | Value::Bool(_)) => {
            return Err(policy_fault("TypeError", "name.includes is not a function"));
        }
        _ => {}
    }
    let path = account_path(text(input, "provider"), text(input, "name"), field(input, "name"))?;
    Ok(json!(path))
}

pub(crate) fn account_path(provider: &str, name: &str, original: &Value) -> Result<String, Value> {
    let valid = (1..=64).contains(&name.len())
        && !name.contains("..")
        && name.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    if !valid {
        return Err(policy_fault(
            "TypeError",
            format!(
                "account name {} must be 1-64 letters, digits, '.', '_' or '-'",
                crate::js_json_utf16::escape_embedded_json(original.to_string())
            ),
        ));
    }
    Ok(format!(".providers/.{provider}/accounts/{name}.json"))
}

pub fn policy(operation: &str, input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    match operation {
        "account" => account(input),
        "path" => auth_path(input, effect),
        "envName" => {
            if input.get("name") == Some(&Value::Null) {
                return Err(policy_fault(
                    "TypeError",
                    "Cannot read properties of null (reading 'trim')",
                ));
            }
            environment_id(text(input, "name"))
                .map(Value::String)
                .map_err(|e| policy_fault("TypeError", e))
        }
        "envValue" => {
            let value = effect("env", field(input, "name").clone())?;
            Ok(
                match environment_value(text(input, "name"), value.as_str().map(String::from)) {
                    Ok(value) => json!({"value":value}),
                    Err(message) => json!({"message":message}),
                },
            )
        }
        "revisionInput" => {
            if let Err(error) = validate_revision(input) {
                return Ok(error);
            }
            Ok(Value::Null)
        }
        _ => Err(policy_fault("Error", format!("Unknown auth policy: {operation}"))),
    }
}

async fn call(host: &impl Host, name: &str, value: Value, signal: &AbortSignal) -> PolicyResult {
    host.call(name, value, signal).await.map_err(callback_error)
}

fn hash(bytes: &[u8]) -> Value {
    json!(format!("{:x}", Sha256::digest(bytes)))
}

async fn raw(host: &impl Host, location: &Value, signal: &AbortSignal) -> Result<Option<Vec<u8>>, Value> {
    let read = call(
        host,
        "node.auth.read",
        json!({ "location": location, "limit": LIMIT }),
        signal,
    )
    .await?;
    if read.is_null() {
        return Ok(None);
    }
    if let Some(invalid_file) = field(&read, "invalid").as_str() {
        return Err(invalid(invalid_file));
    }
    STANDARD
        .decode(field(&read, "data").as_str().unwrap_or_default())
        .map(Some)
        .map_err(|e| invalid(e.to_string()))
}

fn parse(bytes: &[u8], name: &str) -> PolicyResult {
    let text = String::from_utf8_lossy(bytes);
    let value = serde_json::from_str(&crate::js_json_utf16::encode(&text)).map_err(|_| parse_error(name))?;
    if name == "Antigravity" {
        crate::provider_antigravity::validate_file(&value).map_err(|_| parse_error(name))?;
    }
    Ok(value)
}

fn parse_error(name: &str) -> Value {
    if name == "Antigravity" {
        fault(
            "ANTIGRAVITY_AUTH_INVALID",
            "Antigravity credential file is invalid; sign in again",
        )
    } else {
        invalid(format!(
            "{name} credential file is not valid JSON; delete it and log in again"
        ))
    }
}

fn revision(bytes: &[u8], name: &str) -> Value {
    if name == "Antigravity" {
        hash(bytes)
    } else {
        hash(String::from_utf8_lossy(bytes).as_bytes())
    }
}

fn validate_revision(input: &Value) -> Result<(), Value> {
    let expected = input.get("expected");
    if expected == Some(&Value::Null)
        || expected
            .and_then(Value::as_str)
            .is_some_and(|v| !v.is_empty() && v.encode_utf16().count() <= 256)
    {
        return Ok(());
    }
    let name = provider(input);
    Err(if name == "Antigravity" {
        policy_fault("TypeError", "Invalid expected revision")
    } else {
        invalid(format!("{name} expected credential revision is invalid"))
    })
}

async fn lock(host: &impl Host, location: &Value, windows: bool, signal: &AbortSignal) -> PolicyResult {
    call(host, "node.auth.wait_writer", location.clone(), signal).await?;
    let mut pending = 0;
    call(host, "node.auth.prepare", location.clone(), signal).await?;
    loop {
        match call(host, "node.auth.lock", location.clone(), signal).await {
            Ok(value) => return Ok(value),
            Err(error) if field(&error, "code") == "EEXIST" => {}
            Err(error) if field(&error, "code") == "EPERM" && windows && pending < 3 => pending += 1,
            Err(error) => return Err(error),
        }
        let symlink = call(host, "node.auth.lock_symlink", location.clone(), signal).await?;
        if symlink == true {
            return Err(invalid("Codex credential path must not be a symbolic link"));
        }
        host.sleep(10, signal).await.map_err(callback_error)?;
    }
}

async fn with_lock(
    host: &impl Host,
    input: &Value,
    signal: &AbortSignal,
    transaction: impl AsyncFnOnce() -> PolicyResult,
) -> PolicyResult {
    use futures_util::future::{Either, select};
    use std::pin::pin;

    let waiting = lock(host, field(input, "location"), field(input, "windows") == true, signal);
    let timer = host.sleep(LOCK_TIMEOUT, signal);
    let lease = match select(pin!(waiting), pin!(timer)).await {
        Either::Left((lease, _)) => lease?,
        Either::Right((result, _)) => {
            result.map_err(callback_error)?;
            return Err(fault(
                "CODEX_CREDENTIAL_LOCK_TIMEOUT",
                "Codex credential writer lock did not become available",
            ));
        }
    };
    let result = transaction().await;
    let cleanup = AbortController::new();
    let _ = call(host, "node.auth.unlock", lease, &cleanup.signal()).await;
    result
}

async fn write(host: &impl Host, operation: &str, input: &Value, signal: &AbortSignal) -> PolicyResult {
    let name = provider(input);
    let expected = field(input, "expected");
    let location = field(input, "location");
    if operation == "commit" {
        validate_revision(input)?;
    }
    let payload = if let Some(encoded) = field(input, "encoded").as_str() {
        format!("{encoded}\n")
    } else if let Some(value) = input.get("value") {
        format!(
            "{}\n",
            serde_json::to_string_pretty(value).map_err(|e| invalid(e.to_string()))?
        )
    } else {
        return Err(invalid(format!("{name} credential value could not be serialized")));
    };
    if payload.len() > LIMIT {
        return Err(invalid("Codex credential file exceeds the 1 MiB limit"));
    }
    with_lock(host, input, signal, async || {
        if operation == "commit" {
            let bytes = raw(host, location, signal).await?;
            if let Some(bytes) = bytes.as_deref().filter(|_| name != "Antigravity") {
                parse(bytes, name)?;
            }
            let revision = bytes.as_deref().map_or(Value::Null, |bytes| revision(bytes, name));
            if &revision != expected {
                return Err(fault(
                    &format!("{}_CREDENTIAL_REVISION_CONFLICT", name.to_ascii_uppercase()),
                    format!("{name} credential revision changed before commit"),
                ));
            }
        }
        call(
            host,
            "node.auth.replace",
            json!({ "location": location, "payload": payload }),
            signal,
        )
        .await?;
        Ok(json!({ "revision": hash(payload.as_bytes()) }))
    })
    .await
}

pub async fn run(host: &impl Host, operation: &str, input: &Value, signal: &AbortSignal) -> PolicyResult {
    if let Some(reason) = signal.reason() {
        return Err(reason);
    }
    let name = provider(input);
    match operation {
        "lock" => {
            with_lock(host, input, signal, async || {
                let cleanup = AbortController::new().signal();
                call(host, "node.auth.write_task", Value::Null, &cleanup).await
            })
            .await
        }
        "write" | "commit" => write(host, operation, input, signal).await,
        "read" | "revision" => {
            let Some(raw) = raw(host, field(input, "location"), signal).await? else {
                return Ok(Value::Null);
            };
            let revision = revision(&raw, name);
            if operation == "revision" {
                return Ok(revision);
            }
            Ok(json!({ "value": parse(&raw, name)?, "revision": revision }))
        }
        _ => Err(policy_fault("Error", format!("Unknown auth task: {operation}"))),
    }
}

/// Validate a source name while preserving the exact variable name in its id.
pub fn environment_id(name: &str) -> Result<String, &'static str> {
    if trim(name).is_empty() {
        return Err("credential environment variable must not be empty");
    }
    Ok(format!("env:{name}"))
}

/// The environment source returns the raw value. API key validation is a separate operation.
pub fn environment_value(name: &str, value: Option<String>) -> Result<String, String> {
    value
        .filter(|raw| !raw.is_empty())
        .ok_or_else(|| format!("no credential available; set {name}"))
}
