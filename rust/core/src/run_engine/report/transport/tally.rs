//! Usage belongs to the attempt open when it arrived. A call can have several
//! attempts, and their end callbacks need not run in reservation order.
use super::{Counters, Coverage, DispatchState, ModelRecord, Transport, UsageCounters, projected, validate};
use crate::{
    accounting::{UsageValidation, sum_usage_counters},
    attempts::ModelAttemptSequence,
    run_engine::usage::{Usage, UsageEvidence, validation_fault},
};
use std::collections::BTreeSet;

#[derive(Default)]
struct Reservations {
    sequence: ModelAttemptSequence,
    started: u32,
    ended: usize,
    open: BTreeSet<u32>,
}

impl Reservations {
    fn target(&mut self, log: &Transport, (started, ended): (usize, usize)) -> Option<u32> {
        if started > log.open.len() || ended > log.attempts.len() {
            return None;
        }
        let started = u32::try_from(started).ok()?;
        while self.started < started {
            self.started += 1;
            self.sequence.reserve();
            self.open.insert(self.started);
        }
        for row in log.attempts.get(self.ended..ended)? {
            self.open.remove(&row.attempt_number);
        }
        self.ended = ended;
        let available = u32::try_from(self.open.len()).ok()?;
        let number = self.open.first().copied().unwrap_or(self.started);
        let target = self.sequence.usage_target(f64::from(available), f64::from(number));
        (target > 0. && target == f64::from(number)).then_some(number)
    }
}

impl Transport {
    pub(in crate::run_engine) fn tally(&self) -> Tally {
        let ended = self.attempts.iter().map(|row| Row {
            dispatch: row.dispatch_state,
            number: row.attempt_number,
            diagnostic: None,
            counters: validate(&row.reported).counters,
            coverage: row.coverage,
        });
        let open = self.open.iter().flatten().map(|row| Row {
            dispatch: DispatchState::unfinished(self.dispatched),
            number: row.attempt_number,
            diagnostic: None,
            counters: Counters::default(),
            coverage: Coverage::Missing,
        });
        let mut rows: Vec<_> = ended.chain(open).collect();
        rows.sort_by_key(|row| row.number);
        let mut reservations = Reservations::default();
        let targets = self.usage_at.iter().map(|&at| reservations.target(self, at)).collect();
        // A native body reader supplies rows directly, bypassing the host's chunk cursor.
        let terminal = (self.open.len(), self.attempts.len());
        Tally {
            recorded: !rows.is_empty() || self.declared || !self.dispatched,
            rows,
            targets,
            fallback: reservations.target(self, terminal),
        }
    }
}

#[derive(Clone, Debug)]
struct Row {
    dispatch: DispatchState,
    number: u32,
    diagnostic: Option<&'static str>,
    counters: Counters,
    coverage: Coverage,
}

pub(in crate::run_engine) struct Tally {
    rows: Vec<Row>,
    recorded: bool,
    targets: Vec<Option<u32>>,
    fallback: Option<u32>,
}

#[derive(Clone, Debug)]
struct Totals {
    reported: Counters,
    exact: bool,
    coverage: Coverage,
    missing: u64,
}

/// One settlement supplies both the budget and the terminal report.
#[derive(Clone, Debug)]
pub(in crate::run_engine) struct Settlement {
    totals: Totals,
    rows: Vec<Row>,
}

impl Settlement {
    pub(in crate::run_engine) fn budget(&self, logical: Option<f64>) -> Option<f64> {
        use crate::accounting::budget::{Attempts, tokens};
        let mut attempts = Attempts::default();
        for row in &self.rows {
            attempts.include(
                row.dispatch,
                tokens(row.counters, None, row.coverage == Coverage::Complete, None),
            );
        }
        attempts.charge(logical)
    }

    pub(in crate::run_engine) fn missing(&self) -> bool {
        self.totals.missing > 0
    }

    pub(in crate::run_engine) fn charge(&self, usage: &mut Usage) -> UsageEvidence {
        usage.record(Some(&projected(self.totals.reported)), self.totals.exact)
    }

