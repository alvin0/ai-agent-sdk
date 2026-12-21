//! Close a managed worker within one shared cancellation and settlement deadline.

use crate::io::{AbortSignal, Host, Value, bridge::callback_error};
use futures_util::future::{Either, select};
use serde_json::json;

struct Close<'a, H> {
    host: &'a H,
    signal: AbortSignal,
}

impl<H: Host> Close<'_, H> {
    async fn call(&self, name: &str, value: Value) -> Result<Value, Value> {
        self.host.call(name, value, &self.signal).await.map_err(callback_error)
    }

    async fn step(&self, name: &str) -> Result<(), Value> {
        self.call(name, Value::Null).await.map(|_| ())
    }

    async fn await_stop(&self, duration: u64, pending: bool) -> Result<(), Value> {
        let deadline = std::pin::pin!(self.host.sleep(duration, &self.signal));
        let cancel = std::pin::pin!(self.step("cancel"));
        let remaining = match select(cancel, deadline).await {
            Either::Left((_, remaining)) => Some(remaining),
            Either::Right(_) => None,
        };
        if pending {
            return Ok(());
        }
        if self.call("running", Value::Null).await? == false {
            self.step("settle").await?;
        }
        if let Some(remaining) = remaining {
            let _ = select(std::pin::pin!(self.step("wait")), remaining).await;
        }
        Ok(())
    }
}

pub(super) async fn run(host: &impl Host) -> Result<Value, Value> {
    let close = Close {
        host,
        signal: AbortSignal::default(),
    };
    let initial = close.call("begin", Value::Null).await?;
    let previous = initial.get("status").cloned().unwrap_or(Value::Null);
    let pending = previous == "pending";
    close
        .await_stop(
            initial.get("timeout").and_then(Value::as_u64).unwrap_or_default(),
            pending,
        )
        .await?;
    close
        .call(
            "publish",
            json!({ "pending": pending, "cancelled": pending || previous == "running" }),
        )
        .await?;
    let draining = close.call("draining", Value::Null).await? == true;
    if draining {
        close.step("retainUntilIdle").await?;
    }
    close.step("detach").await?;
    close.step("releaseDependents").await?;
    if !draining {
        close.step("closeSession").await?;
    }
    Ok(previous)
}
