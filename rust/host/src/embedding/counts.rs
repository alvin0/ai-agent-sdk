//! One conversion between application integers and the engine's foreign numeric facts.
use super::{Coverage, EmbeddingError, output::invalid};
use ai_agent_sdk_core::embedding::engine;

/// Per-request limits. Unspecified values use declared limits or SDK defaults.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    /// Maximum item count.
    pub items: Option<u32>,
    /// Maximum estimated token count.
    pub tokens: Option<u32>,
    /// Maximum UTF-8 byte count.
    pub bytes: Option<u32>,
}

impl From<Limits> for engine::Limits {
    fn from(value: Limits) -> Self {
        Self {
            items: value.items.map(f64::from),
            tokens: value.tokens.map(f64::from),
            bytes: value.bytes.map(f64::from),
        }
    }
}

/// Token usage reported by a provider. A missing bucket stays unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    /// Known input tokens.
    pub input_tokens: Option<u64>,
    /// Known total tokens.
    pub total_tokens: Option<u64>,
}

fn numeric(value: u64) -> f64 {
    let [a, b, c, d, e, f, g, h] = value.to_be_bytes();
    let high = u32::from_be_bytes([a, b, c, d]);
    let low = u32::from_be_bytes([e, f, g, h]);
    f64::from(high).mul_add(4_294_967_296.0, f64::from(low))
}

impl From<Counters> for engine::Counters {
    fn from(value: Counters) -> Self {
        Self {
            input_tokens: value.input_tokens.map(numeric),
            total_tokens: value.total_tokens.map(numeric),
        }
    }
}

fn integer(value: f64) -> Result<u64, EmbeddingError> {
    // These are the two validated, safe-integer totals of a whole operation.
    value.to_string().parse().map_err(|_| invalid())
}

impl TryFrom<engine::Counters> for Counters {
    type Error = EmbeddingError;
    fn try_from(value: engine::Counters) -> Result<Self, Self::Error> {
        Ok(Self {
            input_tokens: value.input_tokens.map(integer).transpose()?,
            total_tokens: value.total_tokens.map(integer).transpose()?,
        })
    }
}

/// Usage aggregated over the physical requests of one call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usage {
    /// Completeness of the evidence.
    pub status: Coverage,
    /// Aggregated counts only for full coverage.
    pub tokens: Option<Counters>,
    /// Batches sent, excluding cache hits.
    pub batches: u32,
    /// Batches that returned usable evidence.
    pub batches_with_usage: u32,
    /// All sends including retries.
    pub provider_attempts: u32,
    /// Number of texts served by the cache.
    pub inputs_from_cache: u32,
    /// Number of texts sent to the provider.
    pub inputs_from_provider: u32,
}

impl TryFrom<engine::Usage> for Usage {
    type Error = EmbeddingError;
    fn try_from(value: engine::Usage) -> Result<Self, Self::Error> {
        Ok(Self {
            status: value.status,
            tokens: value.tokens.map(Counters::try_from).transpose()?,
            batches: value.batches,
            batches_with_usage: value.batches_with_usage,
            provider_attempts: value.provider_attempts,
            inputs_from_cache: value.inputs_from_cache,
            inputs_from_provider: value.inputs_from_provider,
        })
    }
}
