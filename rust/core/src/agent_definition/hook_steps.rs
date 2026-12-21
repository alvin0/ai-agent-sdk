use super::call;
use crate::io::{
    AbortSignal, Host,
    bridge::policy::{Effect, Fault},
};
use serde_json::{Value, json};

pub fn policy(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "hookPendingPrompts" => pending_prompts(input, host),
        "hookPromptRewrite" => rewrite(input, host),
        "hookToolBefore" => Ok(tool_before(input)),
        "hookToolAfter" => Ok(tool_after(input)),
        "hookContinuation" => Ok(continuation(input)),
        "hookNotifications" => Ok(notification(input)),
        _ => Err(Fault::new("TypeError", "Unknown hook adapter operation")),
    }
}

fn pending_prompts(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let count = input.as_u64().unwrap_or_default();
    let mut start = 0;
    for index in (0..count).rev() {
        if host("answer", json!(index))? == Value::Bool(true) {
            start = index + 1;
            break;
        }
    }
    let mut selected = Vec::new();
    for index in start..count {
        if host("prompt", json!(index))? == Value::Bool(true) {
            selected.push(index);
        }
    }
    Ok(json!(selected))
}

fn rewrite(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let result = input.get("decision").and_then(Value::as_str);
    if result == Some("block") {
        let reason = input
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("user prompt blocked by hook");
        return host("block", json!(reason));
    }
    if input.get("updatedPrompt").is_none() {
        return Ok(Value::Null);
    }
    let count = host("count", Value::Null)?.as_u64().unwrap_or_default();
    let mut output = Vec::new();
    let mut inserted = false;
    for index in 0..count {
        let text = host("isText", json!(index))? == Value::Bool(true);
        if !text {
            output.push(json!(index));
        } else if !inserted {
            output.push(Value::Null);
            inserted = true;
        }
    }
    if !inserted {
        output.insert(0, Value::Null);
    }
    Ok(json!(output))
}

fn tool_before(input: &Value) -> Value {
    let decision = input.get("decision").and_then(Value::as_str);
    let reason = input.get("reason").and_then(Value::as_str);
    if decision == Some("deny") {
        return json!({"kind": "deny", "reason": reason.unwrap_or("tool denied by hook"), "by": "hook"});
    }
    if decision == Some("ask") && input.get("inner").and_then(Value::as_str) == Some("allow") {
        return reason.map_or_else(
            || json!({"kind": "ask"}),
            |reason| json!({"kind": "ask", "reason": reason}),
        );
    }
    Value::Null
}

fn tool_after(input: &Value) -> Value {
    if input.get("inner").and_then(Value::as_str) == Some("block") {
        return Value::Null;
    }
    if input.get("decision").and_then(Value::as_str) == Some("block") {
        let reason = input
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("tool result blocked by hook");
        return json!({"kind": "block", "feedback": [{"type": "text", "text": reason}]});
    }
    if input.get("replacement").and_then(Value::as_bool) == Some(true) {
        return json!({"kind": "replace"});
    }
    Value::Null
}

fn continuation(input: &Value) -> Value {
    let stop = input.get("stop").unwrap_or(&Value::Null);
    let worker = input.get("worker").unwrap_or(&Value::Null);
    for (event, result) in [("Stop", stop), ("SubagentStop", worker)] {
        if result.get("decision").and_then(Value::as_str) == Some("block") {
            let reason = result
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("A lifecycle hook requested more work.");
            return json!({"event": event, "reason": reason});
        }
    }
    Value::Null
}

fn notification(input: &Value) -> Value {
    match input.get("type").and_then(Value::as_str) {
        Some("user-input-request") => json!({"event": "Notification", "payload": {
            "notificationType": "user-input-requested", "message": "The agent requested user input",
        }}),
        Some("turn-end") => {
            let reason = input.get("reason").and_then(Value::as_str);
            if reason == Some("error") {
                return json!({"event": "StopFailure"});
            }
            if reason == Some("budget-exhausted") {
                let budget = input.get("budget").and_then(Value::as_str).unwrap_or_default();
                return json!({"event": "Notification", "payload": {
                    "notificationType": "budget-warning", "message": format!("Run budget exhausted: {budget}"),
                }});
            }
            Value::Null
        }
        _ => Value::Null,
    }
}

pub async fn step(host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
    for operation in [
        "position", "inspect", "refresh", "budget", "assert", "decide", "assert", "inspect", "abort",
    ] {
        call(host, signal, operation, Value::Null).await?;
    }
    if call(host, signal, "proceed", Value::Null).await? == Value::Bool(true) {
        call(host, signal, "flush", Value::Null).await?;
    }
    Ok(Value::Null)
}

struct Adapter<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
}

