use super::call;
use crate::io::{
    AbortSignal, Host,
    bridge::policy::{Effect, Fault},
};
use serde_json::{Value, json};

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Activation<T> {
    pub(crate) source: T,
    pub(crate) id: T,
    pub(crate) load_reason: crate::run_engine::agent::HookLoadReason,
}

pub(crate) fn activation<T>(source: T, id: T) -> Activation<T> {
    Activation {
        source,
        id,
        load_reason: crate::run_engine::agent::HookLoadReason::SkillActivated,
    }
}

pub fn policy(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "hookLifecycleDrivePlan" => {
            let enabled = |name| input.get(name) == Some(&Value::Bool(true));
            Ok(json!(if enabled("attached") {
                "attached"
            } else if enabled("configured") {
                "standalone"
            } else {
                "direct"
            }))
        }
        "hookLifecycleEnd" => end(input, host),
        "hookLifecycleOpen" => super::session_options::require_open(input == &Value::Bool(true)).map(|()| Value::Null),
        "hookLifecycleScope" => {
            if host("available", Value::Null)? == Value::Bool(true) {
                let peer = host("role", Value::Null)?.as_str() == Some("peer");
                return host("create", json!(peer));
            }
            Ok(Value::Null)
        }
        "hookLifecycleOptions" => {
            if input.get("common") != Some(&Value::Bool(true)) {
                return host("local", Value::Null);
            }
            host("merge", Value::Null)
        }
        _ => Err(Fault::new("TypeError", "Unknown hook lifecycle operation")),
    }
}

fn end(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let reason = input.as_str().unwrap_or_default();
    if reason == "close" {
        host("close", Value::Null)?;
    }
    let discard = reason != "error";
    host("captureInbox", json!(discard))?;
    if host("takeIdentity", Value::Null)? != Value::Bool(true) {
        if discard {
            host("discard", Value::Null)?;
        }
        return host("currentEnding", Value::Null);
    }
    host("reset", json!(discard))?;
    host("fireEnd", json!(discard))
}

struct Lifecycle<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
}

