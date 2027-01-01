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
    let parsed: Value = crate::service_reply::Reply::Grant.read(raw.as_str()?).ok()?;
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

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Field {
    Id,
    Access,
    Refresh,
    Account,
}

impl Field {
    fn key(self) -> &'static str {
        match self {
            Self::Id => "id_token",
            Self::Access => "access_token",
            Self::Refresh => "refresh_token",
            Self::Account => "account_id",
        }
    }
}

pub(super) fn tokens(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    merge(input, |field| match field {
        Field::Account => host.call("account", Value::Null),
        _ => host.call("current", json!(field.key())),
    })
}

pub(super) fn merge(input: &Value, mut read: impl FnMut(Field) -> Result<Value, Fault>) -> Result<Value, Fault> {
    let Some(parsed) = input.as_object() else {
        return Err(fault(false, "token refresh returned an invalid payload"));
    };
    let mut next = Map::new();
    for part in [Field::Id, Field::Access, Field::Refresh] {
        let field = part.key();
        let value = if let Some(value) = parsed.get(field) {
            if value.as_str().is_none_or(|value| js_trim(value).is_empty()) {
                return Err(fault(false, "token refresh returned an invalid token field"));
            }
            value.clone()
        } else {
            read(part)?
        };
        next.insert(field.into(), value);
    }
    let mut next = Value::Object(next);
    let account = if parsed.contains_key("id_token") {
        auth::account(&next)
    } else {
        read(Field::Account)?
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
    check_tokens(string(Some(location)), |field| {
        Ok(host
            .call("token", json!(field.key()))?
            .as_str()
            .is_some_and(|value| !value.is_empty()))
    })?;
    Ok(Value::Null)
}

pub(super) fn check_tokens(label: &str, mut available: impl FnMut(Field) -> Result<bool, Fault>) -> Result<(), Fault> {
    if available(Field::Access)? && available(Field::Refresh)? {
        return Ok(());
    }
    Err(fault(true, format!("refreshed credentials at {label} are incomplete")))
}

pub(super) enum Winner {
    HasTokens,
    Stale,
}

pub(super) fn winner(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    check_winner(input.get(0) == input.get(1), |test| {
        let field = match test {
            Winner::HasTokens => "tokens",
            Winner::Stale => "stale",
        };
        Ok(host.call(field, Value::Null)? == true)
    })?;
    Ok(Value::Null)
}

pub(super) fn check_winner(same: bool, mut check: impl FnMut(Winner) -> Result<bool, Fault>) -> Result<(), Fault> {
    if !same || !check(Winner::HasTokens)? || check(Winner::Stale)? {
        return Err(fault(false, "Codex credentials changed during refresh"));
    }
    Ok(())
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
    super::arbitrate::run(super::arbitrate::Callback { host, snapshot, signal })
        .await
        .map_err(super::http::host_error_callback)
}

pub(super) fn body(client: Option<&Value>, token: Option<&Value>) -> String {
    format!(
        r#"{{"client_id":{},"grant_type":"refresh_token","refresh_token":{}}}"#,
        json!(client),
        json!(token)
    )
}

pub(crate) const UNAVAILABLE: &str = "token refresh could not reach the auth service";

pub(super) fn unavailable() -> Fault {
    fault(false, UNAVAILABLE)
}
