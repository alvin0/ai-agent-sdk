use super::ORIGINATOR;
use crate::provider_http::policy::{Fault, Host, string};
use base64::{Engine as _, alphabet, engine::GeneralPurpose, engine::general_purpose::GeneralPurposeConfig};
use serde_json::{Map, Value, json};

pub const REFRESH_WINDOW_MS: u32 = 5 * 60 * 1_000;
pub const MAX_REFRESH_AGE_MS: u32 = 8 * 24 * 60 * 60 * 1_000;

const JWT_ENCODING: GeneralPurpose = GeneralPurpose::new(
    &alphabet::URL_SAFE,
    GeneralPurposeConfig::new()
        .with_decode_allow_trailing_bits(true)
        .with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent),
);

fn claims(jwt: &str) -> Option<Value> {
    let mut parts = jwt.split('.');
    parts.next()?;
    let payload = parts.next()?;
    parts.next()?;
    if parts.next().is_some() || payload.is_empty() {
        return None;
    }
    let cleaned: String = payload
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n' | '\x0c' | ' '))
        .collect();
    let cleaned = cleaned.replace('+', "-").replace('/', "_");
    let bytes = JWT_ENCODING.decode(cleaned).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    crate::service_reply::Reply::Claims
        .read(text.strip_prefix('\u{feff}').unwrap_or(&text))
        .ok()
}

fn namespace(value: &Value) -> &Value {
    value.get("https://api.openai.com/auth").unwrap_or(&Value::Null)
}

pub(super) fn jwt(input: &Value) -> Result<Value, Fault> {
    let Some(value) = input.as_str().and_then(claims) else {
        return Ok(Value::Null);
    };
    if value.is_null() {
        return Err(Fault::type_error(
            "Cannot read properties of null (reading 'https://api.openai.com/auth')",
        ));
    }
    let auth = namespace(&value);
    let mut result = Map::new();
    for (key, value) in [
        ("exp", value.get("exp").filter(|v| v.is_number())),
        ("email", value.get("email").filter(|v| v.is_string())),
        ("accountId", auth.get("chatgpt_account_id").filter(|v| v.is_string())),
        ("planType", auth.get("chatgpt_plan_type").filter(|v| v.is_string())),
    ] {
        if let Some(value) = value {
            result.insert(key.into(), value.clone());
        }
    }
    result.insert(
        "isFedramp".into(),
        json!(auth.get("chatgpt_account_is_fedramp") == Some(&Value::Bool(true))),
    );
    Ok(Value::Object(result))
}

pub(super) fn account(tokens: &Value) -> Value {
    if let Some(value) = tokens
        .get("account_id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    {
        return json!(value);
    }
    claims(string(tokens.get("id_token")))
        .and_then(|value| {
            namespace(&value)
                .get("chatgpt_account_id")
                .filter(|v| v.is_string())
                .cloned()
        })
        .unwrap_or_default()
}

pub(super) fn refresh_due(now: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let now = now.as_f64().unwrap_or(f64::NAN);
    let access = host.call("accessToken", Value::Null)?;
    if let Some(due) = expiring(access.as_str(), now) {
        return Ok(json!(due));
    }
    let last = host.call("lastRefresh", Value::Null)?;
    Ok(json!(stale(last.as_f64(), now)))
}

pub(super) fn expiring(access: Option<&str>, now: f64) -> Option<bool> {
    let exp = access.and_then(claims)?.get("exp")?.as_f64()?;
    Some(exp * 1_000.0 <= now + f64::from(REFRESH_WINDOW_MS))
}

pub(super) fn stale(at: Option<f64>, now: f64) -> bool {
    at.is_some_and(|at| at < now - f64::from(MAX_REFRESH_AGE_MS))
}

pub(super) fn require_tokens(location: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let token = host.call("accessToken", Value::Null)?;
    require_access(string(Some(location)), token.as_str())?;
    Ok(Value::Null)
}

pub(super) fn require_access(location: &str, token: Option<&str>) -> Result<(), Fault> {
    if token.is_none_or(str::is_empty) {
        return Err(Fault::sdk(
            "MISSING_CREDENTIAL",
            format!("no Codex credentials at {location}; run `npm run provider:codex:login-device` to sign in"),
        ));
    }
    Ok(())
}

pub(super) fn read_account(host: &mut Host<'_>) -> Result<Value, Fault> {
    let stored = host.call("field", json!("account_id"))?;
    if stored.as_str().is_some_and(|value| !value.is_empty()) {
        return Ok(stored);
    }
    let claims = jwt(&host.call("field", json!("id_token"))?)?;
    Ok(claims.get("accountId").cloned().unwrap_or_default())
}

pub(super) fn read_fedramp(token: &Value) -> Result<Value, Fault> {
    Ok(json!(jwt(token)?.get("isFedramp") == Some(&Value::Bool(true))))
}

pub(super) fn headers(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let account = read_account(host)?;
    let token = host.call("field", json!("access_token"))?;
    let originator = host.call("originator", Value::Null)?;
    let fedramp = read_fedramp(&host.call("field", json!("id_token"))?)? == true;
    Ok(generation_headers(input, (token, originator), account, fedramp))
}

pub(super) fn generation_headers(
    input: &Value,
    (token, originator): (Value, Value),
    account: Value,
    fedramp: bool,
) -> Value {
    let mut result = Map::new();
    result.insert(
        "authorization".into(),
        json!(format!("Bearer {}", string(Some(&token)))),
    );
    result.insert("originator".into(), json!(originator.as_str().unwrap_or(ORIGINATOR)));
    if !account.is_null() {
        result.insert("chatgpt-account-id".into(), account);
    }
    if fedramp {
        result.insert("x-openai-fedramp".into(), json!("true"));
    }
    if !input.is_null() {
        result.insert("session-id".into(), input.clone());
    }
    Value::Object(result)
}

pub(super) fn standalone_headers(image: bool, host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut result = headers(&Value::Null, host)?;
    if let Some(headers) = result.as_object_mut() {
        headers.insert("accept".into(), json!("application/json"));
        if image {
            for (key, value) in [
                ("version", json!("1.0.0")),
                ("content-type", json!("application/json")),
                ("x-codex-image-turn-id", host.call("randomId", Value::Null)?),
            ] {
                headers.insert(key.into(), value);
            }
        }
    }
    Ok(result)
}
