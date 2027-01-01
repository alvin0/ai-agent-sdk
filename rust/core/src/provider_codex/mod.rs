//! ChatGPT-backed Codex provider configuration, credentials, and catalog.

mod arbitrate;
mod auth;
mod catalog;
mod date;
mod endpoint;
pub mod http;
mod image;
pub mod login;
mod oauth;
mod refresh;
pub mod renew;
mod standalone;
mod usage;

use crate::io::{AbortSignal, Host as EffectHost};
use crate::provider_http::policy::{Fault, Host, string};
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// Default combined capacity of a Codex model.
pub const CONTEXT_WINDOW: u32 = 272_000;
/// Fallback output budget for a Codex call.
pub const MAX_TOKENS: u32 = 32_000;
pub const BASE_URL: &str = "https://chatgpt.com/backend-api/codex";
pub const ORIGINATOR: &str = "codex_cli_rs";

pub use endpoint::Endpoint;
#[cfg(feature = "js-glue")]
pub(crate) use refresh::UNAVAILABLE;
pub use refresh::rotate as rotate_credentials;

pub(crate) async fn run(
    operation: &str,
    input: &Value,
    host: &impl EffectHost,
    signal: &AbortSignal,
) -> Result<Value, Value> {
    match operation {
        "codexExchange" => {
            let exchange = http::Exchange::deserialize(input)
                .map_err(|error| Fault::type_error(error.to_string()).task_value())?;
            exchange.run(host, signal).await
        }
        "codexEndpoint" => {
            let endpoint =
                Endpoint::deserialize(input).map_err(|error| Fault::type_error(error.to_string()).task_value())?;
            endpoint.run(host, signal).await
        }
        "codexBrowser" => oauth::browser_authorization(host, input),
        "codexPoll" => oauth::poll(host, input, signal).await,
        "codexRotate" => refresh::rotate(host, input, signal).await,
        _ => Err(json!({ "message": "Unknown provider HTTP host operation" })),
    }
}

pub(crate) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation {
        "adapter" => adapter(host),
        "adapterDefaults" => adapter_defaults(host),
        "catalogUrl" => {
            let mut url = format!("{}/models?client_version=", string(input.get(0)));
            escape_component(string(input.get(1)), &mut url);
            Ok(json!(url))
        }
        "jwt" => auth::jwt(input),
        "account" => auth::read_account(host),
        "fedramp" => auth::read_fedramp(input),
        "refreshDue" => auth::refresh_due(input, host),
        "requireTokens" => auth::require_tokens(input, host),
        "authHeaders" => auth::headers(input, host),
        "catalog" => catalog::decode(input),
        "catalogModalities" => Ok(Value::Array(catalog::modalities(input))),
        "oauthCode" => Ok(json!(refresh::oauth_code(input.as_str()))),
        "oauthError" => Ok(json!(refresh::oauth_error(input))),
        "refreshBody" => Ok(json!(refresh::body(input.get(0), input.get(1)))),
        "oauthOrigin" => {
            let origin = string(input.get(0));
            if input.get(0) != input.get(1) {
                return Err(Fault::type_error(format!(
                    "Codex OAuth endpoint origin '{origin}' is not allowed"
                )));
            }
            Ok(Value::Null)
        }
        "oauthJson" => oauth_json(input),
        "oauthString" => oauth_string(input),
        "refreshFailure" => refresh::failure(input),
        "refreshTokens" => refresh::tokens(input, host),
        "refreshCurrent" => refresh::current(input),
        "refreshRequire" => refresh::require(input, host),
        "refreshWinner" => refresh::winner(input, host),
        "positiveInteger" => positive_integer(input),
        "redirect" => Ok(json!(redirect(input))),
        "missingMedia" => Ok(json!(missing_media(input))),
        "usageBody" => usage::decode(input, host),
        "usageHeaders" => usage::headers(host),
        "usagePath" => endpoint_path(input, false),
        "imagePath" => endpoint_path(input, true),
        "imageBody" => image::request(input),
        "imageDecode" => image::decode(input),
        "standaloneLimits" => standalone::limits(input == true, host),
        "standaloneFailure" => Ok(standalone::failure(input)),
        "standaloneHeaders" => auth::standalone_headers(input == true, host),
        "oauthIssuer" => oauth_issuer(input),
        _ => oauth::dispatch(operation, input, host),
    }
}

fn adapter(host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut options = Map::new();
    let key = host.call("option", json!("promptCacheKey"))?;
    let key = if key.is_null() {
        host.call("randomId", Value::Null)?
    } else {
        key
    };
    options.insert("promptCacheKey".into(), key.clone());
    options.insert("dialect".into(), dialect(key));
    let version = host.call("option", json!("clientVersion"))?;
    options.insert(
        "clientVersion".into(),
        if version.is_null() { json!("1.0.0") } else { version },
    );
    let mut limits = Map::new();
    for (field, name, default) in [
        ("maxCatalogBytes", "maxBytes", 4_194_304),
        ("maxCatalogModels", "maxModels", 2_048),
        ("maxCatalogChunks", "maxChunks", 10_000),
        ("catalogTimeoutMs", "timeoutMs", 30_000),
    ] {
        let value = host.call("option", json!(field))?;
        let value = if value.is_null() { json!(default) } else { value };
        limits.insert(name.into(), positive_integer(&json!([value, field, "Codex"]))?);
    }
    options.insert("catalogLimits".into(), Value::Object(limits));
    Ok(Value::Object(options))
}

