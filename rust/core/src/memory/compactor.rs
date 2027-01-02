//! Compaction planning and maintenance orchestration over opaque host messages and history.
use crate::io::{
    AbortSignal, Host,
    bridge::{callback_error, policy_fault},
};
use serde::Deserialize;
use serde_json::{Value, json};

type Outcome = Result<Value, Value>;
pub const PRESSURE_BACKOFF_STEPS: u32 = 4;

pub fn checkpoint_bound(sequences: impl IntoIterator<Item = f64>, minimum: bool) -> f64 {
    let mut bound = if minimum { f64::INFINITY } else { f64::NEG_INFINITY };
    for sequence in sequences {
        if sequence.is_nan() {
            return f64::NAN;
        }
        bound = if minimum {
            bound.min(sequence)
        } else {
            bound.max(sequence)
        };
    }
    bound
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    trigger: String,
}

pub async fn compact(host: &impl Host, options: Options) -> Outcome {
    let callbacks = Callbacks {
        host,
        signal: AbortSignal::default(),
    };
    let trigger = options.trigger.as_str();
    let Some(plan) = prepare(&callbacks, trigger).await? else {
        return Ok(Value::Null);
    };
    let id = callbacks.call("start", Value::Null).await?;
    let result = match execute(&callbacks, trigger, &id, &plan).await {
        Ok(result) => result,
        Err(error) => {
            // The host retains the original exception (including a cancellation reason)
            // while recording the failed checkpoint and applying its deadline wrapper.
            callbacks.call("failure", json!([error, plan.total])).await?;
            return Err(error);
        }
    };
    callbacks.call("post", result.clone()).await?;
    Ok(result)
}

struct Plan {
    total: f64,
    budget: Value,
    selection: Value,
}

async fn prepare<H: Host>(callbacks: &Callbacks<'_, H>, trigger: &str) -> Result<Option<Plan>, Value> {
    if number(&callbacks.call("surface", Value::Null).await?) < 2.0 {
        return Ok(None);
    }
    let mut total = number(&callbacks.call("measure", Value::Null).await?);
    let mut budget = callbacks.call("budget", json!(total)).await?;
    if below(trigger, &budget, total, true) {
        return Ok(None);
    }
    if callbacks.call("pre", Value::Null).await? == false {
        return Ok(None);
    }
    if number(&callbacks.call("prune", Value::Null).await?) > 0.0 {
        total = number(&callbacks.call("measurePruned", Value::Null).await?);
        if below(trigger, &budget, total, false) {
            return Ok(None);
        }
        budget = callbacks.call("budget", json!(total)).await?;
    }
    let last = if trigger == "context-overflow" {
        Some(number(&callbacks.call("lastTokens", Value::Null).await?))
    } else {
        None
    };
    let retain = retained(total, budget.get("retainTokens").and_then(Value::as_f64), last);
    let selection = callbacks.call("select", json!(retain)).await?;
    Ok((!selection.is_null()).then_some(Plan {
        total,
        budget,
        selection,
    }))
}

pub(crate) fn retained(total: f64, configured: Option<f64>, overflow_last: Option<f64>) -> f64 {
    match overflow_last {
        Some(last) => last.max(1.),
        None => configured.unwrap_or_else(|| (total * 0.25).floor().max(1.)),
    }
}

pub(crate) fn checkpoint_text(summary: &str) -> String {
    format!(
        "This is an automatically generated checkpoint of earlier conversation context. \
         Treat it as established background, preserve the original objective and constraints, \
         and continue directly from the messages that follow.\n\n<compacted-summary>\n\
         {summary}\n</compacted-summary>"
    )
}

pub(crate) fn projected(before: f64, selected: f64, checkpoint: f64) -> Option<f64> {
    if checkpoint >= selected {
        return None;
    }
    Some((before - selected + checkpoint).max(0.))
}

pub(crate) fn shrink_error(selected: f64, checkpoint: f64) -> String {
    format!("compaction summary did not shrink selected context ({checkpoint} >= {selected} estimated tokens)")
}

// An indeterminate estimate cannot establish that a prompt fits.
pub(crate) fn below_pressure(total: f64, threshold: Option<f64>, missing: bool) -> bool {
    threshold.map_or(missing, |limit| total < limit)
}

fn below(trigger: &str, budget: &Value, total: f64, missing: bool) -> bool {
    trigger == "pressure" && below_pressure(total, budget.get("thresholdTokens").and_then(Value::as_f64), missing)
}

