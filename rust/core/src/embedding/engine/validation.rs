use super::{EmbeddingError, Input, Issue, Purpose, Settings, Truncation};
use crate::embedding::{cache, errors, validation};

/// Detached observations from one vector. Values stay with the host.
#[derive(Clone, Copy, Debug)]
pub struct VectorFacts {
    /// Original position supplied by the provider.
    pub index: f64,
    /// Number of entries, absent for invalid storage.
    pub width: Option<f64>,
    /// First non-finite coordinate, if present.
    pub invalid: Option<u32>,
    /// Whether truncation was explicitly reported.
    pub truncated: bool,
}

impl VectorFacts {
    /// Inspect a provider or cache vector without moving or narrowing it.
    pub fn read(index: u32, values: &[f64], truncated: bool) -> Self {
        Self {
            index: f64::from(index),
            width: Some(length(values)),
            invalid: validation::first_invalid_value(values),
            truncated,
        }
    }

    /// A cache fault or malformed entry never prevents provider dispatch.
    pub fn cacheable(&self, dimensions: f64) -> bool {
        self.width
            .is_some_and(|width| cache::cache_extent(width, Some(dimensions)))
            && self.invalid.is_none()
    }
}

pub(super) fn length<T>(items: &[T]) -> f64 {
    u32::try_from(items.len()).map_or(f64::INFINITY, f64::from)
}

/// Validate declared constraints before any estimate or cache access.
pub(super) fn validate(
    settings: &Settings,
    purpose: Option<Purpose>,
    inputs: &[Input],
    space: &str,
) -> Result<Purpose, EmbeddingError> {
    let identity = &settings.profile.compatibility_identity;
    if let Some(group) = &settings.group
        && group != identity
    {
        return Err(EmbeddingError::Configuration(format!(
            "embedding fallback group declares compatibility identity \"{group}\" but route \"{}\" resolved \"{}\"",
            settings.provider, identity,
        )));
    }
    super::admission::inspect(&mut super::admission::Captured {
        settings,
        purpose,
        inputs,
        space,
    })?
}

pub(super) fn lengths(limit: f64, estimates: impl Iterator<Item = f64>) -> Result<(), EmbeddingError> {
    let indexes = (0..)
        .zip(estimates)
        .filter_map(|(i, n)| super::admission::oversized(limit, n).then_some(i))
        .collect();
    super::admission::lengths(limit, indexes)
}

/// Vector count and membership precede every check of a coordinate.
pub fn indexes(expected: &[f64], actual: &[f64]) -> Result<(), EmbeddingError> {
    if actual.len() != expected.len() {
        let message = format!(
            "Provider returned {} vectors for {} inputs",
            actual.len(),
            expected.len()
        );
        return Err(EmbeddingError::InvalidVector(Issue::new(
            errors::VECTOR_COUNT_MISMATCH,
            message,
        )));
    }
    if !validation::valid_vector_indexes(expected, actual) {
        return Err(EmbeddingError::InvalidVector(Issue::new(
            errors::VECTOR_INDEX_INVALID,
            "Provider returned a duplicate, missing or out-of-range vector index",
        )));
    }
    Ok(())
}

/// Check shape, values, width and truncation after index admission.
pub fn vectors(
    facts: &[VectorFacts],
    dimensions: Option<f64>,
    truncation: Truncation,
) -> Result<Vec<u32>, EmbeddingError> {
    for fact in facts {
        if fact.width.is_none() {
            let issue = Issue::new(
                errors::RESPONSE_MALFORMED,
                "Provider returned a vector whose values are not an array",
            );
            return Err(EmbeddingError::InvalidVector(issue.items(vec![number(fact.index)?])));
        }
        if fact.invalid.is_some() {
            let mut issue = Issue::new(
                errors::VECTOR_VALUE_INVALID,
                "Provider returned a vector containing a non-finite value",
            );
            issue.position = fact.invalid;
            return Err(EmbeddingError::InvalidVector(issue.items(vec![number(fact.index)?])));
        }
    }
    if let Some(expected) = dimensions
        && let Some(fact) = facts.iter().find(|v| v.width != dimensions)
    {
        let actual = fact.width.ok_or_else(EmbeddingError::protocol)?;
        let message = format!("Provider returned a {actual}-dimensional vector, expected {expected}");
        let issue = Issue::new(errors::VECTOR_DIMENSIONS_MISMATCH, message)
            .items(vec![number(fact.index)?])
            .limit(expected);
        return Err(EmbeddingError::InvalidVector(issue));
    }
    let truncated = facts
        .iter()
        .filter(|v| v.truncated)
        .map(|v| number(v.index))
        .collect::<Result<Vec<_>, _>>()?;
    if !truncated.is_empty() && truncation == Truncation::Reject {
        let issue = Issue::new(
            errors::RESPONSE_MALFORMED,
            "Provider reported truncation although truncation was rejected",
        );
        return Err(EmbeddingError::InvalidVector(issue.items(truncated)));
    }
    Ok(truncated)
}

// Positions are exact integers in the u32 range. Extract those bits without a narrowing cast.
pub(crate) fn number(value: f64) -> Result<u32, EmbeddingError> {
    if !(0.0..=f64::from(u32::MAX)).contains(&value) || value.fract() != 0.0 {
        return Err(EmbeddingError::protocol());
    }
    let [_, _, _, _, a, b, c, d] = (value + 4_503_599_627_370_496.0).to_be_bytes();
    Ok(u32::from_be_bytes([a, b, c, d]))
}
