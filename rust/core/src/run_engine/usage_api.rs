//! Typed usage evidence for custom providers. Missing buckets stay absent.
mod summarize;
pub use super::report::CoverageCounts as UsageCoverageSummary;
use super::{agent::Usage, usage};
use crate::accounting::{self, UsageCounters, classification};
use serde::{Deserialize, Deserializer, Serialize};
pub use summarize::{
    AttemptEvidence, CallUsage, UsageSummary, UsageTotals, classify_usage_coverage,
    possibly_billed_attempts_without_usage, summarize_model_call_usage,
};

impl<'de> Deserialize<'de> for Usage {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        let row = crate::model::UsageCounters::deserialize(input)?;
        Ok(Self::from(&row))
    }
}

/// A token bucket, in the same order as the provider usage object.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CounterField {
    /// Uncached prompt.
    InputTokens,
    /// Generated tokens including reasoning.
    OutputTokens,
    /// Overall cost reported by the provider.
    TotalTokens,
    /// Prompt read from cache.
    CacheReadTokens,
    /// Prompt written to cache.
    CacheWriteTokens,
    /// Reasoning subset of output.
    ReasoningTokens,
}

impl CounterField {
    fn invalid(mask: u8) -> impl Iterator<Item = Self> {
        use CounterField::{
            CacheReadTokens, CacheWriteTokens, InputTokens, OutputTokens, ReasoningTokens, TotalTokens,
        };
        [
            InputTokens,
            OutputTokens,
            TotalTokens,
            CacheReadTokens,
            CacheWriteTokens,
            ReasoningTokens,
        ]
        .into_iter()
        .zip([1, 2, 4, 8, 16, 32])
        .filter_map(move |(field, bit)| (mask & bit != 0).then_some(field))
    }
}

/// Validated provider usage. Validation retains every usable bucket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageValidationResult {
    /// Accepted counters, empty if none were valid.
    pub reported: Usage,
    /// Invalid values first, then inconsistent relationships.
    pub invalid_fields: Vec<CounterField>,
    /// Input and output are known and the report is valid.
    pub complete: bool,
    /// An exact sum exceeded the SDK's safe integer range.
    pub overflow: bool,
}

/// Aggregate of validated counters. An empty input yields empty counters without overflow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct UsageAdditionResult {
    /// Sums, omitting a total when some contribution has none.
    pub counters: Usage,
    /// One or more buckets saturated.
    pub overflow: bool,
}

/// Invalid or inconsistent counters cannot participate in a sum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidUsage;

impl std::fmt::Display for InvalidUsage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(classification::INVALID)
    }
}
impl std::error::Error for InvalidUsage {}

impl Usage {
    fn raw(self) -> UsageCounters {
        usage::read(&self.into())
    }

    /// Whether a field was supplied, including an explicit zero or malformed provider field.
    pub fn has_counters(self) -> bool {
        self.raw().has_any()
    }

    /// Check integers and relationships. Pass false to preserve an absent total.
    /// Normalizing a complete provider bill derives a missing total from disjoint buckets.
    pub fn validate(self, normalize: bool) -> UsageValidationResult {
        let row = self.raw().validate(normalize);
        let invalid = CounterField::invalid(row.invalid_fields).chain(CounterField::invalid(row.invalid_relationships));
        UsageValidationResult {
            reported: converted(row.counters),
            invalid_fields: invalid.collect(),
            complete: row.complete,
            overflow: row.overflow,
        }
    }
}

fn converted(counters: UsageCounters) -> Usage {
    Usage::from(&usage::projected(counters))
}

/// Add validated rows, saturating each counter at the last exact SDK integer.
pub fn add_usage_counters(values: &[Usage]) -> Result<UsageAdditionResult, InvalidUsage> {
    let sum = accounting::sum_usage_counters(values.iter().map(|value| value.raw())).map_err(|_| InvalidUsage)?;
    Ok(UsageAdditionResult {
        counters: converted(sum.counters),
        overflow: sum.overflow,
    })
}
