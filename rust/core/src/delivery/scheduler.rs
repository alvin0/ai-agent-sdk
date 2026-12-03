const RETRY_OFFSET: usize = 16;
const SETTLEMENT_OFFSET: usize = RETRY_OFFSET + 4;
const SETTLEMENT_WIDTH: usize = 8;
const POLICY_TABLE_SIZE: usize = SETTLEMENT_OFFSET + 7 * SETTLEMENT_WIDTH;

const RESET_BACKOFF: u8 = 1;
const REMEMBER_FAILURE: u8 = 2;
const RECORD_FAILURE: u8 = 4;
const SETTLE_FAILED: u8 = 8;
const SETTLE_IF_PRESSURED: u8 = 16;
const INSPECT_DEFERRED: u8 = 32;

/// Decisions for bounded exporter eligibility, retained-work retries, and acknowledgment
/// settlement. One finite table lets hosts evaluate their opaque entries and observe their
/// clocks in order without calling a binding for each entry or copying its identifiers.
/// Layout: 16 availability rows, 4 retry rows, then 7 groups of 8 settlement rows.
pub fn delivery_scheduler_policies() -> [u8; POLICY_TABLE_SIZE] {
    std::array::from_fn(|index| match index {
        0..RETRY_OFFSET => exporter_eligibility(index),
        RETRY_OFFSET..SETTLEMENT_OFFSET => retry_action(index - RETRY_OFFSET),
        _ => {
            let index = index - SETTLEMENT_OFFSET;
            settlement(index / SETTLEMENT_WIDTH, index % SETTLEMENT_WIDTH)
        }
    })
}

fn exporter_eligibility(facts: usize) -> u8 {
    let paused = facts & 1 != 0;
    // Shedding needs best-effort, down, and queue pressure, in that bit order.
    let shed = facts & 14 == 14;
    u8::from(!paused || shed) | (u8::from(shed) << 1)
}

fn retry_action(facts: usize) -> u8 {
    match facts {
        1 => 2, // Inspect failing exporters.
        3 => 1, // Remaining retained work is due now.
        _ => 0,
    }
}

fn settlement(status: usize, facts: usize) -> u8 {
    let best_effort = facts & 1 != 0;
    let background = facts & 2 != 0;
    let tentative = facts & 4 != 0;
    match status {
        0 | 1 => RESET_BACKOFF, // Complete or partial acknowledgment.
        2 | 3 => failure_actions(best_effort, background, tentative),
        4 | 5 if best_effort && !background => SETTLE_FAILED,
        6 => INSPECT_DEFERRED,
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

#[cfg(test)]
mod tests {
    use super::delivery_scheduler_policies;

    #[test]
    fn distinguishes_deferred_tentative_required_and_terminal_work() {
        let table = delivery_scheduler_policies();
        assert_eq!(table.get(15), Some(&3)); // Paused, down, and best effort under pressure.
        assert_eq!(table.get(13), Some(&0)); // A required exporter can never shed.
        assert_eq!(table.get(17), Some(&2)); // Retained work waits for an eligible failing exporter.
        assert_eq!(table.get(19), Some(&1)); // A prior step left some due work behind.
        assert_eq!(table.get(28), Some(&1)); // Partial acknowledgment resets the pause.
        assert_eq!(table.get(37), Some(&14)); // Foreground best-effort failure is terminal.
        assert_eq!(table.get(39), Some(&22)); // Background failure needs pressure to settle.
        assert_eq!(table.get(43), Some(&2)); // Tentative failure only pauses future attempts.
        assert_eq!(table.get(71), Some(&32)); // Deferred rows inspect why an exporter was skipped.
    }
}
