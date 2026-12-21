//! GitHub Copilot provider policy and host operations.

mod cache;
mod catalog;
mod config;
pub(crate) mod exchange;
#[cfg(feature = "js-glue")]
pub(crate) use exchange::{editor_complaint, editor_diagnostic};
mod http;
mod oauth;
pub(crate) mod routing;

#[cfg(feature = "js-glue")]
pub(crate) fn static_route(settings: &serde_json::Value, model: &str) -> serde_json::Value {
    routing::route(&serde_json::json!({"settings":settings, "model": model}))
}

#[cfg(feature = "js-glue")]
pub(crate) use config::option_fields;

use crate::io::{AbortSignal, Host};
use crate::provider_http::policy::{Fault, Host as PolicyHost};
use serde_json::{Value, json};

pub(crate) fn bridge_policy(operation: &str, input: &Value, host: &mut PolicyHost<'_>) -> Result<Value, Fault> {
    match operation {
        "copilot:cacheAdmit" => cache::admit(input, host),
        "copilot:cachePublish" => cache::publish(input, host),
        "copilot:cacheClear" => cache::clear(input, host),
        "copilot:dualDispatch" => routing::dispatch(input, host),
        "copilot:dualHeaders" => routing::headers(input, host),
        "copilot:projectDialect" => routing::project(input == "responses", host),
        "copilot:adapterOptions" | "copilot:exchangeOptions" | "copilot:catalogCacheOptions" => {
            config::options(operation, host)
        }
        _ => policy(operation, input),
    }
}

pub fn policy(operation: &str, input: &Value) -> Result<Value, Fault> {
    match operation {
        "copilot:issuer" | "copilot:path" | "copilot:pathOrigin" | "copilot:target" => config::origin(operation, input),
        "copilot:redirect" => Ok(json!(config::redirect(input))),
        "copilot:defaultModel" => config::default_model(input),
        "copilot:credential" => config::credential(input),
        "copilot:declaredSize" => Ok(json!(
            number(input.get("length")).is_finite() && number(input.get("length")) > number(input.get("maxBytes"))
        )),
        "copilot:catalogLimits" => catalog_limits(input),
        "copilot:partition" => catalog::partition(
            input.get("body").unwrap_or(&Value::Null),
            number(input.get("maxModels")),
        ),
        "copilot:parseCatalog" => catalog::parse(text(Some(input))),
        "copilot:parseToken" => Ok(match exchange::parse(text(Some(input))) {
            Ok(value) => json!({ "value": value }),
            Err(error) => json!({ "error": error }),
        }),
        "copilot:router" => routing::router(input),
        "copilot:route" => Ok(routing::route(input)),
        "copilot:responsesDialect" => Ok(routing::dialect(input, true)),
        "copilot:chatDialect" => Ok(routing::dialect(input, false)),
        "copilot:shouldExchange" => Ok(json!(should_exchange(
            input.get("api"),
            number(input.get("now")),
            number(input.get("marginMs")),
        ))),
        "copilot:cachedSource" => Ok(json!(
            input.get("sourceToken") == input.get("token") && input.get("sourceRevision") == input.get("revision")
        )),
        "copilot:positiveInteger" => integer(input.get("value"), text(input.get("field"))).map(|n| json!(n)),
        "copilot:editorHeaders" => Ok(editor_headers(input)),
        "copilot:missingEditorHeader" => Ok(json!(exchange::missing_editor_header(input))),
        "copilot:editorHeaderDiagnostic" => Ok(json!(exchange::editor_diagnostic(text(Some(input))))),
        "copilot:redact" => Ok(json!(exchange::redact(text(input.get("text")), input.get("secrets")))),
        "copilot:tenant" => Ok(exchange::tenant(text(Some(input)))),
        "copilot:headersEqual" => Ok(json!(input.get(0) == input.get(1))),
        _ => Err(Fault::new("TypeError", "Unknown Copilot policy operation")),
    }
}

pub async fn run(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    if input.get("cacheExchange") == Some(&Value::Bool(true)) {
        let batch_settlement = input.get("batchSettlement") == Some(&Value::Bool(true));
        return cache::exchange(host, signal, batch_settlement).await;
    }
    if let Some(callback) = input.get("callback").and_then(Value::as_str) {
        return signal
            .race(host.call(callback, Value::Null, signal))
            .await
            .map_err(http::effect_error);
    }
    http::run(host, signal, input).await
}

fn sdk(code: &'static str, message: impl Into<String>) -> Fault {
    Fault::sdk(code, message)
}

fn text(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).unwrap_or_default()
}

fn nonempty(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|text| !text.is_empty())
}

fn number(value: Option<&Value>) -> f64 {
    value.and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn positive_integer(value: Option<&Value>) -> Option<u64> {
    let value = number(value);
    if value.fract() != 0.0 || !(1.0..=9_007_199_254_740_991.0).contains(&value) {
        return None;
    }
    // Both the sign and the exact integer range are checked above.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "checked safe integer"
    )]
    let integer = value as u64;
    Some(integer)
}

fn integer(value: Option<&Value>, name: &str) -> Result<u64, Fault> {
    positive_integer(value).ok_or_else(|| {
        Fault::new(
            "RangeError",
            format!("Copilot HTTP {name} must be a positive safe integer"),
        )
    })
}

fn catalog_limits(input: &Value) -> Result<Value, Fault> {
    let mut result = json!({});
    for (from, to, default) in [
        ("maxCatalogBytes", "maxBytes", 4_194_304),
        ("maxCatalogModels", "maxModels", 2_048),
        ("maxCatalogChunks", "maxChunks", 10_000),
        ("catalogTimeoutMs", "timeoutMs", 30_000),
    ] {
        let checked = input
            .get(from)
            .map_or(Ok(default), |value| integer(Some(value), from))?;
        catalog::put(&mut result, to, json!(checked));
    }
    if let Some(insecure) = input.get("allowInsecureHttp") {
        catalog::put(&mut result, "allowInsecureHttp", insecure.clone());
    }
    Ok(result)
}

fn should_exchange(api: Option<&Value>, now: f64, margin: f64) -> bool {
    let Some(api) = api.filter(|api| !api.is_null()) else {
        return true;
    };
    exchange_due(
        number(api.get("expiresAtMs")),
        api.get("refreshInSeconds").map(|s| number(Some(s))),
        now,
        margin,
    )
}

pub(crate) fn exchange_due(expiry: f64, refresh: Option<f64>, now: f64, margin: f64) -> bool {
    let advisory = refresh.map_or(f64::INFINITY, |seconds| expiry - seconds * 1_000.0);
    let threshold = expiry - margin;
    !advisory.is_nan() && !threshold.is_nan() && threshold.min(advisory) <= now
}

pub(crate) const EDITOR: &str = "vscode/1.99.0";
pub(crate) const PLUGIN: &str = "copilot-chat/0.26.0";

fn editor_headers(input: &Value) -> Value {
    json!({
        "editorVersion": input.get("editorVersion").and_then(Value::as_str).unwrap_or(EDITOR),
        "editorPluginVersion": input.get("editorPluginVersion").and_then(Value::as_str)
            .unwrap_or(PLUGIN)
    })
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Number(value)) => value.as_f64().is_some_and(|value| value != 0.0),
        Some(_) => true,
    }
}
