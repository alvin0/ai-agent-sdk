//! Project provider extensions onto the admitted headers and the serialized wire object.
use super::{Encoding, Error};
use crate::{provider_http::policy, run_engine::agent::ProviderOptions};
use serde_json::{Value, json};

fn operation(name: &str, input: &Value) -> Result<Value, Error> {
    policy::dispatch(name, input, &mut |_, _| {
        Err(policy::Fault::type_error("Unexpected extension effect"))
    })
    .map_err(policy::Fault::configuration)
}

#[cfg(feature = "wire-anthropic-messages")]
pub(super) fn anthropic_body(
    input: &crate::model::ProtocolRequest,
    dialect: &Value,
    options: Option<&ProviderOptions>,
) -> Result<String, crate::model::WireError> {
    use crate::wire::anthropic;
    let Some(extra) = options.filter(|o| !o.body.is_empty()) else {
        return anthropic::serialize_body(input, dialect);
    };
    anthropic::encoded(input, dialect, false, |request| {
        (body(request, Some(extra)), extra.body.contains_key("messages"))
    })
}

#[cfg(feature = "wire-gemini-interactions")]
pub(super) fn gemini_body(
    input: &crate::model::ProtocolRequest,
    dialect: &Value,
    options: Option<&ProviderOptions>,
) -> Result<String, crate::model::WireError> {
    use crate::wire::gemini;
    let Some(extra) = options.filter(|o| !o.body.is_empty()) else {
        return gemini::serialize_body(input, dialect);
    };
    gemini::encoded(input, dialect, |request| {
        (body(request, Some(extra)), extra.body.contains_key("input"))
    })
}

pub(super) fn body(body: Value, options: Option<&ProviderOptions>) -> Value {
    let Some(options) = options.filter(|options| !options.body.is_empty()) else {
        return body;
    };
    policy::merge_json(&body, &Value::Object(options.body.clone()))
}

pub(super) fn cloud(payload: &mut Value, options: Option<&ProviderOptions>) -> Result<(), Error> {
    if let Some(options) = options.filter(|options| !options.body.is_empty()) {
        operation("antigravity.body", &Value::Object(options.body.clone()))?;
        if let Some(request) = payload.get_mut("request") {
            *request = body(request.take(), Some(options));
        }
    }
    Ok(())
}

impl Encoding {
    pub(super) fn extend_headers(&mut self, options: Option<&ProviderOptions>) -> Result<(), Error> {
        let Some(options) = options.filter(|options| !options.headers.is_empty()) else {
            return Ok(());
        };
        let base = std::mem::take(&mut self.headers)
            .into_iter()
            .map(|(k, v)| (k, Value::String(v)));
        let layers = [
            ("wire-protocol", Value::Object(base.collect())),
            ("endpoint", json!(options.headers)),
        ];
        self.headers = policy::headers::public_layers(layers)
            .map_err(policy::Fault::configuration)?
            .into_iter()
            .collect();
        Ok(())
    }
}
