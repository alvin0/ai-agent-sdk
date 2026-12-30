//! Usage reporting for embedding providers, which have no output-token bucket.

mod counters;
use super::engine::{Counters, Coverage};
use crate::accounting::{MAX_SAFE_INTEGER, is_safe_integer};
pub use counters::{CounterKey, has_counters};
use std::{collections::HashSet, fmt};

const INVALID_INPUT: u8 = 1;
const INVALID_TOTAL: u8 = 2;
const OVERFLOW: u8 = 4;
const MISSING: f64 = f64::NEG_INFINITY;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmbeddingUsageValidation {
    pub input_tokens: Option<f64>,
    pub total_tokens: Option<f64>,
    pub invalid_fields: u8,
    pub overflow: bool,
}

impl EmbeddingUsageValidation {
    fn malformed(self) -> bool {
        self.invalid_fields != 0 || self.overflow || self.input_tokens.is_none()
    }

    pub(crate) fn public_record(self) -> serde_json::Value {
        use serde_json::json;
        let invalid_fields = self
            .invalid_keys()
            .into_iter()
            .map(CounterKey::name)
            .collect::<Vec<_>>();
        let mut report = json!({
            "invalidFields": invalid_fields, "complete": self.complete(), "overflow": self.overflow,
        });
        if let (Some(evidence), Some(report)) = (self.reported(), report.as_object_mut()) {
            let mut counters = serde_json::Map::from_iter([("inputTokens".into(), json!(evidence.input_tokens))]);
            if let Some(total) = evidence.total_tokens {
                counters.insert("totalTokens".into(), json!(total));
            }
            report.insert("reported".into(), serde_json::Value::Object(counters));
        }
        report
    }

    /// Numeric representation shared by the Native and WASM adapters.
    pub fn encode(self) -> [f64; 3] {
        let flags = self.invalid_fields | if self.overflow { OVERFLOW } else { 0 };
        [
            self.input_tokens.unwrap_or(f64::NAN),
            self.total_tokens.unwrap_or(f64::NAN),
            f64::from(flags),
        ]
    }
}

pub fn normalize_embedding_usage(input: Option<f64>, total: Option<f64>) -> EmbeddingUsageValidation {
    let input_tokens = input.filter(|value| valid_counter(*value));
    let mut total_tokens = total.filter(|value| valid_counter(*value));
    let mut invalid_fields = 0;
    if input.is_some() && input_tokens.is_none() {
        invalid_fields |= INVALID_INPUT;
    }
    if total.is_some() && total_tokens.is_none() {
        invalid_fields |= INVALID_TOTAL;
    }
    if matches!((input_tokens, total_tokens), (Some(input), Some(total)) if total < input) {
        total_tokens = None;
        invalid_fields |= INVALID_TOTAL;
    }
    EmbeddingUsageValidation {
        input_tokens,
        total_tokens,
        invalid_fields,
        overflow: [input, total]
            .into_iter()
            .flatten()
            .any(|value| value > MAX_SAFE_INTEGER),
    }
}

pub(crate) fn coverage(batches: f64, readable: f64) -> &'static str {
    counters::coverage_kind(batches, readable).name()
}

fn valid_counter(value: f64) -> bool {
    value >= 0.0 && is_safe_integer(value)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidEmbeddingUsageRows;

impl fmt::Display for InvalidEmbeddingUsageRows {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid embedding usage rows")
    }
}

impl std::error::Error for InvalidEmbeddingUsageRows {}

/// A bounded batch of usage metadata updates the running counters in dispatch order.
/// The rollup does not retain evidence rows or any provider payload.
#[derive(Debug)]
pub struct EmbeddingUsageRollup {
    input_count: f64,
    distinct_indexes: HashSet<u64>,
    inputs_from_provider: f64,
    batches_with_usage: f64,
    provider_attempts: f64,
    input_tokens: f64,
    total_tokens: f64,
    missing_total: bool,
}

impl EmbeddingUsageRollup {
    pub fn new(input_count: f64) -> Self {
        Self {
            input_count: if valid_counter(input_count) && input_count > 0.0 {
                input_count
            } else {
                0.0
            },
            distinct_indexes: HashSet::new(),
            inputs_from_provider: 0.0,
            batches_with_usage: 0.0,
            provider_attempts: 0.0,
            input_tokens: 0.0,
            total_tokens: 0.0,
            missing_total: false,
        }
    }

