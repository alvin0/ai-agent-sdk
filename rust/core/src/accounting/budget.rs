//! Roll up overlapping attempts and logical calls without charging them twice.
use super::{MISSING, UsageCounters, safe_sum};
use serde::{Deserialize, Serialize};

/// Dispatch evidence for one physical provider attempt.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum AttemptDispatch {
    /// No request reached the provider. Excluded from attempt spending.
    NotSent,
    /// The adapter sent a request.
    Sent,
    /// Delivery is uncertain. Count any known charges.
    Unknown,
}

impl AttemptDispatch {
    pub(crate) fn unfinished(dispatched: bool) -> Self {
        if dispatched { Self::Unknown } else { Self::NotSent }
    }
}

/// The largest known cost of one request, without double charging reported and estimated counters.
pub(crate) fn tokens(
    reported: UsageCounters,
    estimated: Option<UsageCounters>,
    authoritative: bool,
    stored: Option<f64>,
) -> Option<f64> {
    if stored.is_some() {
        return stored;
    }
    let estimate = estimated.filter(|_| !authoritative).unwrap_or_default();
    // Raw receipts represent a present non-number by NaN. Its presence still masks an estimate.
    let numeric = |value: &f64| !value.is_nan();
    let total = reported.total_tokens.or(estimate.total_tokens).filter(numeric);
    if authoritative && total.is_some() {
        return total;
    }
    let parts = [
        reported.input_tokens.or(estimate.input_tokens),
        reported.cache_read_tokens.or(estimate.cache_read_tokens),
        reported.cache_write_tokens.or(estimate.cache_write_tokens),
        reported.output_tokens.or(estimate.output_tokens),
    ]
    .map(|value| value.filter(numeric));
    if parts.iter().all(Option::is_none) {
        return total;
    }
    let values = parts.map(Option::unwrap_or_default);
    if authoritative {
        Some(super::sum_budget_buckets(&values))
    } else {
        Some(project_budget(&values, total.unwrap_or_default()))
    }
}

/// Accumulate physical bills separately until the logical call settles.
#[derive(Default)]
pub(crate) struct Attempts(Option<f64>);

impl Attempts {
    /// Returns true on saturation, in the order that attempts were recorded.
    pub(crate) fn include(&mut self, dispatch: AttemptDispatch, tokens: Option<f64>) -> bool {
        dispatch != AttemptDispatch::NotSent && accumulate(&mut self.0, tokens)
    }

    pub(crate) fn charge(self, logical: Option<f64>) -> Option<f64> {
        contribution(self.0, logical)
    }
}

pub(crate) fn merged(previous: Option<f64>, next: Option<f64>) -> Option<f64> {
    let mut total = previous;
    accumulate(&mut total, next);
    total
}

/// The stream contains each logical total (presence, value), its attempt count,
/// and its attempt totals (presence, value pairs). The result contains the budget
/// or negative infinity for absence, followed by the ordered overflow diagnostics
/// (0 for attempt, 1 for logical).
pub fn rollup_budget(rows: &[f64]) -> Vec<f64> {
    let mut cursor = rows.iter().copied();
    let mut diagnostics = Vec::new();
    let mut total = None;
    while let (Some(logical), Some(count)) = (next_total(&mut cursor), cursor.next()) {
        let mut attempts = Attempts::default();
        let mut left = count;
        while left > 0.0 {
            let Some(tokens) = next_total(&mut cursor) else {
                return Vec::new();
            };
            if attempts.include(AttemptDispatch::Unknown, tokens) {
                diagnostics.push(0.0);
            }
            left -= 1.0;
        }
        if accumulate(&mut total, attempts.charge(logical)) {
            diagnostics.push(1.0);
        }
    }
    let mut result = Vec::with_capacity(diagnostics.len() + 1);
    result.push(total.unwrap_or(MISSING));
    result.extend(diagnostics);
    result
}

fn next_total(cursor: &mut impl Iterator<Item = f64>) -> Option<Option<f64>> {
    let present = cursor.next()?;
    Some((present == 1.0).then_some(cursor.next()?))
}

fn max(left: f64, right: f64) -> f64 {
    if left.is_nan() || right.is_nan() {
        f64::NAN
    } else {
        left.max(right)
    }
}

pub(super) fn contribution(attempts: Option<f64>, logical: Option<f64>) -> Option<f64> {
    logical.map_or(attempts, |logical| Some(max(logical, attempts.unwrap_or(0.0))))
}

pub(super) fn accumulate(total: &mut Option<f64>, contribution: Option<f64>) -> bool {
    let Some(added) = contribution else { return false };
    let result = safe_sum(total.unwrap_or(0.0), added);
    *total = Some(result.value);
    result.overflow
}

/// Combine already selected, disjoint evidence with a total reported by the provider.
pub fn project_budget(components: &[f64], reported_total: f64) -> f64 {
    max(super::sum_budget_buckets(components), reported_total)
}
