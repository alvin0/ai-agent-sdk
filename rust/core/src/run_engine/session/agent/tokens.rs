//! Integer API for the engine's six optional counters.
use crate::{model::UsageCounters, run_engine::usage};
use serde::Serialize;
use serde_json::Value;

/// Reported tokens. Absence is distinct from a reported zero.
/// Input excludes both caches. Reasoning is part of output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Usage {
    /// Uncached prompt tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    /// Generated tokens including reasoning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    /// Provider total, or an exact total derived by the ledger.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,
    /// Tokens read from a prompt cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
    /// Tokens written to a prompt cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Reasoning tokens included in output.
    pub reasoning_tokens: Option<u64>,
    #[serde(skip)]
    invalid: [bool; 6],
}

impl Usage {
    /// Supply the two known counts. The ledger derives a missing total after validation.
    pub const fn new(input_tokens: u64, output_tokens: u64) -> Self {
        Self {
            input_tokens: Some(input_tokens),
            output_tokens: Some(output_tokens),
            total_tokens: None,
            cache_read_tokens: None,
            cache_write_tokens: None,
            reasoning_tokens: None,
            invalid: [false; 6],
        }
    }

    pub(crate) fn include(&mut self, other: Self) {
        let counters = [*self, other].map(|row| usage::validate(&row.into()).counters);
        let total = match crate::accounting::sum_usage_counters(counters) {
            Ok(sum) => sum.counters,
            Err(error) => error.counters,
        };
        *self = Self::from(&usage::projected(total));
    }
}

pub(in crate::run_engine) fn counter(value: &Value) -> Option<u64> {
    if let Some(value) = value.as_u64() {
        return Some(value);
    }
    let number = value.as_f64()?;
    if number == 0.0 {
        Some(0)
    } else {
        number.to_string().parse().ok()
    }
}

impl From<&UsageCounters> for Usage {
    fn from(raw: &UsageCounters) -> Self {
        let fields = [
            &raw.input_tokens,
            &raw.output_tokens,
            &raw.total_tokens,
            &raw.cache_read_tokens,
            &raw.cache_write_tokens,
            &raw.reasoning_tokens,
        ];
        let values = fields.map(|field| field.as_ref().and_then(counter));
        let mut invalid = [false; 6];
        for ((flag, field), number) in invalid.iter_mut().zip(fields).zip(values) {
            *flag = field.is_some() && number.is_none();
        }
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
            invalid,
        }
    }
}

impl From<Usage> for UsageCounters {
    fn from(row: Usage) -> Self {
        // Preserve rejected fields until the same validator as the wire route sees them.
        let [input, output, total, read, write, reasoning] = row.invalid;
        let field = |value: Option<u64>, invalid: bool| value.map(Value::from).or(invalid.then_some(Value::Null));
        Self {
            input_tokens: field(row.input_tokens, input),
            output_tokens: field(row.output_tokens, output),
            total_tokens: field(row.total_tokens, total),
            cache_read_tokens: field(row.cache_read_tokens, read),
            cache_write_tokens: field(row.cache_write_tokens, write),
            reasoning_tokens: field(row.reasoning_tokens, reasoning),
            ..Self::default()
        }
    }
}
