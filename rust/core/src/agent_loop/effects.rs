use crate::io::{
    AbortSignal, Host,
    bridge::{callback_error, policy_fault},
};
use serde_json::{Value, json};

pub(super) struct Effects<'a, H> {
    pub host: &'a H,
    pub signal: AbortSignal,
}

impl<H: Host> Effects<'_, H> {
    pub async fn call(&self, name: &str, value: Value) -> Result<Value, Value> {
        self.host.call(name, value, &self.signal).await.map_err(callback_error)
    }

    pub async fn get(&self, name: &str) -> Result<Value, Value> {
        self.call(name, Value::Null).await
    }

    pub async fn flag(&self, name: &str) -> Result<bool, Value> {
        self.get(name).await.map(|value| value == true)
    }
}

async fn continuation<H: Host>(fx: &Effects<'_, H>, input: &Value) -> Result<Value, Value> {
    let before = fx.get("entries").await?;
    let decision = fx.get("hook").await?;
    if fx.flag("aborted").await? {
        return Ok(json!("end"));
    }
    if decision == "yield" {
        return Ok(json!("yield"));
    }
    if input != true {
        return Ok(json!("end"));
    }
    if decision == "continue" {
        let len = fx.get("length").await?.as_u64().ok_or_else(invalid_continuation)?;
        for index in 0..len {
            if fx.call("valid", json!(index)).await? != true {
                return Err(invalid_continuation());
            }
        }
        fx.get("append").await?;
    }
    let after = fx.get("entries").await?;
    let advanced = after.as_u64().unwrap_or_default() > before.as_u64().unwrap_or_default();
    Ok(json!(if advanced || fx.flag("deliver").await? {
        "continue"
    } else {
        "end"
    }))
}

fn invalid_continuation() -> Value {
    policy_fault("TypeError", "Turn continuation requires app-sourced user messages")
}

async fn prepare_completion<H: Host>(fx: &Effects<'_, H>) -> Result<(), Value> {
    if !fx.flag("hasReason").await? {
        let reason = if fx.flag("aborted").await? {
            json!({ "kind": "aborted" })
        } else {
            json!({ "kind": "budget-exhausted", "budget": "steps", "forcedFinalAnswer": false })
        };
        fx.call("setReason", reason).await?;
    }
    fx.get("preserve").await?;
    if fx.flag("completionOwn").await? || !fx.flag("usageRows").await? {
        fx.get("candidate").await?;
    }
    Ok(())
}

async fn completion<H: Host>(fx: &Effects<'_, H>) -> Result<Value, Value> {
    prepare_completion(fx).await?;
    if !fx.flag("canContinue").await? || !fx.flag("completionHook").await? {
        return Ok(json!("end"));
    }
    if !fx.flag("hasCandidate").await? {
        fx.get("candidate").await?;
    }
    let action = fx.get("continue").await?;
    if action == "continue" {
        fx.call("setReason", Value::Null).await?;
    }
    Ok(action)
}

use crate::execution::policy::{RoundDecision, RoundFacts, RoundFinish};

async fn round_decision<H: Host>(fx: &Effects<'_, H>) -> Result<Value, Value> {
    let policy = async || {
        let facts = fx.get("facts").await?;
        let flag = |key| facts.get(key) == Some(&Value::Bool(true));
        Ok::<_, Value>(
            RoundFacts {
                finish: match facts.get("finish").and_then(Value::as_str) {
                    Some("aborted") => RoundFinish::Aborted,
                    Some("error") => RoundFinish::Error,
                    Some("max-tokens") => RoundFinish::MaxTokens,
                    _ => RoundFinish::Other,
                },
                aborted: flag("aborted"),
                usage_required: flag("usageRequired"),
                has_usage_stop: flag("hasUsageStop"),
                has_calls: flag("hasCalls"),
                has_tools: flag("hasTools"),
                usage_unavailable: flag("usageUnavailable"),
                dedicated_final: flag("dedicatedFinal"),
            }
            .decide(),
        )
    };
    if fx.flag("failed").await? && policy().await? == RoundDecision::Retry {
        return fx.get("retry").await;
    }
    fx.get("commit").await?;
    match policy().await? {
        RoundDecision::Finalize => fx.get("finalize").await,
        action @ (RoundDecision::Completed | RoundDecision::Dispatch) => {
            // Reading the policy after commit also observes reentrant callbacks.
            fx.get("warn").await?;
            Ok(json!(action as u8))
        }
        action => Ok(json!(action as u8)),
    }
}

pub async fn run(host: &impl Host, operation: &str, input: &Value) -> Result<Value, Value> {
    let fx = Effects {
        host,
        signal: AbortSignal::default(),
    };
    match operation {
        "turnContinuation" => continuation(&fx, input).await,
        "turnCompletion" => completion(&fx).await,
        "turnRoundDecision" => round_decision(&fx).await,
        _ => Err(policy_fault("TypeError", "Unknown turn effects task")),
    }
}
