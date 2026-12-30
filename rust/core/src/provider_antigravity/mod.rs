//! Antigravity Cloud Code provider and OAuth policy.

mod auth;
mod catalog;
pub mod constants;
mod http;
pub use http::public_headers;
pub mod login;
mod oauth;
pub mod path;
mod provider;
mod request;
mod schema;
mod store;
mod stream;

pub(crate) use auth::validate as validate_file;
pub use http::request_json;
#[cfg(feature = "js-glue")]
pub(crate) use oauth::USER_INFO_URL;
pub use stream::{Translator, translate};

use crate::io::{AbortSignal, Host, HostError};
use crate::provider_http::policy::{Fault, Host as PolicyHost};
use serde_json::{Value, json};

pub(crate) fn policy(operation: &str, input: &Value, host: &mut PolicyHost<'_>) -> Result<Value, Fault> {
    match operation {
        "baseUrl" => Ok(json!(http::base_url(input)?)),
        "validateFile" => auth::validate(input),
        "captureStore" => auth::store(host, input),
        "revision" => auth::compare_revision(input),
        "serialize" => request::serialize(input),
        "schema" => schema::expand_root(input),
        "body" => provider::check_body(input),
        "envelope" => {
            let mut input = input.clone();
            let id = host.call("uuid", Value::Null)?;
            include(&mut input, "uuid", Some(&id));
            Ok(provider::envelope(&input))
        }
        "streamLimit" => Ok(provider::stream_limit(input)),
        "cache" => Ok(provider::cache(input)),
        "timeout" => http::timeout(input)
            .map(|timeout| json!(timeout))
            .ok_or_else(|| Fault::type_error("Invalid requestTimeoutMs")),
        "catalog" => catalog::shape(input),
        "imageModel" => Ok(json!(input.as_str().is_some_and(image_model))),
        "inlineImage" => stream::inline_image(input),
        _ => Err(Fault::type_error("Unknown Antigravity provider operation")),
    }
}

pub async fn run(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    if let Some(reason) = signal.reason() {
        return Err(reason);
    }
    let options = input.get("options").unwrap_or(&Value::Null);
    match text(input, "operation") {
        "antigravity.http" => request_json(host, signal, options, http::request_from_value(input)?).await,
        "antigravity.await" => oauth::call(host, signal, "wait", Value::Null).await,
        "antigravity.authorize" => oauth::authorize(host, options),
        "antigravity.login" => oauth::complete(host, signal, input, store::Storage::Binding).await,
        "antigravity.revision" => oauth::revision(host, signal).await,
        "antigravity.refresh" => auth::refresh(host, signal, input, store::Storage::Binding).await,
        "antigravity.credentials" => auth::resolve(host, signal, options).await,
        "antigravity.connect" => provider::connection(host, signal, input).await,
        "antigravity.project" => oauth::project(host, signal, text(input, "accessToken"), options).await,
        "antigravity.catalog" => catalog::discover(host, signal, input).await,
        _ => Err(Fault::type_error("Unknown Antigravity provider task").task_value()),
    }
}

fn raw_text<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str)
}

fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    raw_text(input, key).unwrap_or_default()
}

fn array<'a>(input: &'a Value, key: &str) -> &'a [Value] {
    input.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn include(input: &mut Value, key: &str, value: Option<&Value>) {
    if let (Some(object), Some(value)) = (input.as_object_mut(), value) {
        object.insert(key.into(), value.clone());
    }
}

fn image_model(id: &str) -> bool {
    id.split(['-', '_'])
        .any(|part| part.eq_ignore_ascii_case("image") || part.eq_ignore_ascii_case("imagen"))
}

fn object(input: &Value) -> Result<&Value, Fault> {
    if input.is_object() {
        return Ok(input);
    }
    Err(Fault::sdk(
        "MALFORMED_RESPONSE",
        "Antigravity returned an invalid object",
    ))
}

fn trim(text: &str) -> &str {
    crate::provider_http::policy::js_trim(text)
}

fn required<'a>(value: Option<&'a Value>, label: &str) -> Result<&'a str, Fault> {
    auth::required_string(value, label)
}

fn host_error(error: HostError) -> Value {
    match error {
        HostError::Aborted(reason) | HostError::Callback(reason) | HostError::Network(reason) => reason,
        error => Fault::new("Error", error.to_string()).task_value(),
    }
}

pub(crate) fn uuid(host: &impl Host) -> Result<String, HostError> {
    let mut bytes = [0; 16];
    host.random_bytes(&mut bytes)?;
    Ok(uuid_bytes(bytes))
}

pub(crate) fn uuid_bytes(bytes: [u8; 16]) -> String {
    let [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p] = bytes;
    let g = (g & 0x0f) | 0x40;
    let i = (i & 0x3f) | 0x80;
    let tail = format!("{k:02x}{l:02x}{m:02x}{n:02x}{o:02x}{p:02x}");
    format!("{a:02x}{b:02x}{c:02x}{d:02x}-{e:02x}{f:02x}-{g:02x}{h:02x}-{i:02x}{j:02x}-{tail}")
}

/// Validate the application-facing API root using the discovery policy.
pub fn generation_root(options: &login::AntigravityOptions) -> Result<String, Fault> {
    http::base_url(&json!(options))
}

/// Serialize one Cloud Code request with the same routing envelope as the binding.
pub fn application_envelope(
    host: &impl Host,
    input: &Value,
    project: &str,
    session: Option<&str>,
) -> Result<Value, Fault> {
    let failed = |_| Fault::model("TRANSPORT", "Unable to generate Antigravity identifiers");
    let session = match session {
        Some(key) => key.to_owned(),
        None => uuid(host).map_err(failed)?,
    };
    let body = request::serialize(input)?;
    let model = input.pointer("/options/model");
    let envelope = json!({"body":body,"sessionId":session,"model":model,
        "projectId":project,"uuid":uuid(host).map_err(failed)?});
    Ok(provider::envelope(&envelope))
}

/// Use Cloud Code's larger SSE event ceiling for image models, unless the
/// application provided explicit response limits.
pub fn stream_defaults(model: &str) -> crate::http::SseLimits {
    let mut defaults = crate::http::SseLimits::default();
    if image_model(model) {
        defaults.max_event_chars = provider::IMAGE_LIMIT;
    }
    defaults
}
