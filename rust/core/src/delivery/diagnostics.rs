use std::collections::VecDeque;

use super::{InvalidDeliveryBudget, MAX_SAFE_COUNT, safe_count};

const MAX_EVENTS: f64 = 4_096.0;
const MAX_BYTES: f64 = 16_777_216.0;

/// FIFO retention for metadata diagnostics. Only the host sees the event payloads.
#[derive(Debug)]
pub struct DiagnosticRingBudget {
    max_events: f64,
    max_bytes: f64,
    sizes: VecDeque<f64>,
    retained_bytes: f64,
    evicted_events: f64,
    evicted_bytes: f64,
}

impl DiagnosticRingBudget {
    pub fn new(max_events: f64, max_bytes: f64) -> Result<Self, InvalidDeliveryBudget> {
        if !(1.0..=MAX_EVENTS).contains(&max_events)
            || !(1.0..=MAX_BYTES).contains(&max_bytes)
            || !safe_count(max_events)
            || !safe_count(max_bytes)
        {
            return Err(InvalidDeliveryBudget);
        }
        Ok(Self {
            max_events,
            max_bytes,
            sizes: VecDeque::new(),
            retained_bytes: 0.0,
            evicted_events: 0.0,
            evicted_bytes: 0.0,
        })
    }

    /// A negative result rejects the input. Otherwise the result is the number
    /// of event references the host should retire before it appends this event.
    pub fn record(&mut self, bytes: f64) -> Result<i32, InvalidDeliveryBudget> {
        if !safe_count(bytes) {
            return Err(InvalidDeliveryBudget);
        }
        if bytes > self.max_bytes {
            return Ok(-1);
        }
        let mut count = f64::from(u32::try_from(self.sizes.len()).map_err(|_| InvalidDeliveryBudget)?);
        let mut evicted = 0;
        while count >= self.max_events || self.retained_bytes + bytes > self.max_bytes {
            let size = self.sizes.pop_front().ok_or(InvalidDeliveryBudget)?;
            self.retained_bytes -= size;
            self.evicted_events = (self.evicted_events + 1.0).min(MAX_SAFE_COUNT);
            self.evicted_bytes = (self.evicted_bytes + size).min(MAX_SAFE_COUNT);
            count -= 1.0;
            evicted += 1;
        }
        self.sizes.push_back(bytes);
        self.retained_bytes += bytes;
        Ok(evicted)
    }

    #[must_use]
    pub fn counters(&self) -> [f64; 3] {
        [self.retained_bytes, self.evicted_events, self.evicted_bytes]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_fifo_to_both_event_and_byte_limits() -> Result<(), InvalidDeliveryBudget> {
        let mut budget = DiagnosticRingBudget::new(3.0, 30.0)?;
        assert_eq!(budget.record(4.0), Ok(0));
        assert_eq!(budget.record(3.0), Ok(0));
        assert_eq!(budget.record(10.0), Ok(0));
        assert_eq!(budget.record(3.0), Ok(1));
        assert_eq!(budget.counters(), [16.0, 1.0, 4.0]);
        assert_eq!(budget.record(25.0), Ok(2));
        assert_eq!(budget.counters(), [28.0, 3.0, 17.0]);
        assert_eq!(budget.record(31.0), Ok(-1));
        assert_eq!(budget.record(f64::NAN), Err(InvalidDeliveryBudget));
        assert_eq!(budget.counters(), [28.0, 3.0, 17.0]);
        Ok(())
    }

    #[test]
    fn validates_capacity_and_preserves_safe_integer_precision() -> Result<(), InvalidDeliveryBudget> {
        assert!(DiagnosticRingBudget::new(0.0, 30.0).is_err());
        assert!(DiagnosticRingBudget::new(1.5, 30.0).is_err());
        assert!(DiagnosticRingBudget::new(MAX_EVENTS + 1.0, 30.0).is_err());
        assert!(DiagnosticRingBudget::new(1.0, MAX_BYTES + 1.0).is_err());
        let mut budget = DiagnosticRingBudget::new(1.0, 3.0)?;
        budget.evicted_events = MAX_SAFE_COUNT;
        budget.evicted_bytes = MAX_SAFE_COUNT - 2.0;
        assert_eq!(budget.record(3.0), Ok(0));
        assert_eq!(budget.record(0.0), Ok(1));
        assert_eq!(budget.counters(), [0.0, MAX_SAFE_COUNT, MAX_SAFE_COUNT]);
        Ok(())
    }
}
