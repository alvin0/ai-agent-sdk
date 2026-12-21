//! Token-counter validation and saturating accounting shared by SDK runtimes.

pub mod budget;
pub mod delivery;
pub mod estimate;
pub mod estimator_policy;
pub mod event_buffer;
pub mod ledger;
pub mod operation_kinds;
pub mod policy;
pub mod rollup;
pub mod terminal;
pub mod transactions;
pub mod usage;

pub(crate) const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
const COUNTER_COUNT: usize = 6;
const MISSING: f64 = f64::NEG_INFINITY;

/// The six token counters reported by model providers.
///
/// State and relationships concern only the reported numbers. Missing counters
/// express unknown quantities and are distinct from exact zero values.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UsageCounters {
    pub input_tokens: Option<f64>,
    pub output_tokens: Option<f64>,
    pub total_tokens: Option<f64>,
    pub cache_read_tokens: Option<f64>,
    pub cache_write_tokens: Option<f64>,
    pub reasoning_tokens: Option<f64>,
}

impl UsageCounters {
    /// Validates numeric evidence, optionally deriving a complete provider total.
    pub fn validate(self, normalized_provider: bool) -> UsageValidation {
        let values = self.values().map(|value| match value {
            Some(MISSING) => f64::NAN,
            Some(value) => value,
            None => MISSING,
        });
        UsageValidation::read(values, normalized_provider)
    }

    fn values(self) -> [Option<f64>; COUNTER_COUNT] {
        [
            self.input_tokens,
            self.output_tokens,
            self.total_tokens,
            self.cache_read_tokens,
            self.cache_write_tokens,
            self.reasoning_tokens,
        ]
    }

    fn from_values(values: [Option<f64>; COUNTER_COUNT]) -> Self {
        let [
            input_tokens,
            output_tokens,
            total_tokens,
            cache_read_tokens,
            cache_write_tokens,
            reasoning_tokens,
        ] = values;
        Self {
            input_tokens,
            output_tokens,
            total_tokens,
            cache_read_tokens,
            cache_write_tokens,
            reasoning_tokens,
        }
    }

