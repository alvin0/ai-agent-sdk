//! Application-defined wire protocols over the common bounded HTTP exchange.
pub use crate::http::SseEvent;
use crate::run_engine::agent::{Chunk, Error, ModelRequest};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// A generation dialect. Store typed, immutable dialect settings on the implementor.
/// The client calls prepare once per logical request and never gives it a credential.
pub trait WireProtocol: Send + Sync + 'static {
    /// Stable protocol identifier.
    fn id(&self) -> &str;
    /// Encode a JSON body and bind the response translator to this request.
    fn prepare(&self, request: &ModelRequest) -> Result<WireRequest, Error>;
}

/// Single-attempt SSE decoder. One decoder receives every frame for an attempt in order.
/// Return a Finish chunk to terminate the response without waiting for the network to close.
pub trait WireTranslator: 'static {
    /// Translate the next complete server event. An empty vector advances to the next event.
    fn push(&mut self, event: SseEvent) -> Result<Vec<Chunk>, Error>;
    /// Finalize after Finish or network EOF. Reject unexpected truncation here.
    fn finish(&mut self) -> Result<Vec<Chunk>, Error>;
}

pub(super) type Factory = Box<dyn Fn() -> Box<dyn WireTranslator>>;

/// Per-request serialization and decoder factory. No application headers by default.
pub struct WireRequest {
    pub(super) headers: BTreeMap<String, String>,
    pub(super) body: Value,
    pub(super) decoder: Factory,
}
impl WireRequest {
    /// JSON value supplied before per-call overrides.
    pub fn body(&self) -> &Value {
        &self.body
    }
    /// Headers supplied by this protocol.
    pub fn headers(&self) -> &BTreeMap<String, String> {
        &self.headers
    }
    /// Open a fresh decoder, for example when exercising a codec offline.
    pub fn translator(&self) -> Box<dyn WireTranslator> {
        (self.decoder)()
    }
    /// Capture an arbitrary serializable body with a fresh translator per attempt.
    pub fn json<T: WireTranslator>(body: &impl Serialize, decoder: impl Fn() -> T + 'static) -> Result<Self, Error> {
        let body = serde_json::to_value(body).map_err(|e| Error::config(e.to_string()))?;
        Ok(Self {
            body,
            headers: Default::default(),
            decoder: Box::new(move || Box::new(decoder())),
        })
    }
    /// Snapshot an object under the runtime protocol limits, before call overrides.
    /// Set the encoded byte cap explicitly. The default HTTP request limit is 32 MiB.
    /// Use [Self::json] for an unrestricted direct protocol.
    pub fn runtime_json<T: WireTranslator>(
        body: &impl Serialize,
        max_request_bytes: usize,
        decoder: impl Fn() -> T + 'static,
    ) -> Result<Self, Error> {
        let request = Self::json(body, decoder).map_err(|_| super::bounds::BodyFailure::Invalid.model())?;
        super::bounds::validate(&request.body, max_request_bytes)?;
        Ok(request)
    }

    /// Add a protocol header. Credential and transport headers are rejected before dispatch.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(name.into(), value.into());
        self
    }
}

pub(super) fn chunks(rows: Vec<Chunk>) -> Vec<Value> {
    rows.into_iter().map(|row| serde_json::json!(row.engine())).collect()
}

pub(super) fn failure(error: Error) -> Value {
    if let Error::Model {
        code,
        message,
        status,
        retryable,
        retry_after,
    } = error
    {
        serde_json::json!({"code":code,"message":message,"status":status,"retryable":retryable,
            "providerRetryAfterMs":retry_after.map(|d|d.as_secs_f64()*1000.0)})
    } else {
        super::failure::error("MALFORMED_RESPONSE", error.to_string())
    }
}
