use super::call;
use crate::io::{
    AbortSignal, Host,
    bridge::policy::{Effect, Fault},
};
use crate::skill_activation::{SkillRestoreDecision, skill_restore_decision};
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
        skills.restore().await?;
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

    async fn restore(&self) -> Result<(), Value> {
        if self.call("hasCatalog", Value::Null).await? != Value::Bool(true) {
            if self.count > 0 {
                let id = self.call("agentId", Value::Null).await?;
                let id = id.as_str().unwrap_or_default();
                self.call(
                    "throw",
                    json!(format!(
                        "agent '{id}' cannot restore activated skills without skill sources"
                    )),
                )
                .await?;
            }
            return Ok(());
        }
        self.validate_owners().await?;
        self.call("discover", Value::Null).await?;
        self.restore_entries().await?;
        if self.count != 0 {
            self.call("clearPending", Value::Null).await?;
        }
        Ok(())
    }

    async fn validate_owners(&self) -> Result<(), Value> {
        for index in 0..self.count {
            if self.call("isReference", json!(index)).await? == Value::Bool(true) {
                self.call("validateOwner", json!(index)).await?;
            }
        }
        Ok(())
    }

    async fn restore_entries(&self) -> Result<(), Value> {
        for index in 0..self.count {
            if self.call("isReference", json!(index)).await? == Value::Bool(true) {
                self.call("restoreReference", json!(index)).await?;
            } else {
                self.restore_legacy(index).await?;
            }
        }
        Ok(())
    }

    async fn restore_legacy(&self, index: u64) -> Result<(), Value> {
        let facts = self.call("legacyFacts", json!(index)).await?;
        let id = facts.get("id").and_then(Value::as_str).unwrap_or_default();
        let fact = |key| facts.get(key).and_then(Value::as_bool).unwrap_or_default();
        let message = match skill_restore_decision(fact("available"), fact("owner"), fact("resource")) {
            SkillRestoreDecision::Restore => None,
            SkillRestoreDecision::Unavailable => Some("it is no longer available"),
            SkillRestoreDecision::OwnerChanged => Some("its provider or source changed"),
            SkillRestoreDecision::ResourceChanged => Some("its resource location changed"),
        };
        if let Some(message) = message {
            self.call(
                "throw",
                json!(format!("cannot restore activated skill '{id}'; {message}")),
            )
            .await?;
        }
        if self.call("activate", json!(index)).await? != Value::Bool(true) {
            self.call(
                "throw",
                json!(format!(
                    "cannot restore activated skill '{id}'; its definition is unavailable"
                )),
            )
            .await?;
        }
        Ok(())
    }
}
