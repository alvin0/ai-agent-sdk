use super::{Counters, EmbeddingError};
use ai_agent_sdk_core::embedding::{engine, usage};
pub use usage::CounterKey;

/// Validation of a provider's raw integer embedding counters.
#[derive(Debug, PartialEq, Eq)]
pub struct UsageValidation {
    /// Input is known. Total may be absent.
    pub reported: Option<Counters>,
    /// Invalid counters in input then total order.
    pub invalid_fields: Vec<CounterKey>,
    /// Input present and all supplied fields valid.
    pub complete: bool,
    /// A value exceeds exact SDK counter precision.
    pub overflow: bool,
}

impl Counters {
    /// Whether at least one counter was supplied, including an explicit zero.
    pub fn is_reported(self) -> bool {
        let present = usage::has_counters(|key| {
            Ok::<_, std::convert::Infallible>(match key {
                CounterKey::Input => self.input_tokens.is_some(),
                CounterKey::Total => self.total_tokens.is_some(),
            })
        });
        let Ok(present) = present;
        present
    }

    /// Validate evidence without substituting zero for missing values.
    pub fn validate(self) -> Result<UsageValidation, EmbeddingError> {
        let raw = engine::Counters::from(self);
        let check = usage::normalize_embedding_usage(raw.input_tokens, raw.total_tokens);
        Ok(UsageValidation {
            invalid_fields: check.invalid_keys(),
            overflow: check.overflow,
            complete: check.complete(),
            reported: check.reported().map(Counters::try_from).transpose()?,
        })
    }
}
