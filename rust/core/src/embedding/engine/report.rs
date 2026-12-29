use super::{Batch, EmbeddingError, validation::number};
use crate::embedding::usage::EmbeddingUsageRollup;

/// One provider usage report. Absent and malformed fields are distinct.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Counters {
    /// Raw input count.
    pub input_tokens: Option<f64>,
    /// Optional total.
    pub total_tokens: Option<f64>,
}

/// How many of the dispatched batches reported readable usage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coverage {
    /// No readable evidence, including a cache-only call.
    Missing,
    /// Some dispatched batches lack readable evidence.
    Partial,
    /// Every dispatched batch reported token usage.
    Complete,
}

/// Logical call totals, in dispatch order.
#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    /// Coverage of the physical sends.
    pub status: Coverage,
    /// Only complete usage is published.
    pub tokens: Option<Counters>,
    /// Number of batches sent.
    pub batches: u32,
    /// Batches with a readable input token count.
    pub batches_with_usage: u32,
    /// Physical sends including retries.
    pub provider_attempts: u32,
    /// Cache hits.
    pub inputs_from_cache: u32,
    /// Unique inputs sent to the provider.
    pub inputs_from_provider: u32,
}

/// A provider or SDK warning attached to the original item indexes.
#[derive(Debug, Clone, PartialEq)]
pub struct Warning {
    /// Stable warning code.
    pub code: String,
    /// Public warning text.
    pub message: String,
    /// Original input positions.
    pub item_indexes: Vec<u32>,
}

/// Non-fatal evidence reported by the SDK.
pub enum Notice {
    /// The provider shortened the input.
    Truncated,
    /// The provider omitted the counters.
    Missing,
    /// The counters could not be read.
    Malformed,
}

impl Notice {
    /// Stable code and public message.
    pub fn text(&self) -> (&'static str, &'static str) {
        match self {
            Self::Truncated => (
                "input-truncated",
                "provider reported that it truncated the input before embedding it",
            ),
            Self::Missing => (
                "usage-unreported",
                "provider reported no usage for this batch; no token count was assumed",
            ),
            Self::Malformed => (
                "usage-malformed",
                "provider reported usage that could not be read as embedding token counts",
            ),
        }
    }

    fn warning(self, item_indexes: Vec<u32>) -> Warning {
        let (code, message) = self.text();
        Warning {
            code: code.into(),
            message: message.into(),
            item_indexes,
        }
    }
}

/// An ordered projection over host-owned vectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Original input index of a cache hit.
    Cache(u32),
    /// Batch ordinal and offset in the provider response.
    Provider(u32, u32),
}

/// An ordered projection over host-owned provider warnings and SDK notices.
#[derive(Debug)]
pub enum Advisory {
    /// Splice this batch's provider warnings here.
    Provider(u32),
    /// Append one SDK notice here.
    Sdk(Warning),
}

/// Final verdict. No provider vector is copied through this structure.
#[derive(Debug)]
pub struct Outcome {
    /// Vector references in input order.
    pub sources: Vec<Source>,
    /// Usage rollup.
    pub usage: Usage,
    /// Warnings in publication order.
    pub warnings: Vec<Advisory>,
    /// The space of the captured generation.
    pub space: String,
}

#[derive(Default)]
pub(super) struct Report {
    pub sources: Vec<Option<Source>>,
    pub batches: Vec<Batch>,
    pub truncated: Vec<Vec<u32>>,
}

impl Report {
    pub fn finish(&mut self, rows: Vec<Option<Counters>>, space: String) -> Result<Outcome, EmbeddingError> {
        if rows.len() != self.batches.len() {
            return Err(EmbeddingError::protocol());
        }
        let count = u32::try_from(self.sources.len()).map_err(|_| EmbeddingError::protocol())?;
        let batches = u32::try_from(rows.len()).map_err(|_| EmbeddingError::protocol())?;
        let mut rollup = EmbeddingUsageRollup::new(f64::from(count));
        let mut warnings = Vec::new();
        let mut notices = Vec::new();
        for ((batch, truncated), row) in self.batches.drain(..).zip(self.truncated.drain(..)).zip(rows) {
            warnings.push(Advisory::Provider(batch.id));
            if !truncated.is_empty() {
                warnings.push(Advisory::Sdk(Notice::Truncated.warning(truncated)));
            }
            let raw = row.unwrap_or_default();
            let warning = rollup.offer_row([
                f64::from(batch.attempt),
                counter(raw.input_tokens),
                counter(raw.total_tokens),
                f64::from(row.is_some()),
            ]);
            rollup.add_indexes(&batch.indexes.iter().copied().map(f64::from).collect::<Vec<_>>());
            let notice = match warning {
                1 => Notice::Missing,
                2 => Notice::Malformed,
                _ => continue,
            };
            notices.push(Advisory::Sdk(notice.warning(batch.indexes)));
        }
        warnings.extend(notices);
        let usage = totals(&rollup, batches, count)?;
        let sources = self
            .sources
            .drain(..)
            .collect::<Option<Vec<_>>>()
            .ok_or_else(EmbeddingError::protocol)?;
        Ok(Outcome {
            sources,
            usage,
            warnings,
            space,
        })
    }
}

fn counter(value: Option<f64>) -> f64 {
    match value {
        None => f64::NEG_INFINITY,
        Some(f64::NEG_INFINITY) => f64::NAN,
        Some(n) => n,
    }
}

fn totals(rollup: &EmbeddingUsageRollup, batches: u32, count: u32) -> Result<Usage, EmbeddingError> {
    let [coverage, readable, attempts, input, total, provider] = rollup.finish(f64::from(batches));
    let status = match coverage {
        2.0 => Coverage::Complete,
        1.0 => Coverage::Partial,
        _ => Coverage::Missing,
    };
    let tokens = (status == Coverage::Complete).then_some(Counters {
        input_tokens: Some(input),
        total_tokens: (!total.is_nan()).then_some(total),
    });
    Ok(Usage {
        status,
        tokens,
        batches,
        batches_with_usage: number(readable)?,
        provider_attempts: number(attempts)?,
        inputs_from_provider: number(provider)?,
        inputs_from_cache: count - number(provider)?,
    })
}

/// Round coordinates to binary32 only on explicit request. Serde's primitive numeric
/// visitor performs the direct IEEE conversion without allocating or formatting text.
pub fn storage_vector(values: &[f64]) -> Vec<f32> {
    use serde::{
        Deserialize,
        de::value::{Error, F64Deserializer},
    };
    values
        .iter()
        .map(|&value| f32::deserialize(F64Deserializer::<Error>::new(value)).unwrap_or(f32::NAN))
        .collect()
}
