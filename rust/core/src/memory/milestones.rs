use crate::io::{
    AbortSignal, Host,
    bridge::{PolicyResult, callback_error},
};
use serde_json::{Value, json};

use super::{budget::worth_compacting, optimizer_policy};

pub async fn project(host: &impl Host, count: usize) -> PolicyResult {
    let run = Projection {
        host,
        signal: AbortSignal::default(),
    };
    for slot in 0..count {
        if !run.apply(slot).await? {
            break;
        }
    }
    let count = run.call("completedCount", Value::Null).await?;
    for slot in (0..count.as_u64().unwrap_or_default()).rev() {
        if run.call("matches", json!(slot)).await? == true {
            run.call("replace", json!(slot)).await?;
        } else {
            run.call("invalidate", json!(slot)).await?;
        }
    }
    Ok(Value::Null)
}

struct Projection<'a, H> {
    host: &'a H,
    signal: AbortSignal,
}

impl<H: Host> Projection<'_, H> {
    async fn call(&self, name: &str, data: Value) -> PolicyResult {
        self.host.call(name, data, &self.signal).await.map_err(callback_error)
    }

    async fn apply(&self, slot: usize) -> Result<bool, Value> {
        let selection = self.call("selection", json!(slot)).await?;
        let targets = optimizer_policy::targets(&selection);
        if targets.is_null() || self.call("balance", targets.clone()).await? != true {
            self.call("skipped", Value::Null).await?;
            return Ok(true);
        }
        let description = self.call("description", Value::Null).await?;
        let id = text(&description, "id");
        let summary = text(&description, "summary");
        let text = format!("[Completed {id}: {summary}]");
        let saved = self.call("stage", json!(text)).await?.as_f64().unwrap_or_default();
        if !worthwhile(saved, &description) || self.call("hasArchive", Value::Null).await? != true {
            self.call("skipped", Value::Null).await?;
            return Ok(true);
        }
        let archived = self.call("archive", Value::Null).await.is_ok();
        if self.call("disposed", Value::Null).await? == true {
            return Ok(false);
        }
        self.call("assertSignal", Value::Null).await?;
        if archived {
            self.call("publish", targets).await?;
        } else {
            self.call("skipped", Value::Null).await?;
        }
        Ok(true)
    }
}

fn worthwhile(saved: f64, description: &Value) -> bool {
    let number = |field| description.get(field).and_then(Value::as_f64).unwrap_or_default();
    let rate = description
        .get("historyTokenCost")
        .and_then(Value::as_f64)
        .unwrap_or(1.0);
    saved > 0.0 && worth_compacting(saved, number("compactionCost"), number("remainingTurns"), rate)
}

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value.get(field).and_then(Value::as_str).unwrap_or_default()
}