    /// Each row is [attempts, input or -Infinity, total or -Infinity, usage present].
    /// Returns warning codes in row order, where 0 is none, 1 is absent and 2 is malformed.
    pub fn offer(&mut self, words: &[f64]) -> Result<Vec<u8>, InvalidEmbeddingUsageRows> {
        let rows = usage_rows(words)?;
        let mut warnings = Vec::new();
        warnings
            .try_reserve_exact(rows.len())
            .map_err(|_| InvalidEmbeddingUsageRows)?;
        warnings.extend(rows.iter().map(|row| self.offer_row(*row)));
        Ok(warnings)
    }

    pub(crate) fn offer_row(&mut self, [attempts, input, total, present]: [f64; 4]) -> u8 {
        if valid_counter(attempts) && attempts > 0.0 {
            self.provider_attempts += attempts;
        }
        if present == 0.0 {
            return 1;
        }
        let validation = normalize_embedding_usage(decode_field(input), decode_field(total));
        if !validation.overflow
            && let Some(input_tokens) = validation.input_tokens
        {
            self.batches_with_usage += 1.0;
            self.input_tokens += input_tokens;
            if let Some(total_tokens) = validation.total_tokens {
                self.total_tokens += total_tokens;
            } else {
                self.missing_total = true;
            }
        }
        if validation.malformed() { 2 } else { 0 }
    }

    pub fn add_indexes(&mut self, indexes: &[f64]) {
        for &index in indexes {
            if index < 0.0 || index >= self.input_count || index.fract() != 0.0 {
                continue;
            }
            // JS Set compares signed zeros as the same index.
            if self.distinct_indexes.insert(index.abs().to_bits()) {
                self.inputs_from_provider += 1.0;
            }
        }
    }

    pub(crate) fn totals(&self, batches: f64) -> Totals {
        let status = counters::coverage_kind(batches, self.batches_with_usage);
        Totals {
            status,
            readable: self.batches_with_usage,
            attempts: self.provider_attempts,
            provider: self.inputs_from_provider,
            tokens: (status == Coverage::Complete).then_some(Counters {
                input_tokens: Some(self.input_tokens),
                total_tokens: (!self.missing_total).then_some(self.total_tokens),
            }),
        }
    }

    /// Coverage (0 missing, 1 partial, 2 complete), readable batches, attempts,
    /// input tokens, total tokens (NaN when a readable batch omitted total), and provider inputs.
    pub fn finish(&self, batches: f64) -> [f64; 6] {
        let coverage = match counters::coverage_kind(batches, self.batches_with_usage) {
            Coverage::Complete => 2.0,
            Coverage::Partial => 1.0,
            Coverage::Missing => 0.0,
        };
        [
            coverage,
            self.batches_with_usage,
            self.provider_attempts,
            self.input_tokens,
            if self.missing_total {
                f64::NAN
            } else {
                self.total_tokens
            },
            self.inputs_from_provider,
        ]
    }
}

pub(crate) struct Totals {
    pub(crate) status: Coverage,
    pub(crate) readable: f64,
    pub(crate) attempts: f64,
    pub(crate) provider: f64,
    pub(crate) tokens: Option<Counters>,
}

pub(crate) fn report(rollup: &EmbeddingUsageRollup, count: f64, input_count: f64) -> serde_json::Value {
    use serde_json::{Map, Value, json};
    let Totals {
        status,
        readable,
        attempts,
        provider,
        tokens,
    } = rollup.totals(count);
    let mut report = Map::from_iter([("status".into(), json!(status.name()))]);
    if let Some(evidence) = tokens {
        let mut counters = Map::from_iter([(CounterKey::Input.name().into(), json!(evidence.input_tokens))]);
        if let Some(total) = evidence.total_tokens {
            counters.insert(CounterKey::Total.name().into(), json!(total));
        }
        report.insert("tokens".into(), Value::Object(counters));
    }
    report.extend([
        ("batches".into(), json!(count)),
        ("batchesWithUsage".into(), json!(readable)),
        ("providerAttempts".into(), json!(attempts)),
        ("inputsFromCache".into(), json!(input_count - provider)),
        ("inputsFromProvider".into(), json!(provider)),
    ]);
    Value::Object(report)
}

