use crate::lifecycle::{FinishClose, QuiescenceDecision, RuntimeLeaseState, RuntimeLifecycle, RuntimeStatus};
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

/// Advance a compact runtime snapshot. The low byte is the next snapshot,
/// the high byte the verdict. Neither the gate nor a lease needs a foreign handle.
pub fn runtime_transition(snapshot: u32, event: u32, aborted: bool, settled: bool) -> u32 {
    let mut gate = RuntimeLifecycle::default();
    if snapshot & 3 != 0 {
        gate.start_close();
    }
    if snapshot & 4 != 0 {
        gate.complete_quiescence();
    }
    if snapshot & 3 == 2 {
        gate.finish_close();
    }
    let mut flags = snapshot & 4;
    let verdict = match event {
        0 => status(gate.status()),
        1 => {
            gate.start_close();
            0
        }
        2 => match gate.quiescence_decision(aborted, settled) {
            QuiescenceDecision::Wait => 0,
            QuiescenceDecision::Settled => 1,
            QuiescenceDecision::CallerAbort => 2,
        },
        3 => {
            gate.complete_quiescence();
            flags = 4;
            0
        }
        4 => match gate.finish_close() {
            FinishClose::NotQuiesced => 0,
            FinishClose::Transitioned => 1,
            FinishClose::AlreadyClosed => 2,
        },
        _ => return u32::MAX,
    };
    status(gate.status()) | flags | (verdict << 8)
}

const fn status(value: RuntimeStatus) -> u32 {
    match value {
        RuntimeStatus::Active => 0,
        RuntimeStatus::Closing => 1,
        RuntimeStatus::Closed => 2,
    }
}

/// Advance a lease snapshot with the same result layout as the admission gate.
pub const fn lease_transition(snapshot: u32, event: u32) -> u32 {
    let mut lease = match snapshot {
        1 => RuntimeLeaseState::Sealed,
        2 => RuntimeLeaseState::Settled,
        _ => RuntimeLeaseState::Open,
    };
    let granted = match event {
        0 => lease.is_open(),
        1 => lease.is_settled(),
        2 => lease.seal(),
        3 => lease.settle(),
        _ => return u32::MAX,
    };
    let state = match lease {
        RuntimeLeaseState::Open => 0,
        RuntimeLeaseState::Sealed => 1,
        RuntimeLeaseState::Settled => 2,
    };
    if granted { state | 256 } else { state }
}

#[cfg(test)]
mod tests {
    use super::{lease_transition, runtime_transition};

    #[test]
    fn scalar_gate_preserves_abort_priority_and_final_close() {
        let closing = runtime_transition(0, 1, false, false);
        assert_eq!(runtime_transition(closing, 4, false, false), closing);
        assert_eq!(runtime_transition(closing, 2, true, true) >> 8, 2);
        let ready = runtime_transition(closing, 3, false, false);
        let closed = runtime_transition(ready, 4, false, false);
        assert_eq!(closed >> 8, 1);
        assert_eq!(runtime_transition(closed & 255, 0, false, false) >> 8, 2);
        assert_eq!(runtime_transition(closed & 255, 4, false, false) >> 8, 2);
    }

    #[test]
    fn sealed_lease_can_only_settle_once() {
        let sealed = lease_transition(0, 2);
        assert_eq!(sealed >> 8, 1);
        assert_eq!(lease_transition(sealed & 255, 0) >> 8, 0);
        let settled = lease_transition(sealed & 255, 3);
        assert_eq!(settled >> 8, 1);
        assert_eq!(lease_transition(settled & 255, 3) >> 8, 0);
    }
}