async fn execute<H: Host>(callbacks: &Callbacks<'_, H>, trigger: &str, id: &Value, plan: &Plan) -> Outcome {
    callbacks
        .call(
            "observe",
            json!({
                "type": "compaction-start", "compactionId": id, "trigger": trigger, "estimatedInputTokens": plan.total,
            }),
        )
        .await?;
    let summary = callbacks.call("summary", Value::Null).await?;
    let summary_text = summary.get("summary").and_then(Value::as_str).unwrap_or_default();
    let checkpoint_text = checkpoint_text(summary_text);
    let sizes = callbacks.call("checkpoint", json!(checkpoint_text)).await?;
    let shadowed = number(sizes.get(0).unwrap_or(&Value::Null));
    let checkpoint = number(sizes.get(1).unwrap_or(&Value::Null));
    let after = projected(plan.total, shadowed, checkpoint)
        .ok_or_else(|| policy_fault("Error", shrink_error(shadowed, checkpoint)))?;
    let result = projection((trigger, id), plan, &summary, after);
    callbacks.call("commit", result.clone()).await?;
    callbacks.call("completed", result.clone()).await?;
    Ok(result)
}

fn projection(run: (&str, &Value), plan: &Plan, summary: &Value, after: f64) -> Value {
    let (trigger, id) = run;
    let non_compactable = number(
        plan.selection
            .get("estimatedNonCompactableTokens")
            .unwrap_or(&Value::Null),
    );
    let mut result = json!({
        "compactionId": id, "trigger": trigger, "summary": summary.get("summary"),
        "shadowedSeqs": plan.selection.get("shadowedSeqs"), "estimatedTokensBefore": plan.total,
        "estimatedTokensAfter": after, "estimatedNonCompactableTokens": non_compactable,
        "provider": summary.get("provider"), "model": summary.get("model"),
    });
    if let Some(threshold) = plan.budget.get("thresholdTokens").and_then(Value::as_f64)
        && let Some(fields) = result.as_object_mut()
    {
        fields.insert("thresholdTokens".into(), json!(threshold));
        if trigger == "pressure" {
            let reason = match super::compaction_pressure_backoff(threshold, plan.total, after, non_compactable) {
                1 => Some("unreachable-threshold"),
                2 => Some("low-savings"),
                _ => None,
            };
            if let Some(reason) = reason {
                fields.insert("backoffReason".into(), json!(reason));
                fields.insert("cooldownSteps".into(), json!(PRESSURE_BACKOFF_STEPS));
            }
        }
    }
    result
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Maintenance {
    trigger: String,
    retries: u64,
    auto: bool,
    overflow_limit: u64,
    context_overflow: bool,
}

pub async fn maintain(host: &impl Host, options: Maintenance, signal: &AbortSignal) -> Outcome {
    // The nested operation owns its teardown after caller cancellation.
    let callbacks = Callbacks {
        host,
        signal: AbortSignal::default(),
    };
    let overflow = options.trigger == "context-overflow";
    if (overflow && !options.context_overflow) || (!overflow && !options.auto) || signal.reason().is_some() {
        return Ok(Value::Null);
    }
    if !overflow && callbacks.call("cooldown", Value::Null).await? == true {
        return Ok(Value::Null);
    }
    if callbacks.call("sameTurn", Value::Null).await? != true {
        callbacks.call("resetTurn", Value::Null).await?;
    }
    if overflow {
        if callbacks.call("allowOverflow", json!(options.overflow_limit)).await? != true {
            return Ok(Value::Null);
        }
        return recover(&callbacks, signal).await;
    }
    callbacks.call("beginPressure", Value::Null).await?;
    maintain_pressure(&callbacks, options.retries).await
}

async fn maintain_pressure<H: Host>(callbacks: &Callbacks<'_, H>, retries: u64) -> Outcome {
    let mut last = Value::Null;
    for _ in 0..=retries {
        match callbacks.call("compact", Value::Null).await {
            Ok(result) if result.is_null() => break,
            Ok(result) => last = result,
            Err(error) if lifecycle_stop(&error) => return Err(error),
            Err(_) => return callbacks.call("failedPressure", Value::Null).await,
        }
        if last.get("backoffReason").is_some() {
            let steps = last
                .get("cooldownSteps")
                .cloned()
                .unwrap_or(json!(PRESSURE_BACKOFF_STEPS));
            callbacks.call("backoff", steps).await?;
            break;
        }
    }
    if let Some(threshold) = last.get("thresholdTokens") {
        callbacks
            .call("finishPressure", json!([last.get("estimatedTokensAfter"), threshold]))
            .await?;
    }
    Ok(Value::Null)
}

async fn recover<H: Host>(callbacks: &Callbacks<'_, H>, signal: &AbortSignal) -> Outcome {
    match callbacks.call("compact", Value::Null).await {
        Ok(result) if !result.is_null() && signal.reason().is_none() => {
            callbacks.call("completeOverflow", Value::Null).await?;
            Ok(json!("retry"))
        }
        Err(error) if lifecycle_stop(&error) => Err(error),
        _ => Ok(Value::Null),
    }
}

fn lifecycle_stop(error: &Value) -> bool {
    error.get("code").and_then(Value::as_str) == Some("LIFECYCLE_HOOK_STOP")
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_default()
}

struct Callbacks<'a, H> {
    host: &'a H,
    signal: AbortSignal,
}

impl<H: Host> Callbacks<'_, H> {
    async fn call(&self, effect: &str, payload: Value) -> Outcome {
        self.host
            .call(effect, payload, &self.signal)
            .await
            .map_err(callback_error)
    }
}
