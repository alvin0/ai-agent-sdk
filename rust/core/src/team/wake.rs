//! Local wake sequencing. Sessions and original run events are owned by the host.

use crate::io::{
    AbortSignal, Host, Value,
    bridge::{BridgeTask, SyncEffects, callback_error},
};
use serde_json::json;

pub async fn run(host: &impl Host, caller: &AbortSignal) -> Result<Value, Value> {
    let effects = AbortSignal::default();
    let wake = Wake {
        host,
        caller,
        effects: &effects,
    };
    let mut cancellation_reported = false;
    if let Err(error) = wake.drive(&mut cancellation_reported).await {
        if !caller.is_aborted() {
            return Err(error);
        }
        wake.call("cancelRemaining", json!(cancellation_reported)).await?;
    }
    Ok(Value::Null)
}

struct Wake<'a, H> {
    host: &'a H,
    caller: &'a AbortSignal,
    effects: &'a AbortSignal,
}

impl<H: Host> Wake<'_, H> {
    async fn call(&self, name: &str, value: Value) -> Result<Value, Value> {
        self.host.call(name, value, self.effects).await.map_err(callback_error)
    }

    async fn fact(&self, name: &str) -> Result<bool, Value> {
        Ok(self.call(name, Value::Null).await?.as_bool().unwrap_or(false))
    }

    async fn drive(&self, cancellation_reported: &mut bool) -> Result<(), Value> {
        while self.fact("pending").await? {
            if let Some(reason) = self.caller.reason() {
                return Err(reason);
            }
            while self.fact("waitForStart").await? {}
            self.call("waitForIdle", Value::Null).await?;
            if self.fact("held").await? {
                continue;
            }
            let through = self.call("requested", Value::Null).await?;
            if self.fact("answered").await? {
                self.call("recordAnswered", through).await?;
                continue;
            }
            self.call("emitStart", Value::Null).await?;
            *cancellation_reported |= self.wake_once(through).await?;
        }
        Ok(())
    }

    async fn wake_once(&self, through: Value) -> Result<bool, Value> {
        let run = self.call("runPending", Value::Null).await;
        if self.caller.is_aborted() {
            self.cancel_one(through, run.is_err()).await?;
            return Ok(true);
        }
        let outcome = match run {
            Ok(_) => self.settle(through.clone()).await,
            Err(error) => Err(error),
        };
        if let Err(error) = outcome {
            if self.caller.is_aborted() {
                self.cancel_one(through, true).await?;
                return Ok(true);
            }
            if !self.fact("running").await? {
                self.call("recordError", json!({ "through": through, "error": error }))
                    .await?;
            }
        }
        Ok(false)
    }

    async fn cancel_one(&self, through: Value, clear_error: bool) -> Result<(), Value> {
        self.call("cancelOne", json!({ "through": through, "clearError": clear_error }))
            .await
            .map(|_| ())
    }

    async fn settle(&self, through: Value) -> Result<(), Value> {
        let failed = self.call("recordResponse", through).await?.as_bool().unwrap_or(false);
        self.call(if failed { "emitError" } else { "emitEnd" }, Value::Null)
            .await?;
        self.call("publishTerminal", Value::Null).await?;
        Ok(())
    }
}

pub fn task(sync: SyncEffects) -> BridgeTask {
    BridgeTask::new(sync, |host, caller| async move { run(&host, &caller).await })
}
