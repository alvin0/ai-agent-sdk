use std::fmt;

use super::safe_count;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidDeliveryBudget;

impl fmt::Display for InvalidDeliveryBudget {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid delivery budget state")
    }
}

impl std::error::Error for InvalidDeliveryBudget {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum DeliveryAdmission {
    Fits = 0,
    Full = 1,
    EvictVerbose = 2,
    EvictNormal = 3,
}

#[derive(Debug, Default)]
struct Usage {
    items: f64,
    bytes: f64,
}

impl Usage {
    fn add(&mut self, bytes: f64) {
        self.items += 1.0;
        self.bytes += bytes;
    }

    fn remove(&mut self, bytes: f64) {
        self.items -= 1.0;
        self.bytes -= bytes;
    }

    fn contains(&self, bytes: f64) -> bool {
        self.items >= 1.0 && self.bytes >= bytes && (self.items != 1.0 || self.bytes == bytes)
    }
}

/// A retaining queue's resource budget. The host holds entry identities and reports whether each
/// priority has an unprotected eviction candidate. Query admission again after each eviction,
/// since a host notification can synchronously change the queue.
#[derive(Debug)]
pub struct DeliveryQueueBudget {
    max_events: f64,
    max_bytes: f64,
    max_batch_events: f64,
    max_batch_bytes: f64,
    queued: Usage,
    protected: Usage,
}

impl DeliveryQueueBudget {
    pub fn new(
        max_events: f64,
        max_bytes: f64,
        max_batch_events: f64,
        max_batch_bytes: f64,
    ) -> Result<Self, InvalidDeliveryBudget> {
        if ![max_events, max_bytes, max_batch_events, max_batch_bytes]
            .into_iter()
            .all(|value| value > 0.0 && safe_count(value))
        {
            return Err(InvalidDeliveryBudget);
        }
        Ok(Self {
            max_events,
            max_bytes,
            max_batch_events,
            max_batch_bytes,
            queued: Usage::default(),
            protected: Usage::default(),
        })
    }

    pub fn batch_fits(&self, bytes: f64, envelope: f64) -> bool {
        safe_count(bytes) && safe_count(envelope) && bytes + envelope <= self.max_batch_bytes
    }

    pub fn admission(&self, bytes: f64, has_verbose: bool, has_normal: bool) -> DeliveryAdmission {
        if !safe_count(bytes) {
            return DeliveryAdmission::Full;
        }
        if self.fits(bytes) {
            DeliveryAdmission::Fits
        } else if has_verbose {
            DeliveryAdmission::EvictVerbose
        } else if has_normal {
            DeliveryAdmission::EvictNormal
        } else {
            DeliveryAdmission::Full
        }
    }

    fn fits(&self, bytes: f64) -> bool {
        self.queued.items < self.max_events && self.queued.bytes + bytes <= self.max_bytes
    }

    pub fn add(&mut self, bytes: f64) -> Result<(), InvalidDeliveryBudget> {
        if !self.fits(bytes) {
            return Err(InvalidDeliveryBudget);
        }
        self.record_retained(bytes)
    }

    /// Record an already admitted entry. Host callbacks between admission and insertion can
    /// retain another entry. The admission already granted to the first entry still holds.
    pub fn record_retained(&mut self, bytes: f64) -> Result<(), InvalidDeliveryBudget> {
        if !safe_count(bytes) {
            return Err(InvalidDeliveryBudget);
        }
        self.queued.add(bytes);
        Ok(())
    }

    pub fn remove(&mut self, bytes: f64, was_protected: bool) -> Result<(), InvalidDeliveryBudget> {
        if !safe_count(bytes) || !self.queued.contains(bytes) {
            return Err(InvalidDeliveryBudget);
        }
        if was_protected {
            self.unprotect(bytes)?;
        } else if !self.has_unprotected(bytes) {
            return Err(InvalidDeliveryBudget);
        }
        self.queued.remove(bytes);
        Ok(())
    }

