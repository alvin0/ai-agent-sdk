//! A bounded single-origin observation sink.
use super::{DeliveryError, ExportAck, ObservationDeliveryBatch, ObservationExporter};
pub use crate::core::observability::companion::FetchOptions;
use crate::core::{io::HostError, observability::companion::FetchPolicy, provider_http::call::http_date_ms};
use reqwest::{Client, Response, Url};
use serde_json::{Value, json};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A reusable, redirect-free HTTP exporter. Retries reuse the batch id and bytes.
pub struct FetchObservationExporter {
    client: Client,
    endpoint: Url,
    policy: FetchPolicy,
}

impl FetchObservationExporter {
    /// Validate the endpoint and headers before constructing the HTTP client.
    pub fn new(options: FetchOptions) -> Result<Self, DeliveryError> {
        let endpoint = Url::parse(&options.endpoint).map_err(|_| DeliveryError::new("Invalid observation endpoint"))?;
        let credentials = !endpoint.username().is_empty() || endpoint.password().is_some();
        let policy = options.resolve(endpoint.scheme(), endpoint.host_str().unwrap_or_default(), credentials)?;
        Ok(Self {
            client: crate::client::new()?,
            endpoint,
            policy,
        })
    }

    async fn attempt(&self, id: &str, body: &str) -> Result<Value, reqwest::Error> {
        let mut request = self
            .client
            .post(self.endpoint.clone())
            .timeout(Duration::from_millis(self.policy.request_timeout_ms))
            .header("content-type", "application/json")
            .header("idempotency-key", id);
        for (key, value) in &self.policy.headers {
            request = request.header(key, value);
        }
        let response = request.body(body.to_owned()).send().await?;
        let status = response.status().as_u16();
        let kind = FetchPolicy::response(status, self.endpoint.as_str(), response.url().as_str());
        if kind == "read" {
            return self.read(response).await;
        }
        let retry = response.headers().get("retry-after").and_then(|v| v.to_str().ok());
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        Ok(json!({"kind":kind,"status":status,"retryAfter":retry,"now":now}))
    }

    async fn read(&self, mut response: Response) -> Result<Value, reqwest::Error> {
        let mut data = Vec::new();
        let mut chunks = 0u64;
        while let Some(chunk) = response.chunk().await? {
            chunks = chunks.saturating_add(1);
            if self
                .policy
                .exceeds_limit(data.len().saturating_add(chunk.len()), chunks)
            {
                return Ok(json!({"kind":"reject"}));
            }
            data.extend_from_slice(&chunk);
        }
        Ok(json!({"kind":"read","body":String::from_utf8_lossy(&data)}))
    }

    async fn perform(&self, (id, body): (&str, &str), operation: &str, input: Value) -> Result<Value, HostError> {
        match operation {
            "attempt" => Ok(self
                .attempt(id, body)
                .await
                .unwrap_or_else(|_| json!({"kind":"network"}))),
            "delay" => {
                let seconds = input.as_f64().unwrap_or_default() / 1000.0;
                tokio::time::sleep(Duration::try_from_secs_f64(seconds).unwrap_or_default()).await;
                Ok(Value::Null)
            }
            "random" => {
                let mut bytes = [0u8; 4];
                getrandom::fill(&mut bytes).map_err(|_| HostError::Other("cannot obtain jitter".into()))?;
                Ok(json!(f64::from(u32::from_le_bytes(bytes)) / 4294967296.0))
            }
            "parseDate" => Ok(json!(input.as_str().and_then(http_date_ms))),
            _ => Err(HostError::Other("unknown observation effect".into())),
        }
    }
}

impl ObservationExporter for FetchObservationExporter {
    async fn export(&self, batch: &ObservationDeliveryBatch) -> Result<ExportAck, DeliveryError> {
        let body = self.policy.encode(batch)?;
        self.policy
            .deliver(batch, &body, |kind, value| {
                self.perform((&batch.id, &body), kind, value)
            })
            .await
    }
}