/// Fold a small logical call in one pass over its metadata. The input starts
/// with four fields per reported batch followed by the provider item indexes.
pub fn embedding_usage_rollup_once(
    input_count: f64,
    batch_rows: f64,
    words: &[f64],
) -> Result<Vec<f64>, InvalidEmbeddingUsageRows> {
    if !(0.0..=128.0).contains(&batch_rows) || batch_rows.fract() != 0.0 {
        return Err(InvalidEmbeddingUsageRows);
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the checked batch count is an integer from zero through 128"
    )]
    let count = usize::from(batch_rows as u16);
    let (rows, indexes) = words.split_at_checked(count * 4).ok_or(InvalidEmbeddingUsageRows)?;
    if indexes.len() > 1024 {
        return Err(InvalidEmbeddingUsageRows);
    }
    let rows = usage_rows(rows)?;
    let mut rollup = EmbeddingUsageRollup::new(input_count);
    let mut output = Vec::with_capacity(6 + count);
    output.resize(6, 0.0);
    output.extend(rows.iter().map(|row| f64::from(rollup.offer_row(*row))));
    rollup.add_indexes(indexes);
    let (header, _) = output.split_at_mut_checked(6).ok_or(InvalidEmbeddingUsageRows)?;
    header.copy_from_slice(&rollup.finish(batch_rows));
    Ok(output)
}

fn usage_rows(words: &[f64]) -> Result<&[[f64; 4]], InvalidEmbeddingUsageRows> {
    let (rows, rest) = words.as_chunks::<4>();
    if !rest.is_empty() || rows.iter().any(|[_, _, _, present]| !matches!(*present, 0.0 | 1.0)) {
        return Err(InvalidEmbeddingUsageRows);
    }
    Ok(rows)
}

fn decode_field(value: f64) -> Option<f64> {
    (value != MISSING).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::{
        EmbeddingUsageRollup, InvalidEmbeddingUsageRows, MAX_SAFE_INTEGER, MISSING, normalize_embedding_usage,
    };

    #[test]
    fn normalizes_each_counter_without_inventing_a_total() {
        let zero = normalize_embedding_usage(Some(-0.0), None);
        let [input, total, flags] = zero.encode();
        assert!(input.is_sign_negative());
        assert!(total.is_nan());
        assert_eq!(flags, 0.0);

        let inconsistent = normalize_embedding_usage(Some(4.0), Some(3.0));
        assert_eq!(inconsistent.invalid_fields, 2);
        assert_eq!(inconsistent.input_tokens, Some(4.0));
        assert_eq!(inconsistent.total_tokens, None);
        let overflow = normalize_embedding_usage(Some(f64::INFINITY), Some(f64::NEG_INFINITY));
        assert!(overflow.overflow);
        assert_eq!(overflow.invalid_fields, 3);
    }

    #[test]
    fn folds_in_javascript_order_without_saturating_reported_sums() -> Result<(), InvalidEmbeddingUsageRows> {
        let mut rollup = EmbeddingUsageRollup::new(6.0);
        assert_eq!(
            rollup.offer(&[MAX_SAFE_INTEGER, MAX_SAFE_INTEGER, MAX_SAFE_INTEGER, 1.0])?,
            [0]
        );
        assert_eq!(rollup.offer(&[1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0])?, [0, 0]);
        rollup.add_indexes(&[-0.0, 2.0, 2.5, -1.0, 6.0, f64::NAN]);
        rollup.add_indexes(&[0.0, 2.0, 4.0]);
        let rounded = MAX_SAFE_INTEGER + 1.0;
        assert_eq!(rollup.finish(3.0), [2.0, 3.0, rounded, rounded, rounded, 3.0]);
        Ok(())
    }

    #[test]
    fn rejects_bad_row_frames_before_any_mutation() -> Result<(), InvalidEmbeddingUsageRows> {
        let mut rollup = EmbeddingUsageRollup::new(3.0);
        assert_eq!(
            rollup.offer(&[9.0, 2.0, 3.0, 1.0, 2.0, MISSING, MISSING, 8.0]),
            Err(InvalidEmbeddingUsageRows)
        );
        assert_eq!(
            rollup.offer(&[
                1.0,
                3.0,
                2.0,
                1.0,
                3.0,
                MISSING,
                MISSING,
                0.0,
                -1.0,
                f64::INFINITY,
                8.0,
                1.0
            ])?,
            [2, 1, 2]
        );
        let [coverage, readable, attempts, input, total, provider] = rollup.finish(3.0);
        assert_eq!(
            [coverage, readable, attempts, input, provider],
            [1.0, 1.0, 4.0, 3.0, 0.0]
        );
        assert!(total.is_nan());
        Ok(())
    }
}