    pub fn protect(&mut self, bytes: f64) -> Result<(), InvalidDeliveryBudget> {
        if !safe_count(bytes) || !self.has_unprotected(bytes) {
            return Err(InvalidDeliveryBudget);
        }
        self.protected.add(bytes);
        Ok(())
    }

    fn has_unprotected(&self, bytes: f64) -> bool {
        Usage {
            items: self.queued.items - self.protected.items,
            bytes: self.queued.bytes - self.protected.bytes,
        }
        .contains(bytes)
    }

    pub fn unprotect(&mut self, bytes: f64) -> Result<(), InvalidDeliveryBudget> {
        if !safe_count(bytes) || !self.protected.contains(bytes) {
            return Err(InvalidDeliveryBudget);
        }
        self.protected.remove(bytes);
        Ok(())
    }

    pub fn queued_bytes(&self) -> f64 {
        self.queued.bytes
    }

    pub fn has_batch_backlog(&self) -> bool {
        self.queued.items - self.protected.items >= self.max_batch_events
            || self.queued.bytes - self.protected.bytes >= self.max_batch_bytes
    }

    pub fn has_no_backlog(&self) -> bool {
        self.queued.items == self.protected.items
    }

    pub fn under_pressure(&self, fraction: f64) -> bool {
        self.queued.items >= self.max_events * fraction || self.queued.bytes >= self.max_bytes * fraction
    }
}

#[cfg(test)]
mod tests {
    use super::{DeliveryAdmission, DeliveryQueueBudget, InvalidDeliveryBudget};

    #[test]
    fn tracks_batch_capacity_and_admission_priority() -> Result<(), InvalidDeliveryBudget> {
        let mut budget = DeliveryQueueBudget::new(2.0, 8.0, 2.0, 7.0)?;
        assert!(budget.batch_fits(3.0, 4.0));
        assert!(!budget.batch_fits(3.0, 5.0));
        assert_eq!(budget.admission(5.0, false, false), DeliveryAdmission::Fits);
        budget.add(5.0)?;
        budget.add(3.0)?;
        assert!(budget.has_batch_backlog());
        assert!(budget.under_pressure(1.0));
        assert_eq!(budget.admission(1.0, true, true), DeliveryAdmission::EvictVerbose);
        assert_eq!(budget.admission(1.0, false, true), DeliveryAdmission::EvictNormal);
        assert_eq!(budget.admission(1.0, false, false), DeliveryAdmission::Full);
        Ok(())
    }

    #[test]
    fn keeps_protected_work_out_of_backlog() -> Result<(), InvalidDeliveryBudget> {
        let mut budget = DeliveryQueueBudget::new(2.0, 8.0, 2.0, 7.0)?;
        budget.add(5.0)?;
        budget.add(3.0)?;
        budget.protect(5.0)?;
        assert!(!budget.has_batch_backlog());
        assert!(budget.remove(5.0, false).is_err());
        assert!(budget.remove(2.0, false).is_err());
        assert!(budget.unprotect(4.0).is_err());
        budget.remove(3.0, false)?;
        assert!(budget.has_no_backlog());
        assert_eq!(budget.admission(1.0, false, false), DeliveryAdmission::Fits);
        budget.remove(5.0, true)?;
        assert_eq!(budget.queued_bytes(), 0.0);
        Ok(())
    }

    #[test]
    fn records_previously_granted_admission_after_reentry() -> Result<(), InvalidDeliveryBudget> {
        let mut budget = DeliveryQueueBudget::new(1.0, 10.0, 1.0, 10.0)?;
        assert_eq!(budget.admission(9.0, false, false), DeliveryAdmission::Fits);
        budget.add(7.0)?;
        assert!(budget.add(9.0).is_err());
        budget.record_retained(9.0)?;
        assert_eq!(budget.queued_bytes(), 16.0);
        assert_eq!(budget.admission(1.0, false, false), DeliveryAdmission::Full);
        budget.remove(7.0, false)?;
        budget.remove(9.0, false)?;
        assert!(budget.has_no_backlog());
        Ok(())
    }
}
