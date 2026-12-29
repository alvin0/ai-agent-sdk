use crate::io::bridge::{PolicyEffect, PolicyResult, callback_error, policy_fault};
use crate::io::{AbortSignal, Host};
use serde_json::{Value, json};

pub(super) fn preflight(host: &mut PolicyEffect<'_>) -> PolicyResult {
    for step in [
        "abort",
        "providerIdentities",
        "exporterIdentities",
        "generationMethods",
        "embeddingMethods",
        "exporterMethods",
    ] {
        host(step, Value::Null)?;
    }
    Ok(Value::Null)
}

/// Numbers of registered components at the end of the drain.
#[derive(serde::Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ClosePlan {
    teams: u32,
    sessions: u32,
    providers: u32,
}

/// Close owned components in reverse order under a shared deadline.
pub async fn close(host: &impl Host, signal: &AbortSignal) -> PolicyResult {
    let ends = step(host, signal, "quiescence", Value::Null).await?;
    step(host, signal, "disposeEmbeddings", Value::Null).await?;
    let rows = step(host, signal, "closingComponents", Value::Null).await?;
    let plan = order(rows)?;
    for index in plan.teams {
        step(host, signal, "closeTeam", json!(index)).await?;
    }
    if plan.sessions {
        step(host, signal, "closeSessions", Value::Null).await?;
    }
    for index in plan.providers {
        let clock = step(host, signal, "closeClock", Value::Null).await?;
        let expired = expired(&clock);
        let action = if expired { "providerTimedOut" } else { "closeProvider" };
        step(host, signal, action, json!(index)).await?;
    }
    for name in [
        "observationDeadline",
        "flushObservation",
        "sealObservation",
        "closeExporters",
        "finishClose",
    ] {
        step(host, signal, name, Value::Null).await?;
    }
    Ok(ends)
}

pub async fn startup(host: &impl Host, signal: &AbortSignal) -> PolicyResult {
    let status = step(host, signal, "activate", Value::Null).await?;
    let failure = if status.is_null() {
        let status = step(host, signal, "ready", Value::Null).await?;
        if status.is_null() {
            let admission = step(host, signal, "startupAdmission", Value::Null).await?;
            let Some(failure) = admit(&admission) else {
                return Ok(Value::Null);
            };
            failure
        } else {
            status
        }
    } else {
        status
    };
    let count = step(host, signal, "beginRollback", Value::Null)
        .await?
        .as_u64()
        .unwrap_or_default();
    let mut cleanup = failure
        .get("cleanup")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for index in rollback(count) {
        cleanup.push(step(host, signal, "rollbackProvider", json!(index)).await?);
    }
    let exporters = step(host, signal, "rollbackExporters", Value::Null).await?;
    cleanup.extend(exporters.as_array().into_iter().flatten().cloned());
    let mut failure = failure
        .as_object()
        .cloned()
        .ok_or_else(|| policy_fault("Error", "Invalid startup report"))?;
    failure.insert("cleanup".into(), json!(cleanup));
    Err(Value::Object(failure))
}

fn deadline_reached(samples: &Value, now: usize, deadline: usize) -> bool {
    samples
        .get(now)
        .and_then(Value::as_f64)
        .zip(samples.get(deadline).and_then(Value::as_f64))
        .is_some_and(|(now, deadline)| now >= deadline)
}

async fn step(host: &impl Host, signal: &AbortSignal, kind: &str, payload: Value) -> PolicyResult {
    host.call("composition", json!([kind, payload]), signal)
        .await
        .map_err(callback_error)
}

#[derive(serde::Serialize)]
pub(super) struct CloseOrder {
    teams: Vec<u32>,
    sessions: bool,
    providers: Vec<u32>,
}

fn reverse(count: u32) -> Vec<u32> {
    (0..count).rev().collect()
}

pub(super) fn order(rows: Value) -> Result<CloseOrder, Value> {
    let plan: ClosePlan =
        serde_json::from_value(rows).map_err(|_| policy_fault("TypeError", "Invalid closing components"))?;
    Ok(CloseOrder {
        teams: reverse(plan.teams),
        sessions: plan.sessions != 0,
        providers: reverse(plan.providers),
    })
}

pub(super) fn expired(clock: &Value) -> bool {
    deadline_reached(clock, 0, 1)
}

pub(super) fn rollback(count: u64) -> impl Iterator<Item = u64> {
    (0..count).rev()
}

pub(super) fn admit(admission: &Value) -> Option<Value> {
    if admission.get(0) == Some(&Value::Bool(true)) {
        Some(json!({"failureCode":"CAPABILITY_STARTUP_ABORTED","stage":"activation","reason":"aborted"}))
    } else if deadline_reached(admission, 1, 2) {
        Some(json!({"failureCode":"CAPABILITY_STARTUP_TIMEOUT","stage":"activation","reason":"timed-out"}))
    } else {
        None
    }
}
