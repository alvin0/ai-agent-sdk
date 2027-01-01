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
    options: super::named::Layers<'_>,
) -> Result<String, crate::model::WireError> {
    use crate::wire::anthropic;
    if options.empty() {
        return anthropic::serialize_body(input, dialect);
    }
    anthropic::encoded(input, dialect, false, |request| {
        (options.apply(request), options.replaces("messages"))
    })
}

#[cfg(feature = "wire-gemini-interactions")]
pub(super) fn gemini_body(
    input: &crate::model::ProtocolRequest,
    dialect: &Value,
    options: super::named::Layers<'_>,
) -> Result<String, crate::model::WireError> {
    use crate::wire::gemini;
    if options.empty() {
        return gemini::serialize_body(input, dialect);
    }
    gemini::encoded(input, dialect, |request| {
        (options.apply(request), options.replaces("input"))
    })
}

pub(super) fn body(body: Value, options: Option<&ProviderOptions>) -> Value {
    super::named::Layers::agent(options).apply(body)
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
        self.add_headers(options.map(|opts| &opts.headers))
    }

    pub(super) fn add_headers(
        &mut self,
        headers: Option<&std::collections::BTreeMap<String, String>>,
    ) -> Result<(), Error> {
        let Some(headers) = headers.filter(|fields| !fields.is_empty()) else {
            return Ok(());
        };
        let base = std::mem::take(&mut self.headers)
            .into_iter()
            .map(|(k, v)| (k, Value::String(v)));
        let layers = [
            ("wire-protocol", Value::Object(base.collect())),
            ("endpoint", json!(headers)),
        ];
        self.headers = policy::headers::public_layers(layers)
            .map_err(policy::Fault::configuration)?
            .into_iter()
            .collect();
        Ok(())
    }
}
