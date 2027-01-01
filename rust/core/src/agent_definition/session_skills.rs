use super::call;
use crate::io::{
    AbortSignal, Host,
    bridge::policy::{Effect, Fault},
};
use crate::skill::prepare::{Legacy, Port};
use serde_json::{Value, json};

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn capture(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let count = input.get("count").and_then(Value::as_u64).unwrap_or_default();
    for index in 0..count {
        let reference = host("isReference", json!(index))? == Value::Bool(true);
        let operation = if reference { "captureReference" } else { "captureLegacy" };
        host(operation, json!(index))?;
    }
    for index in 0..count {
        if host("isCapturedReference", json!(index))? != Value::Bool(true) {
            continue;
        }
        if input.get("hasCatalog") != Some(&Value::Bool(true)) {
            return Err(Fault::new(
                "SKILL_REFERENCE_INVALID",
                "Persisted skill reference has no matching provider",
            ));
        }
        host("validateOwner", json!(index))?;
    }
    Ok(Value::Null)
}

struct Skills<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
    count: u64,
}

pub async fn prepare(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    let skills = Skills {
        host,
        signal,
        count: input.get("count").and_then(Value::as_u64).unwrap_or_default(),
    };
    skills.call("begin", Value::Null).await?;
    let operation = async {
        skills.prepare().await?;
        skills.call("finish", json!("success")).await
    };
    match operation.await {
        Ok(result) => Ok(result),
        Err(error) => {
            skills.call("clearActivations", Value::Null).await?;
            let aborted = skills.call("aborted", Value::Null).await? == Value::Bool(true);
            let status = if aborted { "aborted" } else { "error" };
            skills
                .call("finishFailure", json!({"error": error, "status": status}))
                .await?;
            Err(error)
        }
    }
}

impl<H: Host> Skills<'_, H> {
    async fn call(&self, name: &str, payload: Value) -> Result<Value, Value> {
        call(self.host, self.signal, name, payload).await
    }
}
impl<H: Host> Port for Skills<'_, H> {
    type Error = Value;
    fn count(&self) -> u64 {
        self.count
    }
    async fn catalog(&self) -> Result<bool, Value> {
        Ok(self.call("hasCatalog", Value::Null).await? == Value::Bool(true))
    }
    async fn agent(&self) -> Result<String, Value> {
        Ok(self
            .call("agentId", Value::Null)
            .await?
            .as_str()
            .unwrap_or_default()
            .to_owned())
    }
    async fn reference(&self, index: u64) -> Result<bool, Value> {
        Ok(self.call("isReference", json!(index)).await? == Value::Bool(true))
    }
    async fn validate(&self, index: u64) -> Result<(), Value> {
        self.call("validateOwner", json!(index)).await.map(drop)
    }
    async fn discover(&self) -> Result<(), Value> {
        self.call("discover", Value::Null).await.map(drop)
    }
    async fn restore(&self, index: u64) -> Result<(), Value> {
        self.call("restoreReference", json!(index)).await.map(drop)
    }
    async fn facts(&self, index: u64) -> Result<Legacy, Value> {
        let facts = self.call("legacyFacts", json!(index)).await?;
        let fact = |key| facts.get(key).and_then(Value::as_bool).unwrap_or_default();
        Ok(Legacy {
            id: facts.get("id").and_then(Value::as_str).unwrap_or_default().to_owned(),
            available: fact("available"),
            owner: fact("owner"),
            resource: fact("resource"),
        })
    }
    async fn activate(&self, index: u64) -> Result<bool, Value> {
        Ok(self.call("activate", json!(index)).await? == Value::Bool(true))
    }
    async fn clear(&self) -> Result<(), Value> {
        self.call("clearPending", Value::Null).await.map(drop)
    }
    async fn reject(&self, message: String) -> Result<(), Value> {
        self.call("throw", Value::String(message)).await.map(drop)
    }
}
