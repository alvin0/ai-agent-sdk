//! Managed worker handoff, settlement, and queue admission.

use crate::io::{
    AbortSignal, Host, Value,
    bridge::{BridgeTask, SyncEffects, callback_error, policy::Effect, policy::Fault},
};
use serde_json::json;

struct Worker<'a, H> {
    host: &'a H,
    signal: AbortSignal,
}

impl<H: Host> Worker<'_, H> {
    async fn call(&self, name: &str, value: Value) -> Result<Value, Value> {
        self.host.call(name, value, &self.signal).await.map_err(callback_error)
    }

    async fn step(&self, name: &str) -> Result<(), Value> {
        self.call(name, Value::Null).await.map(|_| ())
    }

    async fn reportable(&self) -> Result<bool, Value> {
        Ok(self.call("reportable", Value::Null).await? == true)
    }

    async fn handoff(&self) -> Result<(), Value> {
        let launch = async {
            self.step("deliverDependencies").await?;
            self.step("begin").await
        };
        if launch.await.is_err() && self.reportable().await? {
            let message = self.call("errorMessage", Value::Null).await?;
            let message = message.as_str().unwrap_or_default();
            self.call("handoffFailed", json!(format!("dependency handoff failed: {message}")))
                .await?;
            self.step("notify").await?;
            self.step("settle").await?;
            self.step("release").await?;
        }
        Ok(())
    }

    async fn follow(&self) -> Result<(), Value> {
        let watch = async {
            self.step("awaitRun").await?;
            if self.reportable().await? {
                self.record_response().await?;
                self.step("notify").await?;
            }
            Ok(())
        };
        if let Err(error) = watch.await
            && self.reportable().await?
        {
            self.call("runFailed", error).await?;
            self.step("notify").await?;
        }
        Ok(())
    }

    async fn record_response(&self) -> Result<(), Value> {
        let failure = if self.call("deadline", Value::Null).await? == true {
            let duration = self.call("duration", Value::Null).await?;
            json!(deadline_message(duration.as_str().unwrap_or("undefined")))
        } else {
            self.call("failure", Value::Null).await?
        };
        let result = if failure.is_null() {
            json!({ "completed": true, "partial": false })
        } else {
            let partial = self.call("partial", Value::Null).await? == true;
            json!({ "message": failure, "completed": false, "partial": partial })
        };
        self.call("recordResponse", result).await.map(|_| ())
    }

    async fn spawn(&self) -> Result<(), Value> {
        let setup = async {
            self.step("define").await?;
            self.step("sessionOptions").await?;
            self.step("register").await?;
            self.step("deliver").await?;
            self.step("objective").await?;
            if self.call("held", Value::Null).await? != true {
                self.step("startWorker").await?;
            }
            self.step("accepted").await
        };
        if let Err(error) = setup.await {
            if self.call("spawnFailed", error.clone()).await? == true {
                self.step("release").await?;
            }
            return Err(error);
        }
        Ok(())
    }
}

pub async fn run(host: &impl Host, operation: &str) -> Result<Value, Value> {
    if let Some(mode) = operation.strip_prefix("batch-") {
        return super::batch_task::run(host, mode == "join").await;
    }
    if operation.starts_with('{') {
        let plan = serde_json::from_str(operation).map_err(|e| json!({"message":e.to_string()}))?;
        return super::input_task::run(host, &plan).await;
    }
    let worker = Worker {
        host,
        signal: AbortSignal::default(),
    };
    match operation {
        "collaborationJoin" => return super::managed_collaboration::join(host, false).await,
        "collaborationQuiet" => return super::managed_collaboration::join(host, true).await,
        "settlementFlush" => return super::managed_settlements::publish(host).await,
        "settlementNotify" => return super::managed_settlements::notify(host).await,
        "close" => return super::managed_close::run(host).await,
        "start" => {
            let result = worker.handoff().await;
            worker.step("clearDependencies").await?;
            result?;
        }
        "follow" => {
            let result = worker.follow().await;
            worker.step("settle").await?;
            worker.step("release").await?;
            result?;
        }
        "spawn" => {
            let result = worker.spawn().await;
            worker.step("finishPreparing").await?;
            worker.step("drain").await?;
            result?;
        }
        _ => return Err(json!({ "message": "Unknown managed worker operation" })),
    }
    Ok(Value::Null)
}

pub fn task(operation: String, sync: SyncEffects) -> BridgeTask {
    BridgeTask::new(sync, |host, _| async move { run(&host, &operation).await })
}

pub(super) fn drain_queue(host: &mut Effect<'_>) -> Result<Value, Fault> {
    while host("open", Value::Null)? == true {
        let id = host("shift", Value::Null)?;
        if !id.as_f64().is_some_and(|id| id >= 0.0) {
            break;
        }
        host("start", id)?;
    }
    Ok(Value::Null)
}

pub(super) fn failure(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let message = match input.get("kind").and_then(Value::as_str) {
        Some("error") => return host("message", Value::Null),
        Some("max-tokens") => "the model stopped at its output limit",
        Some("usage-unavailable") => "the provider reported no usage for a billed call",
        Some("aborted") => "the run was aborted",
        Some("budget-exhausted") if host("completed", Value::Null)? == false => {
            let budget = host("budget", Value::Null)?;
            return Ok(json!(format!(
                "the run stopped at its {} limit before completing the task",
                budget.as_str().unwrap_or_default()
            )));
        }
        _ if input.get("requireText") == Some(&Value::Bool(true)) && host("blank", Value::Null)? == true => {
            "it produced no answer"
        }
        _ => return Ok(Value::Null),
    };
    Ok(json!(message))
}

pub(super) fn rejected(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if host("deadline", Value::Null)? == true {
        return deadline(host);
    }
    match host("name", Value::Null)?.as_str() {
        Some("TimeoutError") => deadline(host),
        Some("AbortError") => Ok(json!("its work was cancelled before it finished")),
        _ => host("message", Value::Null),
    }
}

pub(super) fn deadline(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let duration = host("duration", Value::Null)?;
    let ms = duration.as_str().unwrap_or("undefined");
    Ok(json!(deadline_message(ms)))
}

pub(super) fn start_worker(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if host("starting", Value::Null)? == true
        || host("status", Value::Null)? != "pending"
        || host("closing", Value::Null)? == true
        || host("aborted", Value::Null)? == true
    {
        return Ok(json!(false));
    }
    host("admit", Value::Null)?;
    Ok(json!(true))
}

pub(crate) fn deadline_message(ms: &str) -> String {
    format!(
        "it ran past its {ms}ms deadline without finishing. Narrow the task, or split it, before delegating it again"
    )
}

pub(super) fn failure_status(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let status = if host("deadline", Value::Null)? == true {
        "timeout"
    } else if host("aborted", Value::Null)? == true {
        "cancelled"
    } else {
        "failed"
    };
    Ok(json!(status))
}
