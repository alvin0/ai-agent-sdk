use super::{EmbeddingUsageValidation, INVALID_INPUT, INVALID_TOTAL};
use crate::embedding::engine::Coverage;

/// One of the two recognized embedding counters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterKey {
    /// Tokens used as input.
    Input,
    /// Provider's entire bill.
    Total,
}

impl CounterKey {
    /// Name used by reports and serialized evidence.
    pub fn name(self) -> &'static str {
        match self {
            Self::Input => crate::embedding::defaults::INPUT_KEY,
            Self::Total => crate::embedding::defaults::TOTAL_KEY,
        }
    }
    fn flag(self) -> u8 {
        match self {
            Self::Input => INVALID_INPUT,
            Self::Total => INVALID_TOTAL,
        }
    }
}

/// Check presence in read order. A present zero is evidence, and missing input still permits a total.
pub fn has_counters<E>(mut read: impl FnMut(CounterKey) -> Result<bool, E>) -> Result<bool, E> {
    Ok(read(CounterKey::Input)? || read(CounterKey::Total)?)
}

impl Coverage {
    /// Classify only batches actually sent. Zero readable batches gives missing coverage.
    pub fn classify(sent: u32, reported: u32) -> Self {
        coverage_kind(f64::from(sent), f64::from(reported))
    }

    /// Stable value for serialized usage.
    pub fn name(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Partial => "partial",
            Self::Complete => "complete",
        }
    }
}

pub(super) fn coverage_kind(batches: f64, readable: f64) -> Coverage {
    if readable <= 0.0 {
        Coverage::Missing
    } else if readable >= batches {
        Coverage::Complete
    } else {
        Coverage::Partial
    }
}

impl EmbeddingUsageValidation {
    /// Invalid counters in input then total order.
    pub fn invalid_keys(self) -> Vec<CounterKey> {
        [CounterKey::Input, CounterKey::Total]
            .into_iter()
            .filter(|key| self.invalid_fields & key.flag() != 0)
            .collect()
    }
    /// True when input is known and no field was malformed or lost precision.
    pub fn complete(self) -> bool {
        !self.malformed()
    }
    /// Validated evidence, only available when the input count is readable.
    pub fn reported(self) -> Option<crate::embedding::engine::Counters> {
        Some(crate::embedding::engine::Counters {
            input_tokens: Some(self.input_tokens?),
            total_tokens: self.total_tokens,
        })
    }
}