    pub(super) fn apply(&self, record: &mut ModelRecord) {
        for (row, own) in record.attempts.iter_mut().zip(&self.rows) {
            if row.attempt_number != own.number {
                continue;
            }
            row.reported = projected(own.counters);
            row.coverage = own.coverage;
            if let Some(code) = own.diagnostic {
                row.extra
                    .entry("error")
                    .or_insert_with(|| serde_json::json!({ "code": code }));
            }
        }
        record.possibly_billed_attempts_without_usage = self.totals.missing;
        record.reported = projected(self.totals.reported);
        record.coverage = self.totals.coverage;
        record.authoritative = self.totals.exact;
    }
}

impl Tally {
    /// Each stream usage is cumulative within its attempt. Use only its last
    /// observation and let the terminal counters take precedence.
    pub(in crate::run_engine) fn settle(
        mut self,
        earlier: Vec<UsageValidation>,
        usage: Option<&UsageCounters>,
        expired: bool,
    ) -> Option<Box<Settlement>> {
        if !self.recorded {
            return None;
        }
        let stream = usage.map(validate).unwrap_or_default();
        let mut seen = BTreeSet::new();
        let count = earlier.len();
        for (index, counters) in std::iter::once((count, stream)).chain(earlier.into_iter().enumerate().rev()) {
            let target = self.targets.get(index).copied().unwrap_or(self.fallback);
            if let Some(number) = target
                && seen.insert(number)
            {
                self.supplement(number, counters);
            }
        }
        let mut totals = self.totals(stream.counters);
        if expired {
            totals.exact = false;
            if totals.coverage == Coverage::Complete {
                totals.coverage = Coverage::Partial;
            }
        }
        Some(Box::new(Settlement {
            totals,
            rows: self.rows,
        }))
    }

    fn supplement(&mut self, number: u32, stream: UsageValidation) {
        let invalid = stream.invalid_fields | stream.invalid_relationships;
        if invalid == 0 && stream.counters == Counters::default() {
            return;
        }
        let Ok(index) = self.rows.binary_search_by_key(&number, |row| row.number) else {
            return;
        };
        if let Some(row) = self.rows.get_mut(index) {
            // Invalid totals were removed during validation. Completing two
            // otherwise valid buckets must not manufacture a replacement.
            const TOTAL_TOKENS: u8 = 1 << 2;
            row.diagnostic = validation_fault(&stream);
            let own = row.counters.total_tokens;
            row.counters = row.counters.completed_by(stream.counters);
            if invalid & TOTAL_TOKENS != 0 {
                row.counters.total_tokens = own;
            }
            if row.coverage == Coverage::Missing || row.diagnostic.is_some() {
                row.coverage = Coverage::Partial;
            }
        }
    }

    fn totals(&self, stream: Counters) -> Totals {
        let all = |test: fn(Coverage) -> bool| self.rows.iter().all(|row| test(row.coverage));
        let missing = self.rows.iter().filter(|row| row.coverage == Coverage::Missing).count();
        let missing = u64::try_from(missing).unwrap_or(u64::MAX);
        let Ok(total) = sum_usage_counters(self.rows.iter().map(|row| row.counters)) else {
            return Totals {
                reported: stream,
                coverage: Coverage::Partial,
                missing,
                exact: false,
            };
        };
        let merged = total.counters.lower_bound(stream);
        let coverage = if all(|coverage| coverage == Coverage::NotApplicable) {
            Coverage::NotApplicable
        } else if all(|coverage| matches!(coverage, Coverage::Missing | Coverage::NotApplicable)) {
            Coverage::Missing
        } else if merged == total.counters
            && all(|coverage| matches!(coverage, Coverage::Complete | Coverage::NotApplicable))
        {
            Coverage::Complete
        } else {
            Coverage::Partial
        };
        Totals {
            reported: merged,
            exact: !total.overflow && matches!(coverage, Coverage::Complete | Coverage::NotApplicable),
            coverage,
            missing,
        }
    }
}

#[cfg(test)]
mod tests;
