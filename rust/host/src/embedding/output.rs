use super::{BatchResult, CacheEntry, EmbeddingError, Usage, Warning};
use ai_agent_sdk_core::embedding::engine::{Advisory, Outcome, Source, storage_vector};
use std::collections::BTreeMap;

/// One embedding with the call's usage and warnings.
#[derive(Debug)]
pub struct Embedding {
    /// Coordinates transferred directly from the provider or cache.
    pub values: Vec<f64>,
    /// Canonical space identifier.
    pub space: String,
    /// Usage including all attempts.
    pub usage: Usage,
    /// All warnings in input batch order.
    pub warnings: Vec<Warning>,
}

impl Embedding {
    /// Round to binary32 for storage.
    pub fn to_f32(&self) -> Vec<f32> {
        storage_vector(&self.values)
    }
}

/// A complete logical result, including cache hits.
#[derive(Debug)]
pub struct EmbeddingMany {
    /// Coordinates in the caller's input order.
    pub vectors: Vec<Vec<f64>>,
    /// Canonical space identifier.
    pub space: String,
    /// Usage including all attempts.
    pub usage: Usage,
    /// All warnings in input batch order.
    pub warnings: Vec<Warning>,
}

impl EmbeddingMany {
    /// Convert one vector at a time for storage.
    pub fn iter_f32(&self) -> impl Iterator<Item = Vec<f32>> + '_ {
        self.vectors.iter().map(|v| storage_vector(v))
    }

    pub(super) fn single(mut self) -> Result<Embedding, EmbeddingError> {
        let values = self.vectors.pop().ok_or_else(invalid)?;
        Ok(Embedding {
            values,
            space: self.space,
            usage: self.usage,
            warnings: self.warnings,
        })
    }
}

#[derive(Default)]
pub(super) struct Storage {
    pub hits: Vec<Option<CacheEntry>>,
    pub responses: BTreeMap<u32, BatchResult>,
}

impl Storage {
    pub fn publish(&mut self, outcome: Outcome) -> Result<EmbeddingMany, EmbeddingError> {
        let vectors = outcome
            .sources
            .into_iter()
            .map(|source| self.take(source))
            .collect::<Result<_, _>>()?;
        let mut warnings = Vec::new();
        for advisory in outcome.warnings {
            match advisory {
                Advisory::Sdk(warning) => warnings.push(warning),
                Advisory::Provider(id) => {
                    warnings.append(&mut self.responses.get_mut(&id).ok_or_else(invalid)?.warnings);
                }
            }
        }
        Ok(EmbeddingMany {
            vectors,
            space: outcome.space,
            usage: outcome.usage.try_into()?,
            warnings,
        })
    }

    fn take(&mut self, source: Source) -> Result<Vec<f64>, EmbeddingError> {
        match source {
            Source::Cache(index) => self
                .hits
                .get_mut(position(index)?)
                .and_then(Option::take)
                .map(|hit| hit.values)
                .ok_or_else(invalid),
            Source::Provider(batch, offset) => {
                let response = self.responses.get_mut(&batch).ok_or_else(invalid)?;
                let vector = response.vectors.get_mut(position(offset)?).ok_or_else(invalid)?;
                Ok(std::mem::take(&mut vector.values))
            }
        }
    }
}

pub(super) fn invalid() -> EmbeddingError {
    EmbeddingError::Configuration("invalid embedding effect".into())
}

pub(super) fn position(index: u32) -> Result<usize, EmbeddingError> {
    usize::try_from(index).map_err(|_| invalid())
}
