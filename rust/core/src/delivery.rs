//! Portable admission, protection, and sizing policy for the observation queue.

mod batch;
mod budget;
mod checkpoint;
pub mod constants;
mod diagnostics;
pub(crate) mod pacing;
pub(crate) mod scheduler;

pub use batch::{delivery_batch_prefix, standalone_delivery_batch_prefix};
pub use budget::{DeliveryAdmission, DeliveryQueueBudget, InvalidDeliveryBudget};
pub use checkpoint::{delivery_ack_ids, delivery_checkpoint_facts};
pub use diagnostics::DiagnosticRingBudget;
pub(crate) use scheduler::delivery_failure_action;
pub use scheduler::delivery_scheduler_policies;

/// Bounded exponential delay for an exporter that has just failed. The host owns the clock.
pub fn delivery_retry_delay(failures: u32, min_ms: u32, max_ms: u32) -> u32 {
    let factor = 1_u32.checked_shl(failures.saturating_sub(1)).unwrap_or(u32::MAX);
    min_ms.saturating_mul(factor).min(max_ms)
}

const MAX_SAFE_COUNT: f64 = 9_007_199_254_740_991.0;

fn safe_count(value: f64) -> bool {
    (0.0..=MAX_SAFE_COUNT).contains(&value) && value.fract() == 0.0
}

#[cfg(test)]
mod tests {
    #[test]
    fn retry_delay_doubles_and_saturates() {
        assert_eq!(super::delivery_retry_delay(1, 250, 30_000), 250);
        assert_eq!(super::delivery_retry_delay(3, 250, 30_000), 1_000);
        assert_eq!(super::delivery_retry_delay(u32::MAX, 250, 30_000), 30_000);
    }
}
