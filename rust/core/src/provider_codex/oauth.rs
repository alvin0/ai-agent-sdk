use super::{ORIGINATOR, http, refresh};
use crate::{
    io::{AbortSignal, Host},
    provider_http::policy::{Fault, Host as PolicyHost, string},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

pub(super) const DEVICE_WAIT_MS: u32 = 15 * 60 * 1_000;
const DEFAULT_INTERVAL: f64 = 5.0;

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut PolicyHost<'_>) -> Result<Value, Fault> {
    match operation {
        "deviceStatus" => status(input, "device-code request"),
        "exchangeStatus" => status(input, "token exchange"),
        "deviceCode" => device_code(input),
        "browserCallback" => browser_callback(input),
        "exchangeForm" => Ok(exchange_form(input)),
        "storeString" => store_string(input),
        "storeKind" => {
            let marker = host.call("marker", Value::Null)?;
            if marker.get(0).is_none() {
                return Ok(json!("legacy"));
            }
            if marker.get(0) != Some(&json!("credential-store"))
                || host.call("apiVersion", Value::Null)? != host.call("expected", Value::Null)?
            {
                return Err(Fault::type_error("unsupported credential-store marker"));
            }
            Ok(json!("versioned"))
        }
        "authFile" => auth_file(input, host),
        "versionedRefresh" => {
            if input.get(0) == Some(&json!("legacy")) && input.get(1) == Some(&Value::Bool(true)) {
                return Err(Fault::coded(
                    "CodexRefreshError",
                    "CODEX_REAUTH_REQUIRED",
                    "Sign in again or supply a revisioned store for automatic refresh",
                ));
            }
            Ok(Value::Null)
        }
        _ => Err(Fault::type_error("Unknown Codex OAuth operation")),
    }
}

fn store_string(input: &Value) -> Result<Value, Fault> {
    let max = input.get(1).and_then(Value::as_u64).unwrap_or_default();
    if input
        .get(0)
        .and_then(Value::as_u64)
        .is_some_and(|length| length > 0 && length <= max)
    {
        return Ok(Value::Null);
    }
    Err(Fault::type_error(format!(
        "{} must be a bounded non-empty string",
        string(input.get(2))
    )))
}

fn status(input: &Value, operation: &str) -> Result<Value, Fault> {
    let code = input.get(0).and_then(Value::as_u64).unwrap_or_default();
    if (200..300).contains(&code) {
        return Ok(Value::Null);
    }
    if operation == "device-code request" && code == 404 {
        let issuer = string(input.get(1));
        return Err(Fault::sdk(
            "CODEX_AUTH_UNAVAILABLE",
            format!("device-code login is not available at {issuer}; check the issuer URL"),
        ));
    }
    Err(Fault::sdk(
        "CODEX_AUTH_FAILED",
        format!("{operation} failed (HTTP {code})"),
    ))
}

fn device_code(input: &Value) -> Result<Value, Fault> {
    let issuer = string(input.get(0));
    let raw = input.pointer("/1/interval");
    let interval = raw
        .and_then(|value| {
            if let Some(text) = value.as_str() {
                let text = crate::provider_http::policy::js_trim(text);
                let digits = text.trim_start_matches(['+', '-']);
                let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
                return text
                    .get(..text.len().saturating_sub(digits.len() - end))?
                    .parse::<f64>()
                    .ok();
            }
            value.as_f64()
        })
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(DEFAULT_INTERVAL);
    let read = |field: &str| {
        let value = input.get(1).and_then(|body| body.get(field));
        super::oauth_string(&json!([value, field, "the device-code endpoint"]))
    };
    Ok(
        json!({ "verificationUrl": format!("{issuer}/codex/device"), "userCode": read("user_code")?,
        "deviceAuthId": read("device_auth_id")?, "intervalSeconds": interval }),
    )
}

fn exchange_form(input: &Value) -> Value {
    let issuer = string(input.get(0));
    let redirect = input
        .get(3)
        .and_then(Value::as_str)
        .map_or_else(|| format!("{issuer}/deviceauth/callback"), str::to_owned);
    json!([
        ["grant_type", "authorization_code"],
        ["code", string(input.get(1))],
        ["redirect_uri", &redirect],
        ["client_id", string(input.get(4))],
        ["code_verifier", string(input.get(2))],
    ])
}

