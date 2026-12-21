use crate::io::bridge::{PolicyResult, policy_fault};
use crate::lifecycle::{RuntimeLeaseState, RuntimeLifecycle, RuntimeStatus};
use serde_json::{Value, json};

use super::facade_constants::RUNTIME_OPERATION_KINDS;

pub(super) fn report(input: &Value) -> Value {
    let entries = input.get("entries").and_then(Value::as_array);
    let reason = input.get("reason");
    let operations: Vec<_> = RUNTIME_OPERATION_KINDS
        .iter()
        .map(|kind| {
            let mut active = 0;
            let mut aborted = 0;
            let mut settled = 0;
            for entry in entries
                .into_iter()
                .flatten()
                .filter(|entry| entry.get(0).and_then(Value::as_str) == Some(kind))
            {
                active += 1;
                aborted += usize::from(entry.get(1) == Some(&Value::Bool(true)));
                settled += usize::from(entry.get(2) == Some(&Value::Bool(true)));
            }
            json!({
                "kind": kind, "activeAtClose": active, "aborted": aborted,
                "settled": settled, "unsettled": active - settled,
            })
        })
        .collect();
    let runs = operations.first();
    json!({"quiescenceEnd": reason, "deadlineReached": reason.is_some_and(|reason| reason == "timeout"),
        "activeRunsAtClose": runs.and_then(|run| run.get("activeAtClose")),
        "abortedRuns": runs.and_then(|run| run.get("aborted")),
        "unsettledRuns": runs.and_then(|run| run.get("unsettled")),
        "operations": operations,
    })
}

pub(super) fn runtime(input: &Value) -> PolicyResult {
    let snapshot = input.get(1).and_then(Value::as_u64).unwrap_or_default();
    runtime_transition(
        input.get(0).and_then(Value::as_str).unwrap_or_default(),
        snapshot,
        input.get(2) == Some(&Value::Bool(true)),
        input.get(3) == Some(&Value::Bool(true)),
    )
    .map(|(snapshot, result)| json!([snapshot, result]))
    .ok_or_else(|| policy_fault("Error", "Unknown runtime lifecycle transition"))
}

pub(crate) fn runtime_transition(
    method: &str,
    snapshot: u64,
    caller_aborted: bool,
    all_settled: bool,
) -> Option<(u32, u32)> {
    let mut lifecycle = RuntimeLifecycle::default();
    if snapshot & 3 != 0 {
        lifecycle.start_close();
    }
    if snapshot & 4 != 0 {
        lifecycle.complete_quiescence();
    }
    if snapshot & 3 == 2 {
        lifecycle.finish_close();
    }
    let mut quiesced = u32::from(snapshot & 4 != 0) * 4;
    let result = match method {
        "startClose" => {
            lifecycle.start_close();
            0
        }
        "completeQuiescence" => {
            lifecycle.complete_quiescence();
            quiesced = 4;
            0
        }
        "finishClose" => lifecycle.finish_close() as u32,
        "quiescenceDecision" => lifecycle.quiescence_decision(caller_aborted, all_settled) as u32,
        "status" => lifecycle.status() as u32,
        _ => return None,
    };
    let status = match lifecycle.status() {
        RuntimeStatus::Active => 0,
        RuntimeStatus::Closing => 1,
        RuntimeStatus::Closed => 2,
    };
    Some((status | quiesced, result))
}

pub(super) fn lease(input: &Value) -> PolicyResult {
    lease_transition(
        input.get(0).and_then(Value::as_str).unwrap_or_default(),
        input.get(1).and_then(Value::as_u64).unwrap_or_default(),
    )
    .map(|(state, result)| json!([state, result]))
    .ok_or_else(|| policy_fault("Error", "Unknown runtime lease transition"))
}

pub(crate) fn lease_transition(method: &str, snapshot: u64) -> Option<(u32, bool)> {
    let mut lease = match snapshot {
        1 => RuntimeLeaseState::Sealed,
        2 => RuntimeLeaseState::Settled,
        _ => RuntimeLeaseState::Open,
    };
    let result = match method {
        "isOpen" => lease.is_open(),
        "isSettled" => lease.is_settled(),
        "seal" => lease.seal(),
        "settle" => lease.settle(),
        "completeIfOpen" => lease.complete_if_open(),
        _ => return None,
    };
    let state = match lease {
        RuntimeLeaseState::Open => 0,
        RuntimeLeaseState::Sealed => 1,
        RuntimeLeaseState::Settled => 2,
    };
    Some((state, result))
}
