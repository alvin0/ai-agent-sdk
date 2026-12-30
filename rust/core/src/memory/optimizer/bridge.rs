//! Carry optimizer effects through the portable binding host.
use super::{Candidate, Metric, Port, Record, Request, Stored};
use crate::io::{AbortSignal, Host, bridge::callback_error};
use serde_json::{Value, json};

type Output = Result<Value, Value>;

/// Prepare positional patches for the messages collected by the binding.
pub async fn project(host: &impl Host, request: Request, signal: &AbortSignal) -> Output {
    let port = Bridge { host, signal };
    let mut patches = Vec::new();
    for (index, item) in request.observations.iter().enumerate() {
        if let Some(text) = request.policy.project(&port, item).await? {
            patches.push(json!([index, text]));
        }
    }
    Ok(json!(patches))
}

struct Bridge<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
}

impl<H: Host> Bridge<'_, H> {
    async fn call(&self, effect: &str, input: Value) -> Output {
        self.signal
            .race(self.host.call(effect, input, self.signal))
            .await
            .map_err(callback_error)
    }
}

impl<H: Host> Port for Bridge<'_, H> {
    type Error = Value;
    type Log = Value;

    fn bytes(text: &str) -> usize {
        crate::js_json_utf16::text_size(text).1
    }

    fn prefix(text: &str, limit: usize) -> String {
        super::wire_prefix(text, limit)
    }

    async fn read(&self, key: &str) -> Result<(Option<Stored<Value>>, usize), Value> {
        let state = self.call("optimizer.readState", json!(key)).await?;
        let stored = state
            .get("record")
            .cloned()
            .and_then(|row| serde_json::from_value(row).ok());
        let count = state.get("size").and_then(Value::as_u64).unwrap_or_default();
        Ok((stored, usize::try_from(count).unwrap_or(usize::MAX)))
    }

    async fn log(&self, item: &Candidate) -> Result<Option<Value>, Value> {
        let log = self
            .call("optimizer.identifyLog", json!([item.tool_name, item.text]))
            .await?;
        Ok((!log.is_null()).then_some(log))
    }

    async fn save(&self, item: &Candidate) -> Option<Record> {
        let record = self
            .call("optimizer.save", json!([item.text, item.tool_name, item.call_id]))
            .await
            .ok()?;
        if self.signal.reason().is_some() {
            return None;
        }
        serde_json::from_value(record).ok()
    }

    async fn retained(&self, locator: &str) -> bool {
        self.call("optimizer.retained", json!(locator)).await == Ok(Value::Bool(true))
    }

    async fn reduce(&self, text: &str, log: &Value) -> Result<Option<String>, Value> {
        let output = self.call("optimizer.reduce", json!([text, log])).await?;
        Ok(output.as_str().map(str::to_owned))
    }

    async fn persist(&self, key: &str, record: &Stored<Value>) -> Result<(), Value> {
        self.call("optimizer.storeState", json!([key, record])).await.map(drop)
    }

    async fn metric(&self, metric: Metric) -> Result<(), Value> {
        let name = match metric {
            Metric::Packed => "packedObservations",
            Metric::Rejected => "rejectedReductions",
            Metric::Verified => "verifiedReductions",
        };
        self.call("optimizer.metric", json!(name)).await.map(drop)
    }

    async fn lines(&self, text: &str) -> Result<Vec<u32>, Value> {
        let lines = self.call("optimizer.diagnosticLines", json!(text)).await?;
        Ok(lines
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| u32::try_from(n.as_u64()?).ok())
            .collect())
    }
}