    fn disjoint(self) -> Sum {
        sum_buckets(
            [
                self.input_tokens,
                self.cache_read_tokens,
                self.cache_write_tokens,
                self.output_tokens,
            ]
            .map(|part| part.unwrap_or(0.0)),
        )
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Sum {
    value: f64,
    overflow: bool,
}

fn sum_buckets(values: impl IntoIterator<Item = f64>) -> Sum {
    let mut sum = Sum::default();
    for value in values {
        let next = safe_sum(sum.value, value);
        sum.value = next.value;
        sum.overflow |= next.overflow;
    }
    sum
}

pub(crate) fn is_safe_integer(value: f64) -> bool {
    value.abs() <= MAX_SAFE_INTEGER && value.fract() == 0.0
}

fn safe_sum(left: f64, right: f64) -> Sum {
    let sum = left + right;
    if is_safe_integer(sum) {
        Sum {
            value: sum,
            overflow: false,
        }
    } else {
        Sum {
            value: MAX_SAFE_INTEGER,
            overflow: true,
        }
    }
}

/// The usable evidence and quality indicators from one counter report.
#[derive(Clone, Copy, Debug, Default)]
pub struct UsageValidation {
    pub counters: UsageCounters,
    /// Mask in input, output, total, cache read, cache write, reasoning order.
    pub invalid_fields: u8,
    /// Mask of counters removed for inconsistent relationships.
    pub invalid_relationships: u8,
    pub complete: bool,
    pub overflow: bool,
    derived_total: bool,
}

impl UsageValidation {
    fn read(values: [f64; COUNTER_COUNT], normalized_provider: bool) -> Self {
        let mut invalid_fields = 0;
        let mut counters = [None; COUNTER_COUNT];
        for ((index, value), counter) in values.into_iter().enumerate().zip(&mut counters) {
            if value == MISSING {
                continue;
            }
            if value < 0.0 || !is_safe_integer(value) {
                invalid_fields |= 1 << index;
                continue;
            }
            *counter = Some(value);
        }
        let mut validation = Self {
            counters: UsageCounters::from_values(counters),
            invalid_fields,
            ..Self::default()
        };
        validation.check_relationships(normalized_provider);
        validation
    }

    fn check_relationships(&mut self, normalized_provider: bool) {
        const TOTAL_TOKENS: u8 = 1 << 2;
        const REASONING_TOKENS: u8 = 1 << 5;
        let counters = &mut self.counters;
        let disjoint = counters.disjoint();
        if !disjoint.overflow && counters.total_tokens.is_some_and(|total| total < disjoint.value) {
            counters.total_tokens = None;
            self.invalid_relationships |= TOTAL_TOKENS;
        }
        if let Some((reasoning, output)) = counters.reasoning_tokens.zip(counters.output_tokens)
            && reasoning > output
        {
            counters.reasoning_tokens = None;
            self.invalid_relationships |= REASONING_TOKENS;
        }
        self.overflow = disjoint.overflow;
        self.complete = counters.input_tokens.is_some()
            && counters.output_tokens.is_some()
            && self.invalid_fields == 0
            && self.invalid_relationships == 0
            && !self.overflow;
        if normalized_provider && self.complete && counters.total_tokens.is_none() {
            counters.total_tokens = Some(disjoint.value);
            self.derived_total = true;
        }
    }

    fn encode(self) -> [f64; 9] {
        let [input, output, total, cache_read, cache_write, reasoning] =
            self.counters.values().map(|value| value.unwrap_or(MISSING));
        let flags = u8::from(self.complete) | (u8::from(self.overflow) << 1) | (u8::from(self.derived_total) << 2);
        [
            input,
            output,
            total,
            cache_read,
            cache_write,
            reasoning,
            f64::from(self.invalid_fields),
            f64::from(self.invalid_relationships),
            f64::from(flags),
        ]
    }
}

/// Validates one row copied from the host. Negative infinity encodes absence.
/// The result ends with field and relationship masks, then a flag word.
pub fn validate_usage_counters(values: &[f64], normalized_provider: bool) -> [f64; 9] {
    let row = <[f64; COUNTER_COUNT]>::try_from(values).unwrap_or([MISSING; COUNTER_COUNT]);
    UsageValidation::read(row, normalized_provider).encode()
}

#[derive(Clone, Copy, Debug)]
struct CounterSum {
    counters: [Option<f64>; COUNTER_COUNT],
    overflow: bool,
    comparable_total: bool,
}

impl CounterSum {
    fn new() -> Self {
        Self {
            counters: [None; COUNTER_COUNT],
            overflow: false,
            comparable_total: true,
        }
    }

    fn extend(&mut self, validation: UsageValidation) {
        self.overflow |= validation.overflow;
        let reported = validation.counters;
        let values = reported.values();
        if reported.total_tokens.is_none() && values.iter().any(Option::is_some) {
            self.comparable_total = false;
        }
        for (total, addend) in self.counters.iter_mut().zip(values) {
            if let Some(addend) = addend {
                let addition = safe_sum(total.unwrap_or(0.0), addend);
                self.overflow |= addition.overflow;
                *total = Some(addition.value);
            }
        }
    }

    fn finish(self) -> UsageCounterTotal {
        let mut report = UsageValidation {
            counters: UsageCounters::from_values(self.counters),
            ..UsageValidation::default()
        };
        if !self.comparable_total {
            report.counters.total_tokens = None;
        }
        report.check_relationships(false);
        UsageCounterTotal {
            counters: report.counters,
            overflow: self.overflow || report.overflow,
        }
    }
}

/// Aggregate usage, including whether any exact sum overflowed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UsageCounterTotal {
    pub counters: UsageCounters,
    pub overflow: bool,
}

impl UsageCounterTotal {
    fn encode(self) -> [f64; 7] {
        let [input, output, total, cache_read, cache_write, reasoning] =
            self.counters.values().map(|value| value.unwrap_or(MISSING));
        [
            input,
            output,
            total,
            cache_read,
            cache_write,
            reasoning,
            f64::from(u8::from(self.overflow)),
        ]
    }
}

/// Validates and aggregates typed Rust reports without creating binding rows.
///
/// Returns the first rejected row's evidence when any counter is invalid.
pub fn sum_usage_counters(
    values: impl IntoIterator<Item = UsageCounters>,
) -> Result<UsageCounterTotal, UsageValidation> {
    let mut sum = CounterSum::new();
    for counters in values {
        let validation = counters.validate(false);
        if validation.invalid_fields != 0 || validation.invalid_relationships != 0 {
            return Err(validation);
        }
        sum.extend(validation);
    }
    Ok(sum.finish())
}

/// Aggregates rows that have already passed host validation.
pub fn add_usage_counter_sets(values: &[f64]) -> [f64; 7] {
    let mut sum = CounterSum::new();
    for row in values.as_chunks::<COUNTER_COUNT>().0 {
        sum.extend(UsageValidation::read(*row, false));
    }
    sum.finish().encode()
}

/// Sums disjoint numeric budget buckets in the host's order, saturating each step.
pub fn sum_budget_buckets(values: &[f64]) -> f64 {
    sum_buckets(values.iter().copied()).value
}

/// Counts the greater of the logical call and its attempts without double-counting.
/// Negative infinity represents absence and positive infinity represents overflow.
pub fn fold_usage_budget(current: f64, attempts: f64, logical: f64) -> f64 {
    let contribution = match (attempts == MISSING, logical == MISSING) {
        (true, true) => return MISSING,
        (_, true) => attempts,
        (true, false) if logical.is_nan() => logical,
        (true, false) => logical.max(0.0),
        (false, false) if attempts.is_nan() || logical.is_nan() => f64::NAN,
        (false, false) => logical.max(attempts),
    };
    let total = safe_sum(current, contribution);
    if total.overflow { f64::INFINITY } else { total.value }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_absence_distinct_from_zero_and_derives_a_provider_total() {
        let row = [-0.0, 5.0, MISSING, 2.0, MISSING, 3.0];
        let report = UsageValidation::read(row, true);
        assert!(report.counters.input_tokens.is_some_and(f64::is_sign_negative));
        assert_eq!(report.counters.total_tokens, Some(7.0));
        assert!(report.complete);
        assert!(report.derived_total);
    }

    #[test]
    fn removes_invalid_numbers_and_reports_relationships_separately() {
        let report = UsageValidation::read([2.0, 8.0, 5.0, MISSING, f64::NAN, 10.0], false);
        assert_eq!(report.invalid_fields, 1 << 4);
        assert_eq!(report.invalid_relationships, (1 << 2) | (1 << 5));
        assert!(!report.complete);
        assert_eq!(report.counters.total_tokens, None);
        assert_eq!(report.counters.reasoning_tokens, None);
    }

    #[test]
    fn drops_subset_totals_while_retaining_saturated_buckets() {
        let values = [
            MAX_SAFE_INTEGER,
            MISSING,
            MAX_SAFE_INTEGER,
            MISSING,
            MISSING,
            MISSING,
            1.0,
            2.0,
            MISSING,
            MISSING,
            MISSING,
            MISSING,
        ];
        assert_eq!(
            add_usage_counter_sets(&values),
            [MAX_SAFE_INTEGER, 2.0, MISSING, MISSING, MISSING, MISSING, 1.0],
        );
    }

    #[test]
    fn rejects_nonfinite_typed_reports() {
        let rejected = sum_usage_counters([UsageCounters {
            input_tokens: Some(f64::NEG_INFINITY),
            ..UsageCounters::default()
        }]);
        assert_eq!(rejected.err().map(|report| report.invalid_fields), Some(1));
    }

    #[test]
    fn saturates_at_each_addition_for_javascript_compatibility() {
        assert_eq!(sum_budget_buckets(&[0.25, -1.0, 0.0]), MAX_SAFE_INTEGER - 1.0);
        assert_eq!(sum_budget_buckets(&[1.0, f64::NAN]), MAX_SAFE_INTEGER);
    }

    #[test]
    fn budgets_the_larger_call_or_attempt_contribution_and_signals_overflow() {
        assert_eq!(fold_usage_budget(7.0, 20.0, 15.0), 27.0);
        assert_eq!(fold_usage_budget(7.0, MISSING, 9.0), 16.0);
        assert_eq!(fold_usage_budget(7.0, MISSING, MISSING), MISSING);
        assert_eq!(fold_usage_budget(MAX_SAFE_INTEGER, 0.0, MISSING), MAX_SAFE_INTEGER);
        assert_eq!(fold_usage_budget(MAX_SAFE_INTEGER, 1.0, MISSING), f64::INFINITY);
        assert_eq!(fold_usage_budget(0.0, 3.0, f64::NAN), f64::INFINITY);
    }
}

pub mod lifecycle;