fn positive_integer(input: &Value) -> Result<Value, Fault> {
    let value = input.get(0).unwrap_or(&Value::Null);
    if value
        .as_u64()
        .is_some_and(|value| (1..=9_007_199_254_740_991).contains(&value))
    {
        return Ok(value.clone());
    }
    let field = string(input.get(1));
    let owner = string(input.get(2));
    Err(Fault::range(format!("{owner} {field} must be a positive safe integer")))
}

fn oauth_issuer(input: &Value) -> Result<Value, Fault> {
    if input.get(0) == Some(&Value::Bool(true)) {
        return Err(Fault::type_error("Codex OAuth issuer must not contain credentials"));
    }
    if input.get(1) != Some(&json!("https:"))
        && !(input.get(1) == Some(&json!("http:")) && input.get(2) == Some(&Value::Bool(true)))
    {
        return Err(Fault::type_error("Codex OAuth issuer must use https"));
    }
    Ok(json!(string(input.get(3)).trim_end_matches('/')))
}

fn redirect(input: &Value) -> bool {
    input.get("type").and_then(Value::as_str) == Some("opaqueredirect")
        || input.get("redirected").and_then(Value::as_bool) == Some(true)
        || input
            .get("status")
            .and_then(Value::as_u64)
            .is_some_and(|status| (300..400).contains(&status))
        || (!string(input.get("responseUrl")).is_empty() && input.get("responseUrl") != input.get("url"))
}

fn missing_media(input: &Value) -> bool {
    input.get("official").and_then(Value::as_bool) == Some(true)
        && input.get("url") == input.get("endpoint")
        && input.get("status").and_then(Value::as_u64) == Some(200)
        && input.get("body").and_then(Value::as_bool) == Some(true)
        && input.get("media").is_some_and(Value::is_null)
        && !redirect(input)
}

fn adapter_defaults(host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut options = Map::new();
    for (field, default) in [
        ("baseUrl", json!(BASE_URL)),
        ("defaultMaxTokens", json!(MAX_TOKENS)),
        ("defaultContextWindow", json!(CONTEXT_WINDOW)),
    ] {
        let value = host.call("option", json!(field))?;
        options.insert(field.into(), if value.is_null() { default } else { value });
    }
    Ok(Value::Object(options))
}

fn escape_component(value: &str, output: &mut String) {
    use std::fmt::Write as _;
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            output.push(char::from(byte));
        } else {
            let _ = write!(output, "%{byte:02X}");
        }
    }
}

fn oauth_json(input: &Value) -> Result<Value, Fault> {
    crate::service_reply::Reply::Grant
        .read(string(input.get(0)))
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| {
            let what = string(input.get(1));
            let status = input.get(2).and_then(Value::as_u64).unwrap_or_default();
            Fault::sdk(
                "CODEX_AUTH_MALFORMED",
                format!("{what} returned a non-JSON response (HTTP {status})"),
            )
        })
}

fn oauth_string(input: &Value) -> Result<Value, Fault> {
    if let Some(value) = input.get(0).and_then(Value::as_str).filter(|value| !value.is_empty()) {
        return Ok(json!(value));
    }
    let key = string(input.get(1));
    let what = string(input.get(2));
    Err(Fault::sdk("CODEX_AUTH_MALFORMED", format!(r#"{what} omitted "{key}""#)))
}

fn endpoint_path(input: &Value, image: bool) -> Result<Value, Fault> {
    let label = if image {
        "Codex Images base URL"
    } else {
        "Codex base URL"
    };
    if input.get(2) == Some(&Value::Bool(true)) {
        return Err(Fault::type_error(format!("{label} must not contain credentials")));
    }
    if input.get(3) != Some(&json!("https:")) {
        return Err(Fault::type_error(format!("{label} must use https")));
    }
    Ok(json!(if image {
        format!("{}/images/generations", string(input.get(0)).trim_end_matches('/'))
    } else {
        usage::path(input)
    }))
}

/// Merge the Codex-specific options into the shared Responses dialect.
#[cfg(feature = "wire-responses")]
pub fn response_dialect(overrides: &Value) -> Value {
    let mut dialect = crate::wire::responses::default_dialect();
    if let (Some(dialect), Some(overrides)) = (dialect.as_object_mut(), overrides.as_object()) {
        dialect.extend(overrides.clone());
    }
    dialect
}

pub(crate) fn dialect(key: Value) -> Value {
    json!({
        "sampling": false, "maxOutputTokens": false, "structuredOutputs": true,
        "store": false, "messagePhase": true, "promptCacheKey": key,
    })
}

impl crate::composition::login::CodexTokens {
    /// Build headers for a Codex request. None selects the default originator.
    /// Includes the bearer credential. Send only to the configured Codex endpoint.
    pub fn generation_headers(
        &self,
        originator: Option<&str>,
        key: &str,
    ) -> Result<Vec<(String, String)>, crate::composition::login::LoginError> {
        generation_headers(self, originator, key)
    }
}

/// Resolve login-owned headers for a Codex generation, including the
/// account selected by the grant and its FedRAMP routing requirement.
pub fn generation_headers(
    tokens: &crate::composition::login::CodexTokens,
    originator: Option<&str>,
    key: &str,
) -> Result<Vec<(String, String)>, crate::composition::login::LoginError> {
    let fedramp = auth::read_fedramp(&json!(tokens.id_token)).map_err(login::fault)? == true;
    let headers = auth::generation_headers(
        &json!(key),
        (json!(tokens.access_token), json!(originator)),
        auth::account(&json!(tokens)),
        fedramp,
    );
    let pairs: std::collections::BTreeMap<String, String> = serde_json::from_value(headers)
        .map_err(|_| crate::composition::login::LoginError::host("Invalid Codex authentication headers"))?;
    Ok(pairs.into_iter().collect())
}
