//! Admission and publication of one slot in a scheduled tool batch.

use super::{call, schedule_policy};
use crate::{
    io::{
        AbortSignal, Host,
        bridge::{BridgeTask, SyncEffects},
    },
    tool::result,
};
use serde_json::{Value, json};

pub(super) struct Slot<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
    duration: &'a Value,
    step_duration: &'a Value,
    teardown_ms: u64,
}

impl<H: Host> Slot<'_, H> {
    pub(super) async fn effect(&self, name: &str, value: Value) -> Result<Value, Value> {
        call(self.host, name, value, self.signal).await
    }

    pub(super) async fn run(&self, name: &str) -> Result<Value, Value> {
        self.effect(name, Value::Null).await
    }

    pub(super) async fn yes(&self, name: &str) -> Result<bool, Value> {
        Ok(self.run(name).await? == true)
    }

    async fn fail(&self, message: &str, code: &str) -> Result<Value, Value> {
        self.effect("result", result::failure(&json!(message), &json!(code)))
            .await
    }

    async fn cancelled(&self, duration: &Value, dispatch: bool) -> Result<Value, Value> {
        let deadline = self.yes("deadlineAborted").await?;
        self.effect(
            if dispatch { "dispatchCancelled" } else { "result" },
            schedule_policy::cancellation(deadline, duration),
        )
        .await
    }

    async fn decline(&self, reason: &Value) -> Result<Value, Value> {
        self.effect("decline", schedule_policy::decline(reason)).await
    }

    async fn before_dispatch(&self) -> Result<Value, Value> {
        self.fail(
            "the call was cancelled before it started",
            "TOOL_ABORTED_BEFORE_DISPATCH",
        )
        .await
    }

    async fn start(&self) -> Result<Value, Value> {
        self.run("open").await?;
        if self.yes("callerAborted").await? {
            return self.before_dispatch().await;
        }
        if self.yes("aborted").await? {
            return self.cancelled(self.duration, true).await;
        }
        let restriction = self.run("restrict").await?;
        if !restriction.is_null() {
            return self.decline(&restriction).await;
        }
        if self.yes("recover").await? {
            return Ok(Value::Null);
        }
        self.admit().await
    }

    async fn admit(&self) -> Result<Value, Value> {
        let facts = self.run("preflight").await?;
        let exempt = truth(&facts, "exempt");
        if !exempt {
            let reason = self.run("declineReason").await?;
            if !reason.is_null() {
                return self.decline(&reason).await;
            }
        }
        if truth(&facts, "program") && (exempt || !truth(&facts, "exclusive")) {
            return self
                .fail(
                    "this program tool must be exclusive and must not be budget-exempt",
                    super::program_constants::CONFIGURATION,
                )
                .await;
        }
        if self.effect("reserve", json!(exempt)).await? != true {
            return self.decline(&self.run("budgetStop").await?).await;
        }
        let result = self.dispatch().await;
        self.run("release").await?;
        result
    }

    async fn dispatch(&self) -> Result<Value, Value> {
        if self.yes("callerAborted").await? {
            return self.before_dispatch().await;
        }
        match self.stage("authorization").await? {
            Stage::Cancelled => return self.cancelled(self.step_duration, true).await,
            Stage::Ready(value) if value == false => return Ok(Value::Null),
            Stage::Ready(_) => {}
        }
        if let Err(error) = self.stage("checkpoint").await {
            return self.effect("checkpointFailure", error).await;
        }
        if self.yes("aborted").await? {
            return self.cancelled(self.step_duration, true).await;
        }
        self.run("launch").await
    }

    pub(super) async fn stage(&self, stage: &'static str) -> Result<Stage, Value> {
        self.effect("beginStage", json!(stage)).await?;
        match self.run("awaitStage").await {
            Ok(value) => Ok(Stage::Ready(value)),
            Err(error) => {
                if !self.yes("aborted").await? {
                    return Err(error);
                }
                if !self.settle().await? {
                    self.effect("teardown", json!({ "stage": stage, "error": error }))
                        .await?;
                }
                Ok(Stage::Cancelled)
            }
        }
    }

    async fn settle(&self) -> Result<bool, Value> {
        use futures_util::{
            future::{Either, select},
            pin_mut,
        };
        let settlement = self.run("settleStage");
        let timer = self.host.sleep(self.teardown_ms, self.signal);
        pin_mut!(settlement, timer);
        match select(settlement, timer).await {
            Either::Left((result, _)) => result.map(|_| true),
            Either::Right((_, _)) => Ok(false),
        }
    }

    async fn commit_result(&self) -> Result<Value, Value> {
        if let Stage::Cancelled = self.stage("execution").await? {
            self.cancelled(&Value::Null, false).await?;
        }
        self.run("closeProgram").await?;
        if self.yes("hasAuthorization").await? && matches!(self.stage("finalization").await?, Stage::Cancelled) {
            self.cancelled(&Value::Null, false).await?;
        }
        self.run("render").await?;
        self.effect("bound", json!(true)).await?;
        self.run("snapshot").await
    }

    async fn commit(&self) -> Result<Value, Value> {
        let fatal = if let Err(error) = self.commit_result().await {
            let fatal = self.effect("renderFailure", error.clone()).await? == true;
            // A failed operation can be an uncooperative callback. Bound its error without spill I/O.
            let _ = self.effect("bound", json!(false)).await;
            self.run("snapshot").await?;
            fatal.then_some(error)
        } else {
            None
        };
        if let Err(error) = self.run("publish").await {
            let _ = self.effect("publishFailure", error.clone()).await;
            return Err(error);
        }
        self.run("endSpan").await?;
        self.run("appendContext").await?;
        if let Some(error) = fatal {
            return Err(error);
        }
        self.run("summary").await
    }
}

pub(super) enum Stage {
    Ready(Value),
    Cancelled,
}

fn truth(value: &Value, key: &str) -> bool {
    value.get(key).is_some_and(|value| value == true)
}

pub(super) fn context<'a, H: Host>(host: &'a H, input: &'a Value, signal: &'a AbortSignal) -> Slot<'a, H> {
    let teardown_ms = input
        .get("teardown")
        .and_then(Value::as_u64)
        .filter(|ms| *ms <= 2_147_483_647)
        .unwrap_or(1);
    Slot {
        host,
        signal,
        teardown_ms,
        duration: input.get("duration").unwrap_or(&Value::Null),
        step_duration: input.get("stepDuration").unwrap_or(&Value::Null),
    }
}

pub async fn run(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, Value> {
    let slot = context(host, input, signal);
    if truth(input, "commit") {
        return slot.commit().await;
    }
    slot.start().await?;
    if truth(input, "exclusive") {
        return slot.commit().await;
    }
    Ok(Value::Null)
}

pub fn task(input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    let config = crate::js_json_utf16::from_host(input)?;
    Ok(BridgeTask::new(sync, move |host, signal| async move {
        run(&host, &config, &signal).await
    }))
}
