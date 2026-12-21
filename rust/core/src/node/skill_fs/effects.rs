use super::{delimiter, normalize};
use crate::io::{
    AbortSignal, Host, Value,
    bridge::{PolicyResult, callback_error, policy_fault},
};
use crate::node::{field, put};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;

pub(super) struct Fs<'a, H> {
    pub host: &'a H,
    pub signal: &'a AbortSignal,
}

impl<H: Host> Fs<'_, H> {
    pub async fn call(&self, name: &str, input: Value) -> PolicyResult {
        self.host.call(name, input, self.signal).await.map_err(callback_error)
    }

    pub async fn path(&self, operation: &str, paths: Value) -> PolicyResult {
        self.call(operation, paths).await
    }

    pub async fn io(&self, event: Value) {
        let signal = crate::io::AbortController::new().signal();
        let _ = self.host.call("node.skill.io", event, &signal).await;
    }

    pub async fn ordered(&self, values: Vec<Value>, key: &str, reverse: bool) -> Result<Vec<Value>, Value> {
        let labels: Vec<_> = values.iter().map(|value| field(value, key)).collect();
        let result = self
            .call("node.skill.order", json!({ "labels": labels, "reverse": reverse }))
            .await?;
        Ok(result
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .filter_map(|index| usize::try_from(index).ok())
            .filter_map(|index| values.get(index).cloned())
            .collect())
    }

    pub async fn entries(&self, path: &str, limit: usize, label: &str) -> Result<Vec<Value>, Value> {
        if limit == 0 {
            return Err(policy_fault("RangeError", format!("{label} exceeds its entry limit")));
        }
        let result = self
            .call("node.skill.entries", json!({ "path": path, "limit": limit + 1 }))
            .await?;
        let mut values = result.as_array().cloned().unwrap_or_default();
        if values.len() > limit {
            return Err(policy_fault("RangeError", format!("{label} exceeds {limit} entries")));
        }
        Ok(std::mem::take(&mut values))
    }

    pub async fn read(&self, path: &str, request: Read<'_>) -> PolicyResult {
        let handle = self.call("node.skill.open", json!(path)).await?;
        let mut bytes = Vec::new();
        let mut total = 0;
        let result = self.read_chunks(&handle, &request, (&mut bytes, &mut total)).await;
        let cleanup = crate::io::AbortController::new().signal();
        let _ = self.host.call("node.skill.close", handle, &cleanup).await;
        let mut event = json!({ "phase": request.phase, "operation": "read", "path": path, "bytesRead": total });
        if let Some(id) = request.skill {
            put(&mut event, "skillId", json!(id));
        }
        self.io(event).await;
        result
    }

    async fn read_chunks(
        &self,
        handle: &Value,
        request: &Read<'_>,
        (bytes, total): (&mut Vec<u8>, &mut usize),
    ) -> PolicyResult {
        loop {
            let remaining = request.limit.saturating_sub(*total);
            if request.front && remaining == 0 {
                break;
            }
            let size = if request.front { remaining.min(8192) } else { 8192 };
            let chunk = self
                .call(
                    "node.skill.chunk",
                    json!({ "handle": handle, "offset": total, "size": size }),
                )
                .await?;
            let chunk = STANDARD
                .decode(chunk.as_str().unwrap_or_default())
                .map_err(|error| policy_fault("Error", error.to_string()))?;
            *total += chunk.len();
            if *total > request.limit {
                return Err(policy_fault(
                    "RangeError",
                    format!("{} exceeds {} bytes", request.label, request.limit),
                ));
            }
            if chunk.is_empty() {
                break;
            }
            bytes.extend(chunk);
            if request.front
                && let Some(header) = delimiter(&normalize(&String::from_utf8_lossy(bytes)))
            {
                return Ok(json!(header));
            }
        }
        if request.front {
            return Err(policy_fault(
                "RangeError",
                format!(
                    "{} front matter is missing its closing delimiter within {} bytes",
                    request.label, request.limit,
                ),
            ));
        }
        Ok(json!(normalize(&String::from_utf8_lossy(bytes))))
    }
}

pub(super) struct Read<'a> {
    pub phase: &'a str,
    pub skill: Option<&'a str>,
    pub label: &'a str,
    pub limit: usize,
    pub front: bool,
}

pub(super) fn missing(error: &Value) -> bool {
    field(error, "code") == "ENOENT"
}
