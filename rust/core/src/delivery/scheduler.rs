pub(crate) const RESET_BACKOFF: u8 = 1;
pub(crate) const REMEMBER_FAILURE: u8 = 2;
pub(crate) const RECORD_FAILURE: u8 = 4;
pub(crate) const SETTLE_FAILED: u8 = 8;
pub(crate) const SETTLE_IF_PRESSURED: u8 = 16;
pub(crate) const INSPECT_DEFERRED: u8 = 32;

/// Decisions for bounded exporter eligibility, retained-work retries, and acknowledgment
/// settlement. One finite table lets hosts evaluate their opaque entries and observe their
/// clocks in order without calling a binding for each entry or copying its identifiers.
pub fn delivery_scheduler_policies() -> Vec<u8> {
    let exporter: [u8; 16] = std::array::from_fn(exporter_eligibility);
    let retry: [u8; 4] = std::array::from_fn(retry_action);
    let mut rows = serde_json::Map::new();
    for name in [
        "complete",
        "partial",
        "failed",
        "timed-out",
        "aborted",
        "closed",
        "deferred",
    ] {
        let actions: [u8; 8] =
            std::array::from_fn(|facts| settlement_action(name, facts & 1 != 0, facts & 2 != 0, facts & 4 != 0));
        rows.insert(name.into(), serde_json::json!(actions));
    }
    serde_json::json!({"exporter": exporter, "retry": retry, "settlement": rows})
        .to_string()
        .into_bytes()
}

pub(crate) fn exporter_eligibility(facts: usize) -> u8 {
    let paused = facts & 1 != 0;
    // Shedding needs best-effort, down, and queue pressure, in that bit order.
    let shed = facts & 14 == 14;
    u8::from(!paused || shed) | (u8::from(shed) << 1)
}

pub(crate) fn retry_action(facts: usize) -> u8 {
    match facts {
        1 => 2, // Inspect failing exporters.
        3 => 1, // Remaining retained work is due now.
        _ => 0,
    }
}

pub(crate) fn settlement_action(status: &str, best_effort: bool, background: bool, tentative: bool) -> u8 {
    match status {
        "complete" | "partial" => RESET_BACKOFF,
        "failed" | "timed-out" => failure_actions(best_effort, background, tentative),
        "aborted" | "closed" if best_effort && !background => SETTLE_FAILED,
        "deferred" => INSPECT_DEFERRED,
        _ => 0,
    }
}

fn failure_actions(best_effort: bool, background: bool, tentative: bool) -> u8 {
    if background && tentative {
        return REMEMBER_FAILURE;
    }
    REMEMBER_FAILURE
        | RECORD_FAILURE
        | match (best_effort, background) {
            (true, true) => SETTLE_IF_PRESSURED,
            (true, false) => SETTLE_FAILED,
            _ => 0,
        }
}

#[derive(PartialEq)]
pub(crate) struct DeliveryFailureAction {
    pub record: bool,
    pub settle: bool,
    pub when_pressured: bool,
}

pub(crate) fn delivery_failure_action(best_effort: bool, background: bool, tentative: bool) -> DeliveryFailureAction {
    let action = failure_actions(best_effort, background, tentative);
    DeliveryFailureAction {
        record: action & RECORD_FAILURE != 0,
        settle: action & SETTLE_FAILED != 0,
        when_pressured: action & SETTLE_IF_PRESSURED != 0,
    }
}

#[cfg(test)]
mod tests {
    use super::delivery_scheduler_policies;

    #[test]
    fn distinguishes_deferred_tentative_required_and_terminal_work() -> serde_json::Result<()> {
        let table: serde_json::Value = serde_json::from_slice(&delivery_scheduler_policies())?;
        let action = |path: &str| table.pointer(path).and_then(serde_json::Value::as_u64);
        assert_eq!(action("/exporter/15"), Some(3)); // Paused, down, and best effort under pressure.
        assert_eq!(action("/exporter/13"), Some(0)); // A required exporter can never shed.
        assert_eq!(action("/retry/1"), Some(2)); // Retained work waits for an eligible failing exporter.
        assert_eq!(action("/retry/3"), Some(1)); // A prior step left some due work behind.
        assert_eq!(action("/settlement/partial/0"), Some(1)); // Partial acknowledgment resets the pause.
        assert_eq!(action("/settlement/failed/1"), Some(14)); // Foreground best-effort failure is terminal.
        assert_eq!(action("/settlement/failed/3"), Some(22)); // Background failure needs pressure to settle.
        assert_eq!(action("/settlement/failed/7"), Some(2)); // Tentative failure only pauses future attempts.
        assert_eq!(action("/settlement/deferred/3"), Some(32)); // Deferred rows inspect why an exporter was skipped.
        Ok(())
    }
}
