use super::auth;
use crate::provider_http::policy::{Fault, Host, js_trim, string};
use serde_json::{Map, Value, json};

const PERMANENT: &[&str] = &[
    "refresh_token_expired",
    "refresh_token_reused",
    "refresh_token_invalidated",
    "invalid_grant",
];

pub(super) fn oauth_code(code: Option<&str>) -> Option<String> {
    let code = code.filter(|code| code.len() <= 128)?.to_ascii_lowercase();
    const STANDARD: &[&str] = &[
        "access_denied",
        "invalid_request",
        "invalid_client",
        "unauthorized_client",
        "unsupported_grant_type",
        "invalid_scope",
        "unsupported_response_type",
        "server_error",
        "temporarily_unavailable",
    ];
    (PERMANENT.contains(&code.as_str()) || STANDARD.contains(&code.as_str())).then_some(code)
}

pub(super) fn oauth_error(raw: &Value) -> Option<String> {
    let parsed: Value = serde_json::from_str(raw.as_str()?).ok()?;
    let code = parsed
        .get("error")
        .and_then(|error| error.as_str().or_else(|| error.get("code").and_then(Value::as_str)))
        .or_else(|| parsed.get("code").and_then(Value::as_str));
    oauth_code(code)
}

pub(super) fn failure(input: &Value) -> Result<Value, Fault> {
    let status = input.get(0).and_then(Value::as_u64).unwrap_or_default();
    let code = input.get(1).and_then(oauth_error);
    let permanent = status == 401 || code.as_deref().is_some_and(|code| PERMANENT.contains(&code));
    let message = if permanent {
        format!(
            "Codex credentials are no longer valid ({}); run `npm run provider:codex:login-device` to sign in again",
            code.unwrap_or_else(|| format!("HTTP {status}"))
        )
    } else {
        format!("token refresh failed (HTTP {status})")
    };
    Err(fault(permanent, message))
}

pub(super) fn tokens(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let Some(parsed) = input.as_object() else {
        return Err(fault(false, "token refresh returned an invalid payload"));
    };
    let mut next = Map::new();
    for field in ["id_token", "access_token", "refresh_token"] {
        let value = if let Some(value) = parsed.get(field) {
            if value.as_str().is_none_or(|value| js_trim(value).is_empty()) {
                return Err(fault(false, "token refresh returned an invalid token field"));
            }
            value.clone()
        } else {
            host.call("current", json!(field))?
        };
        next.insert(field.into(), value);
    }
    let mut next = Value::Object(next);
    let account = if parsed.contains_key("id_token") {
        auth::account(&next)
    } else {
        host.call("account", Value::Null)?
    };
    if let Some(next) = next.as_object_mut() {
        next.insert("account_id".into(), account);
    }
    Ok(next)
}

pub(super) fn current(input: &Value) -> Result<Value, Fault> {
    if input.get(0).is_none_or(|value| value.is_null() || value == "") {
        return Err(fault(
            true,
            format!(
                "no refresh token at {}; run `npm run provider:codex:login-device`",
                string(input.get(1))
            ),
        ));
    }
    Ok(Value::Null)
}

pub(super) fn require(location: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    for field in ["access_token", "refresh_token"] {
        if host.call("token", json!(field))?.as_str().is_none_or(str::is_empty) {
            return Err(fault(
                true,
                format!("refreshed credentials at {} are incomplete", string(Some(location))),
            ));
        }
    }
    Ok(Value::Null)
}

pub(super) fn winner(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    if input.get(0) != input.get(1)
        || host.call("tokens", Value::Null)? != true
        || host.call("stale", Value::Null)? == true
    {
        return Err(fault(false, "Codex credentials changed during refresh"));
    }
    Ok(Value::Null)
}

fn fault(permanent: bool, message: impl Into<String>) -> Fault {
    let code = if permanent {
        "CODEX_REAUTH_REQUIRED"
    } else {
        "CODEX_REFRESH_TRANSIENT"
    };
    Fault::coded("CodexRefreshError", code, message)
}

/// Resolve one refresh under the host's shared credential lock.
/// Store callbacks return only the revision and token facts used for arbitration.
pub async fn rotate(
    host: &impl crate::io::Host,
    snapshot: &Value,
    signal: &crate::io::AbortSignal,
) -> Result<Value, Value> {
    use crate::io::HostError;

    let call = async |name, payload| signal.race(host.call(name, payload, signal)).await;
    let latest = call("latest", Value::Null)
        .await
        .map_err(super::http::host_error_callback)?;
    let revision = snapshot.get("revision");
    let revision_changed = || latest.get("revision") != revision;
    if revision_changed() || latest.get("refreshToken") != snapshot.get("refreshToken") {
        return call("winner", Value::Null)
            .await
            .map_err(super::http::host_error_callback);
    }
    if let Err(error) = call("request", Value::Null).await {
        if let Some(reason) = signal.reason() {
            return Err(reason);
        }
        if matches!(&error, HostError::Callback(cause) if cause.get("code") == Some(&json!("CODEX_REAUTH_REQUIRED"))) {
            let refreshed = call("latest", Value::Null)
                .await
                .map_err(super::http::host_error_callback)?;
            if refreshed.get("revision") != revision {
                return call("winner", Value::Null)
                    .await
                    .map_err(super::http::host_error_callback);
            }
        }
        return Err(super::http::host_error_callback(error));
    }
    match call("commit", Value::Null).await {
        Err(HostError::Callback(cause)) if cause.get("code") == Some(&json!("CODEX_CREDENTIAL_REVISION_CONFLICT")) => {
            call("latest", Value::Null)
                .await
                .map_err(super::http::host_error_callback)?;
            call("winner", Value::Null)
                .await
                .map_err(super::http::host_error_callback)
        }
        result => result.map_err(super::http::host_error_callback),
    }
}
