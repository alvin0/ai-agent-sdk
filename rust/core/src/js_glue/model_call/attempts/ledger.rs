//! Numeric state belongs to the call. User values stay on the GC-visible
//! receiver, indexed by ordinal, so an observer can retain a handle safely.
use crate::attempts::ModelAttemptSequence;
use std::{cell::RefCell, rc::Rc};

pub(super) type Shared = Rc<RefCell<Ledger>>;

#[derive(Default)]
pub(super) struct Ledger {
    pub sequence: ModelAttemptSequence,
    // Admission order may differ from reservation order after audit waits.
    pub open: Vec<Entry>,
    pub reports: Vec<f64>,
    pub usage: std::collections::HashSet<u64>,
}

#[derive(Clone, Copy)]
pub(super) struct Entry {
    pub number: f64,
    pub started: f64,
    pub first: Option<f64>,
    pub closing: bool,
}

impl Ledger {
    pub fn admit(&mut self, number: f64, started: f64) {
        self.open.push(Entry {
            number,
            started,
            first: None,
            closing: false,
        });
    }

    pub fn awaiting(&self) -> bool {
        self.open.iter().any(|entry| !entry.closing && entry.first.is_none())
    }

    pub fn output(&mut self, time: f64) {
        for entry in &mut self.open {
            if !entry.closing {
                entry.first.get_or_insert(time);
            }
        }
    }

    pub fn usage_target(&self) -> f64 {
        match self.open.as_slice() {
            [] => self.sequence.usage_target(0.0, 0.0),
            [entry] => self.sequence.usage_target(1.0, entry.number),
            _ => 0.0,
        }
    }

    pub fn begin_close(&mut self, number: f64) -> Option<Entry> {
        let entry = self.open.iter_mut().find(|entry| entry.number == number)?;
        entry.closing = true;
        Some(*entry)
    }

    pub fn finish(&mut self, number: f64) {
        self.reports.push(number);
        self.open.retain(|entry| entry.number != number);
        if self.open.is_empty() {
            self.open.shrink_to_fit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_audits_attribute_only_unambiguous_usage() {
        let mut ledger = Ledger::default();
        let a = ledger.sequence.reserve();
        let b = ledger.sequence.reserve();
        ledger.admit(b, 4.);
        ledger.output(5.);
        ledger.admit(a, 2.);
        assert!(ledger.awaiting());
        assert_eq!(ledger.usage_target(), 0.);
        ledger.output(7.);
        assert!(!ledger.awaiting());
        assert_eq!(ledger.begin_close(b).and_then(|e| e.first), Some(5.));
        ledger.finish(b);
        assert_eq!(ledger.usage_target(), a);
        assert_eq!(ledger.begin_close(a).and_then(|e| e.first), Some(7.));
        ledger.finish(a);
        assert!(ledger.begin_close(a).is_none());
    }
}
