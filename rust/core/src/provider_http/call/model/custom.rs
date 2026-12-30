//! Prepare custom dialects through the same limits, extensions and retryable exchange.
use super::{Credential, Error, ModelRequest, ProviderCall, Target, budget, extension};
use crate::provider_http::{PreparedBody, Request, decode::Codec, policy, protocol::WireProtocol};
use serde_json::json;

impl ProviderCall {
    /// Capture one encoded body, using a new decoder for every physical attempt.
    pub fn custom(
        protocol: &dyn WireProtocol,
        mut request: ModelRequest,
        (url, origin): (String, String),
        credential: Option<Credential>,
    ) -> Result<Self, Error> {
        budget::Budget::default().apply(&mut request)?;
        let wire = protocol.prepare(&request)?;
        let options = request.provider_options.as_deref();
        let headers = policy::headers::public_layers([
            (
                "transport",
                json!({"accept":"text/event-stream","content-type":"application/json"}),
            ),
            ("wire-protocol", json!(wire.headers)),
            ("endpoint", options.map_or_else(|| json!({}), |o| json!(o.headers))),
        ])
        .map_err(policy::Fault::configuration)?;
        let mut input = Request::portable(
            protocol.id().to_owned(),
            request.provider,
            headers.into_iter().collect(),
        );
        input.model = request.model;
        let mut codec = Codec::new(protocol.id().to_owned(), serde_json::Value::Null);
        codec.custom = Some(wire.decoder);
        input.codec = Some(codec);
        let body = extension::body(wire.body, options).to_string();
        let mut call = Self::bound(input, Some(PreparedBody::encoded(body)));
        call.target = Some(Target {
            url,
            origin,
            credential,
            headers: Vec::new(),
        });
        call.attempts = request.attempts;
        Ok(call)
    }
}
