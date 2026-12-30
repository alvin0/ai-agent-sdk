//! Observation HTTP policy for both native clients and the Fetch binding.
use super::{policy, send_with};
use crate::{
    io::HostError,
    observability::delivery::{DeliveryError, ExportAck, ObservationDeliveryBatch},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// HTTP delivery policy. Redirects and endpoint credentials are always rejected.
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct FetchOptions {
    /// Absolute HTTPS URL.
    pub endpoint: String,
    /// Permit plain HTTP only on loopback. Off by default.
    pub allow_insecure_http: bool,
    /// Custom headers, empty by default. The SDK manages the idempotency key.
    pub headers: BTreeMap<String, String>,
    /// Request deadline per attempt. Defaults to ten seconds.
    pub request_timeout_ms: Option<u64>,
    /// Attempt limit including the initial send. Defaults to eight.
    pub max_attempts: Option<u32>,
    /// Initial jitter window in milliseconds. Defaults to 250.
    pub base_delay_ms: Option<u64>,
    /// Maximum jitter window in milliseconds. Defaults to 30000.
    pub max_delay_ms: Option<u64>,
    /// Maximum number of items. Defaults to 256.
    pub max_batch_events: Option<u32>,
    /// Maximum encoded batch size. Defaults to 512 KiB.
    pub max_batch_bytes: Option<u64>,
    /// Maximum reply size. Defaults to 64 KiB.
    pub max_ack_bytes: Option<u64>,
    /// Maximum reply chunks. Defaults to 1000.
    pub max_ack_chunks: Option<u32>,
}

/// Validated headers, transport bounds and retry settings.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FetchPolicy {
    /// Normalized additional headers.
    pub headers: BTreeMap<String, String>,
    /// Request deadline including response reads.
    pub request_timeout_ms: u64,
    max_attempts: u32,
    base_delay_ms: u64,
    max_delay_ms: u64,
    max_batch_events: u32,
    max_batch_bytes: u64,
    max_ack_bytes: u64,
    max_ack_chunks: u32,
}

impl FetchOptions {
    /// Deliver to the given endpoint with the shared Fetch defaults.
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
            ..Self::default()
        }
    }

    /// Validate the parsed endpoint and resolve the shared delivery limits.
    pub fn resolve(self, scheme: &str, hostname: &str, credentials: bool) -> Result<FetchPolicy, DeliveryError> {
        let endpoint = json!({"protocol":format!("{scheme}:"),"hostname":hostname,"hasCredentials":credentials,
            "allowInsecureHttp":self.allow_insecure_http});
        let fields = serde_json::to_value(self)?;
        let options = policy("fetch.options", &Value::Null, &mut |op, arg| {
            let key = arg.get("key").and_then(Value::as_str).unwrap_or_default();
            Ok(match op {
                "endpoint" => endpoint.clone(),
                "headers" => fields.get("headers").cloned().unwrap_or_default(),
                _ => fields
                    .get(key)
                    .filter(|v| !v.is_null())
                    .or_else(|| arg.get("default"))
                    .cloned()
                    .unwrap_or_default(),
            })
        })
        .map_err(|e| DeliveryError::new(e.message))?;
        Ok(serde_json::from_value(options)?)
    }
}

impl FetchPolicy {
    /// Admit a batch before encoding the body for its first attempt.
    pub fn encode(&self, batch: &ObservationDeliveryBatch) -> Result<String, DeliveryError> {
        let count = batch.events.len().saturating_add(batch.run_records.len());
        let facts = json!({"count":count,"maxBatchEvents":self.max_batch_events});
        if check("fetch.admit", &facts) != true {
            return Err(DeliveryError::new("Observation batch is too large"));
        }
        Ok(serde_json::to_string(batch)?)
    }

    /// Check both bounds before appending a chunk to the acknowledgment buffer.
    pub fn exceeds_limit(&self, bytes: usize, chunks: u64) -> bool {
        let facts = json!({"bytes":bytes,"chunks":chunks,"maxAckBytes":self.max_ack_bytes,
            "maxAckChunks":self.max_ack_chunks});
        check("fetch.limit", &facts) == true
    }

    /// Determine whether to read, retry, accept or reject this response.
    pub fn response(status: u16, endpoint: &str, url: &str) -> Value {
        check(
            "fetch.response",
            &json!({"status":status,"endpoint":endpoint,"url":url}),
        )
    }

    /// Run the shared retry loop with network, timer, date and entropy effects.
    pub async fn deliver<F>(
        &self,
        batch: &ObservationDeliveryBatch,
        body: &str,
        perform: impl Fn(&'static str, Value) -> F,
    ) -> Result<ExportAck, DeliveryError>
    where
        F: Future<Output = Result<Value, HostError>>,
    {
        let input = json!({"id":batch.id,"body":body,"maxAttempts":self.max_attempts,
            "maxBatchBytes":self.max_batch_bytes,"baseDelayMs":self.base_delay_ms,"maxDelayMs":self.max_delay_ms});
        let receipt = send_with(&input, perform).await?;
        if receipt.get("accepted") == Some(&Value::Bool(true)) {
            return Ok(batch.acknowledge());
        }
        let mut error = DeliveryError::new("Observation delivery rejected");
        error.retryable = receipt.get("retryable") == Some(&Value::Bool(true));
        Err(error)
    }
}

fn check(operation: &str, input: &Value) -> Value {
    policy(operation, input, &mut |_, _| Ok(Value::Null)).unwrap_or_default()
}