impl<H: Host> Lifecycle<'_, H> {
    async fn call(&self, effect: &str, payload: Value) -> Result<Value, Value> {
        call(self.host, self.signal, effect, payload).await
    }

    async fn fact(&self, effect: &str) -> Result<bool, Value> {
        Ok(self.call(effect, Value::Null).await? == Value::Bool(true))
    }

    async fn sequence(&self, effects: &[&str]) -> Result<Value, Value> {
        let mut result = Value::Null;
        for effect in effects {
            result = self.call(effect, Value::Null).await?;
        }
        Ok(result)
    }

    async fn begin(&self) -> Result<Value, Value> {
        if !self.fact("ready").await? {
            return Ok(Value::Null);
        }
        self.sequence(&["checkAbort", "assertOpen"]).await?;
        if self.fact("first").await? {
            self.sequence(&["track", "start", "assertRunning"]).await?;
            if self.fact("hasSystem").await? {
                self.call("systemLoaded", Value::Null).await?;
            }
        }
        self.sequence(&["assertRunning", "switch"]).await?;
        if self.fact("hasOverlay").await? {
            self.call("overlayLoaded", Value::Null).await?;
        }
        self.call("assertRunning", Value::Null).await?;
        self.begin_worker().await
    }

    async fn begin_worker(&self) -> Result<Value, Value> {
        if !self.fact("isWorker").await? {
            return Ok(Value::Null);
        }
        let output = self.call("workerStart", Value::Null).await?;
        self.call("assertRunning", Value::Null).await?;
        if output.get("decision").and_then(Value::as_str) == Some("block") {
            let reason = output
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("subagent start blocked by hook");
            return self.call("stop", json!(reason)).await;
        }
        Ok(Value::Null)
    }

    async fn switch_model(&self, input: &Value) -> Result<Value, Value> {
        let previous = input.get("previous").unwrap_or(&Value::Null);
        let next = input.get("next").unwrap_or(&Value::Null);
        if previous.is_null() || previous == next {
            return self.call("commit", Value::Null).await;
        }
        let model = json!({
            "fromModel": previous.get("model"), "toModel": next.get("model"),
            "fromProvider": previous.get("provider"), "toProvider": next.get("provider"),
        });
        let output = self.call("pre", model.clone()).await?;
        self.call("assertRunning", Value::Null).await?;
        if output.get("decision").and_then(Value::as_str) == Some("deny") {
            let display = |model: &Value| {
                let field = |key| model.get(key).and_then(Value::as_str).unwrap_or_default();
                format!("{}/{}", field("provider"), field("model"))
            };
            let default = format!(
                "Lifecycle hook denied model switch from '{}' to '{}'",
                display(previous),
                display(next)
            );
            let reason = output.get("reason").and_then(Value::as_str).unwrap_or(&default);
            return self.call("deny", json!(reason)).await;
        }
        self.call("commit", Value::Null).await?;
        self.call("post", model).await?;
        self.call("assertRunning", Value::Null).await
    }

    async fn skills(&self) -> Result<Value, Value> {
        let skills = self.call("list", Value::Null).await?;
        for skill in skills.as_array().into_iter().flatten() {
            if self.call("claim", skill.get("id").cloned().unwrap_or_default()).await? != Value::Bool(true) {
                continue;
            }
            self.call("emit", json!(activation(skill.get("source"), skill.get("id"))))
                .await?;
            self.call("assertRunning", Value::Null).await?;
        }
        Ok(Value::Null)
    }

    async fn task(&self, input: &Value) -> Result<Value, Value> {
        let event = match input.get("action").and_then(Value::as_str) {
            Some("create") => "TaskCreated",
            Some("complete") => "TaskCompleted",
            _ => return Ok(Value::Null),
        };
        if !self.fact("available").await? {
            return Ok(Value::Null);
        }
        let result = self.call("emit", json!(event)).await?;
        self.call("assertRunning", Value::Null).await?;
        if result.get("decision").and_then(Value::as_str) == Some("block") {
            let reason = result
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("task mutation blocked by hook");
            return self.call("block", json!(reason)).await;
        }
        Ok(Value::Null)
    }

    async fn finish(&self, input: &Value) -> Result<Value, Value> {
        if !self.fact("available").await? {
            return Ok(Value::Null);
        }
        let flag = |key| input.get(key) == Some(&Value::Bool(true));
        if flag("threw") {
            let _ = self.call("finishWorker", Value::Null).await;
        }
        if flag("failed") || flag("oneShot") {
            let reason = if flag("failed") { "error" } else { "close" };
            let _ = self.call("end", json!(reason)).await;
        }
        Ok(Value::Null)
    }

    async fn drive(&self, standalone: bool) -> Result<Value, Value> {
        let engagement = async {
            if standalone {
                self.call("begin", Value::Null).await?;
            }
            self.call("drive", Value::Null).await
        };
        let result = engagement.await;
        let failed = if result.is_err() {
            !self.fact("abort").await?
        } else {
            self.fact("failed").await?
        };
        let result = if result.is_err() {
            self.drive_failure(failed).await.and(result)
        } else {
            result
        };
        if standalone {
            let ended = self.call("end", json!(failed)).await;
            self.call("discard", Value::Null).await?;
            ended?;
        }
        result
    }

    async fn drive_failure(&self, failed: bool) -> Result<Value, Value> {
        self.call("finishWorker", Value::Null).await?;
        if !failed {
            return Ok(Value::Null);
        }
        let error = self.call("classify", Value::Null).await?;
        let code = error
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or("TURN_RUNTIME_ERROR");
        if matches!(code, "LIFECYCLE_HOOK_STOP" | "LIFECYCLE_MODEL_SWITCH_DENIED") {
            return Ok(Value::Null);
        }
        let reason = json!({"kind": "error", "failure": {"code": code, "message": error.get("message")}});
        self.call("notify", json!({"error": error, "reason": reason})).await
    }

    async fn standalone(&self) -> Result<Value, Value> {
        self.call("start", Value::Null).await?;
        if self.fact("hasSystem").await? {
            self.call("systemLoaded", Value::Null).await?;
        }
        self.sequence(&["assertRunning", "switch", "inspect"]).await
    }
}

pub async fn run(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    let runner = Lifecycle { host, signal };
    match input.get("operation").and_then(Value::as_str) {
        Some("hookLifecycleDrive") => runner.drive(input.get("standalone") == Some(&Value::Bool(true))).await,
        Some("hookLifecycleBegin") => runner.begin().await,
        Some("hookLifecycleSwitch") => runner.switch_model(input).await,
        Some("hookLifecycleSkills") => runner.skills().await,
        Some("hookLifecycleTask") => runner.task(input).await,
        Some("hookLifecycleFinish") => runner.finish(input).await,
        Some("hookLifecycleStandalone") => runner.standalone().await,
        Some("hookLifecycleInspect") if runner.fact("available").await? => {
            runner.sequence(&["inspect", "capture"]).await
        }
        _ => Ok(Value::Null),
    }
}
