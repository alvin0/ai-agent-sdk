//! Synchronous provider policy and the adapter for opaque host values.

/// Default encoded request byte limit.
pub(super) const MAX_REQUEST_BYTES: u32 = 33_554_432;
/// Default response error body byte limit.
pub(super) const MAX_ERROR_BYTES: u32 = 1_048_576;

mod auth;
pub(super) mod catalog;
pub(crate) mod configuration;
pub(super) mod failure;
pub use failure::retry_after;
pub(crate) mod headers;
#[cfg(feature = "js-glue")]
pub(crate) mod installed;
pub(crate) mod objects;
#[cfg(any(
    feature = "wire-responses",
    feature = "wire-openai-chat-completions",
    feature = "wire-gemini-interactions",
    feature = "wire-anthropic-messages"
))]
pub(super) use objects::merge_json;
mod observation;
mod query;
pub use query::{append_path, validate_root};
mod request;
pub(crate) mod runtime;
pub use auth::credential_allowed;
pub(super) use auth::hex_digest;
#[cfg(feature = "js-glue")]
pub(crate) use configuration::catalog_defaults;
pub(super) use headers::sensitive as sensitive_header_name;
#[cfg(feature = "js-glue")]
pub(crate) use objects::fits_plain;

use crate::io::bridge::PolicyReply;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Serialize)]
pub struct Fault {
    #[serde(rename = "type")]
    kind: &'static str,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    handle: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<Box<Value>>,
}

impl Fault {
    pub(in crate::provider_http) fn embedding(self) -> crate::embedding::engine::ProviderError {
        use crate::embedding::{engine::ProviderError, errors};
        let code = self.code.unwrap_or(errors::CONFIGURATION_INVALID);
        let code = errors::CODES
            .iter()
            .find(|(key, _, _)| *key == code)
            .map_or(code, |(_, value, _)| *value);
        let mut error = ProviderError::new(code, self.message);
        if let Some(items) = self.details.and_then(|details| details.get("itemIndexes").cloned()) {
            error.item_indexes = serde_json::from_value(items).unwrap_or_default();
        }
        error
    }
    #[cfg(any(
        feature = "wire-responses",
        feature = "wire-openai-chat-completions",
        feature = "wire-anthropic-messages",
        feature = "wire-gemini-interactions"
    ))]
    pub(in crate::provider_http) fn configuration(self) -> crate::run_engine::agent::Error {
        use crate::run_engine::agent::Error;
        match self.code {
            Some(code) => Error::model(code, self.message),
            None => Error::config(self.message),
        }
    }

    pub(crate) fn thrown(handle: u32) -> Self {
        Self {
            handle: Some(handle),
            ..Self::new("Error", "")
        }
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn handle(&self) -> Option<u32> {
        self.handle
    }

    pub(crate) fn new(kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            code: None,
            handle: None,
            details: None,
        }
    }

    pub(crate) fn type_error(message: impl Into<String>) -> Self {
        Self::new("TypeError", message)
    }

    pub(crate) fn model(code: &'static str, message: impl Into<String>) -> Self {
        Self::coded("ModelError", code, message)
    }

    pub(crate) fn task_value(self) -> Value {
        let mut value = json!(self);
        if let Some(value) = value.as_object_mut() {
            value.insert("providerHttpError".into(), Value::Bool(true));
        }
        value
    }

    pub(crate) fn with_details(mut self, code: &'static str, details: Value) -> Self {
        self.code = Some(code);
        self.details = Some(Box::new(details));
        self
    }

    pub(crate) fn range(message: impl Into<String>) -> Self {
        Self::new("RangeError", message)
    }

    pub(crate) fn sdk(code: &'static str, message: impl Into<String>) -> Self {
        Self::coded("AgentSdkError", code, message)
    }

    pub(crate) fn coded(kind: &'static str, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code: Some(code),
            ..Self::new(kind, message)
        }
    }
}

pub(crate) struct Host<'a>(&'a mut dyn FnMut(&str, Value) -> Result<Value, Fault>);

impl Host<'_> {
    pub(crate) fn call(&mut self, effect: &str, input: Value) -> Result<Value, Fault> {
        (self.0)(effect, input)
    }
}

fn normalized_base(value: Option<&Value>) -> &str {
    string(value).trim_end_matches('/')
}