impl<H: Host> Adapter<'_, H> {
    async fn call(&self, effect: &str, payload: Value) -> Result<Value, Value> {
        call(self.host, self.signal, effect, payload).await
    }

    async fn fact(&self, effect: &str) -> Result<bool, Value> {
        Ok(self.call(effect, Value::Null).await? == Value::Bool(true))
    }

    async fn inspect(&self) -> Result<Value, Value> {
        if !self.fact("registered").await? {
            return Ok(Value::Null);
        }
        let count = self.call("count", Value::Null).await?.as_u64().unwrap_or_default();
        for index in 0..count {
            let changed = self.call("submit", json!(index)).await? == Value::Bool(true);
            let effect = if changed { "replace" } else { "mark" };
            self.call(effect, json!(index)).await?;
        }
        Ok(Value::Null)
    }

    async fn complete(&self, continuations: u64, limit: u64) -> Result<Value, Value> {
        if self.fact("user").await? || !self.fact("ready").await? {
            return Ok(Value::Null);
        }
        let active = json!(continuations > 0);
        let stop = self.call("stop", active.clone()).await?;
        let worker = self.call("worker", active).await?;
        self.call("observe", Value::Null).await?;
        self.call("assert", Value::Null).await?;
        if continuations >= limit {
            return Ok(Value::Null);
        }
        let next = continuation(&json!({ "stop": stop, "worker": worker }));
        if !next.is_null() {
            self.call("notify", next.clone()).await?;
            self.call("continue", next.get("reason").cloned().unwrap_or_default())
                .await?;
        }
        Ok(Value::Null)
    }

    async fn turn_end(&self, continuations: u64) -> Result<Value, Value> {
        self.call("user", Value::Null).await?;
        if self.fact("unobserved").await? && self.fact("ready").await? {
            self.call("stop", json!(continuations > 0)).await?;
            self.call("assert", Value::Null).await?;
        }
        Ok(Value::Null)
    }

    async fn tool_batch(&self) -> Result<Value, Value> {
        self.call("user", Value::Null).await?;
        let output = self.call("emit", Value::Null).await?;
        self.call("assert", Value::Null).await?;
        if output.get("decision").and_then(Value::as_str) == Some("block") {
            let reason = output
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("tool batch blocked by hook");
            self.call("block", json!(reason)).await?;
        }
        Ok(Value::Null)
    }

    async fn tool_pre(&self) -> Result<Value, Value> {
        let mut decision = self.call("emit", Value::Null).await?;
        self.call("assert", Value::Null).await?;
        let denied = tool_before(&decision);
        if !denied.is_null() {
            return Ok(denied);
        }
        if decision.get("updated").and_then(Value::as_bool) == Some(true) {
            self.call("replace", Value::Null).await?;
        }
        let inner = self.call("next", Value::Null).await?;
        if let Some(fields) = decision.as_object_mut() {
            fields.insert("inner".into(), inner);
        }
        Ok(tool_before(&decision))
    }

    async fn tool_permission(&self, approver: bool) -> Result<Value, Value> {
        let decision = self.call("emit", Value::Null).await?;
        self.call("assert", Value::Null).await?;
        if approver && decision.is_null() {
            self.call("pending", Value::Null).await?;
            self.call("assert", Value::Null).await?;
        }
        Ok(Value::Null)
    }

    async fn tool_post(&self, failed: bool) -> Result<Value, Value> {
        let inner = self.call("next", Value::Null).await?;
        if failed {
            self.call("failed", Value::Null).await?;
            self.call("assert", Value::Null).await?;
            return Ok(Value::Null);
        }
        let mut decision = self.call("emit", Value::Null).await?;
        self.call("assert", Value::Null).await?;
        if let Some(fields) = decision.as_object_mut() {
            fields.insert("inner".into(), inner);
        }
        Ok(tool_after(&decision))
    }
}

pub async fn run(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    let adapter = Adapter { host, signal };
    let number = |key| input.get(key).and_then(Value::as_u64).unwrap_or_default();
    match input.get("operation").and_then(Value::as_str) {
        Some("hookAdapterToolPre") => adapter.tool_pre().await,
        Some("hookAdapterToolPermission") => {
            adapter
                .tool_permission(input.get("approver").and_then(Value::as_bool).unwrap_or_default())
                .await
        }
        Some("hookAdapterToolPost") => {
            adapter
                .tool_post(input.get("failed").and_then(Value::as_bool).unwrap_or_default())
                .await
        }
        Some("hookAdapterInspect") => adapter.inspect().await,
        Some("hookAdapterComplete") => adapter.complete(number("continuations"), number("limit")).await,
        Some("hookAdapterTurnEnd") => adapter.turn_end(number("continuations")).await,
        Some("hookAdapterToolBatch") => adapter.tool_batch().await,
        _ => Ok(Value::Null),
    }
}