fn auth_file(input: &Value, host: &mut PolicyHost<'_>) -> Result<Value, Fault> {
    let tokens = host.call("tokens", Value::Null)?;
    let account = super::auth::account(&tokens);
    let mut tokens = tokens.as_object().cloned().unwrap_or_default();
    tokens.insert("account_id".into(), account);
    Ok(
        json!({ "auth_mode": "chatgpt", "loginId": host.call("randomId", Value::Null)?,
        "OPENAI_API_KEY": null, "tokens": tokens, "last_refresh": input }),
    )
}

pub(crate) fn browser_authorization(host: &impl Host, input: &Value) -> Result<Value, Value> {
    let mut verifier = [0; 64];
    let mut state = [0; 32];
    host.random_bytes(&mut verifier).map_err(http::host_error_callback)?;
    host.random_bytes(&mut state).map_err(http::host_error_callback)?;
    let verifier = URL_SAFE_NO_PAD.encode(verifier);
    let state = URL_SAFE_NO_PAD.encode(state);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let redirect = input
        .get("redirectUri")
        .and_then(Value::as_str)
        .unwrap_or("http://localhost:1455/auth/callback");
    let mut query = json!([
        ["response_type", "code"],
        ["client_id", string(input.get("clientId"))],
        ["redirect_uri", redirect],
        ["scope", "openid profile email offline_access"],
        ["code_challenge", &challenge],
        ["code_challenge_method", "S256"],
        ["id_token_add_organizations", "true"],
        ["codex_cli_simplified_flow", "true"],
        ["state", &state],
        ["originator", ORIGINATOR],
    ]);
    if let Some(workspace) = input.get("workspaceId")
        && let Some(query) = query.as_array_mut()
    {
        query.push(json!(["allowed_workspace_id", workspace]));
    }
    Ok(json!({ "query": query, "redirectUri": redirect, "state": state, "codeVerifier": verifier }))
}

fn browser_callback(input: &Value) -> Result<Value, Fault> {
    let actual = string(input.get(0)).encode_utf16();
    let expected = string(input.get(1)).encode_utf16();
    if actual.clone().count() != expected.clone().count()
        || actual.zip(expected).fold(0, |difference, (a, b)| difference | (a ^ b)) != 0
    {
        return Err(Fault::sdk(
            "CODEX_AUTH_STATE_MISMATCH",
            "browser login callback does not match this login (state mismatch)",
        ));
    }
    if let Some(raw) = input.get(2).and_then(Value::as_str) {
        let suffix = refresh::oauth_code(Some(raw)).map_or_else(String::new, |code| format!(": {code}"));
        return Err(Fault::sdk(
            "CODEX_AUTH_FAILED",
            format!("browser login was not completed{suffix}"),
        ));
    }
    let code = string(input.get(3));
    if code.is_empty() {
        return Err(Fault::sdk(
            "CODEX_AUTH_FAILED",
            "browser login callback carried no authorization code",
        ));
    }
    Ok(json!(code))
}

pub(crate) async fn poll(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, Value> {
    let started = host.now_ms();
    let interval = input
        .get("interval")
        .and_then(Value::as_f64)
        .unwrap_or(DEFAULT_INTERVAL);
    loop {
        let elapsed = host.now_ms() - started;
        let reply = signal
            .race(host.call("poll", json!(elapsed), signal))
            .await
            .map_err(http::host_error_callback)?;
        let status = reply.get("status").and_then(Value::as_u64).unwrap_or_default();
        if (200..300).contains(&status) {
            return Ok(reply.get("grant").cloned().unwrap_or_default());
        }
        if !matches!(status, 403 | 404) {
            return Err(sdk_error(
                "CODEX_AUTH_FAILED",
                format!("device-code polling failed (HTTP {status})"),
            ));
        }
        let remaining = f64::from(DEVICE_WAIT_MS) - (host.now_ms() - started);
        if remaining <= 0.0 {
            return Err(sdk_error(
                "CODEX_AUTH_TIMEOUT",
                "device-code login timed out after 15 minutes without approval",
            ));
        }
        let delay = (interval * 1_000.0).min(remaining).max(0.0);
        let delay = delay.floor().to_string().parse::<u64>().unwrap_or_default();
        if let Err(error) = signal.race(host.sleep(delay, signal)).await {
            return Err(if signal.is_aborted() {
                sdk_error("ABORTED", "device-code login cancelled")
            } else {
                http::host_error_callback(error)
            });
        }
    }
}

fn sdk_error(code: &str, message: impl Into<String>) -> Value {
    json!({ "endpointProviderError": true, "type": "AgentSdkError", "code": code, "message": message.into() })
}