pub fn dispatch(
    operation: &str,
    input: &Value,
    host: &mut dyn FnMut(&str, Value) -> Result<Value, Fault>,
) -> Result<Value, Fault> {
    let host = &mut Host(host);
    if let Some((family, command)) = operation.split_once('.') {
        return dispatch_family(family, command, input, host);
    }
    match operation {
        "requestBody" | "requestPath" | "dialect" | "adapterRequest" => request::dispatch(operation, input, host),
        "runtimeAuth" | "runtimeQuery" | "runtimeProtocol" => runtime::dispatch(operation, input, host),
        "adapterBaseHeaders" => Ok(json!({
            "content-type": "application/json",
            "accept": "text/event-stream",
        })),
        "configuredHeaders" => headers::configured(host),
        "catalogAdmit" => super::configured::admit_catalog(input, host),
        "catalogFinish" => super::configured::finish_catalog(input, host),
        "normalizeBase" => Ok(json!(normalized_base(input.get(0)))),
        "connectionPlan" => configuration::plan(input, host),
        "staticCatalog" => Ok(json!(
            input.get(0) == Some(&Value::Bool(true)) || input.get(1) != Some(&Value::Bool(true))
        )),
        "fieldFallback" => {
            use super::field::Route;
            if input.get(1) == Some(&Value::Bool(true)) {
                host.call("reject", Value::Null)
            } else {
                Ok(json!(
                    Route::select(input.get(0) == Some(&Value::Bool(true))) == Route::Fallback
                ))
            }
        }
        "operationRecord" => Ok(observation::record(input)),
        "operationError" => Ok(observation::error(input)),
        "credential" | "credentialFacts" | "authPlan" | "authScheme" => auth::dispatch(operation, input),
        "captureHeaders" | "mergeHeaders" | "unionAuth" => headers::dispatch(operation, input),
        "sensitiveName" => Ok(json!(headers::sensitive(string(input.get(0))))),
        "redactHeaders" => Ok(headers::redact(input)),
        "mergeBody" | "snapshotJson" => objects::dispatch(operation, input, host),
        "appendQuery" | "redactQuery" | "endpoint" => query::dispatch(operation, input, host),
        "failure" => Ok(failure::normalize(input)),
        "httpErrorCode" | "parseErrorBody" | "requestId" | "retryAfter" | "jsonMedia" => {
            failure::http(operation, input, host)
        }
        "safeFailure" => Ok(failure::safe(input.get(0).unwrap_or(&Value::Null))),
        "catalogModel" | "resolvedModel" | "embedding" | "resolvedEmbedding" | "contextPolicy" => {
            catalog::dispatch(operation, input, host)
        }
        "configuration" | "transportLimits" | "connectionOptions" | "sseLimits" | "boundedCatalog"
        | "positiveFinite" | "positiveInteger" | "identifier" => configuration::dispatch(operation, input, host),
        operation if operation.starts_with("copilot:") => {
            crate::provider_copilot::bridge_policy(operation, input, host)
        }
        _ => Err(Fault::type_error("Unknown provider HTTP policy operation")),
    }
}

fn dispatch_family(family: &str, command: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match (family, command) {
        ("anthropic" | "gemini" | "antigravity", "runtimePlugin") => {
            crate::provider_family::runtime_plugin(input, host)
        }
        ("anthropic" | "gemini" | "antigravity", "defaultModel") => crate::provider_family::default_model(input),
        ("codex", _) => crate::provider_codex::dispatch(command, input, host),
        ("openai", _) => crate::provider_openai::dispatch(command, input, host),
        ("anthropic", _) => crate::provider_anthropic::policy(command, input, host),
        ("gemini", _) => crate::provider_gemini::policy(command, input, host),
        ("antigravity", _) => crate::provider_antigravity::policy(command, input, host),
        _ => Err(Fault::type_error("Unknown provider family")),
    }
}

pub fn binding(
    operation: &str,
    input: &str,
    mut effect: impl FnMut(&str, String) -> Result<String, String>,
) -> serde_json::Result<String> {
    let result = dispatch(
        operation,
        &if operation == "gemini.embeddingResponse" {
            crate::service_reply::Reply::Envelope.host(input)?
        } else {
            crate::js_json_utf16::from_host(input)?
        },
        &mut |kind, input| {
            let payload = crate::js_json_utf16::decode(input.to_string());
            let reply = effect(kind, payload).map_err(|error| Fault::new("Error", error))?;
            let mut reply: Value =
                crate::js_json_utf16::from_host(&reply).map_err(|error| Fault::new("Error", error.to_string()))?;
            if let Some(handle) = reply
                .get("throw")
                .and_then(Value::as_u64)
                .and_then(|id| u32::try_from(id).ok())
            {
                return Err(Fault::thrown(handle));
            }
            Ok(reply.get_mut("value").map_or(Value::Null, Value::take))
        },
    );
    serde_json::to_string(&PolicyReply::from(result)).map(crate::js_json_utf16::decode)
}

pub(crate) fn string(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).unwrap_or_default()
}

pub(crate) fn js_trim(text: &str) -> &str {
    text.trim_matches(|c| {
        matches!(c, '\t'..='\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
    })
}
