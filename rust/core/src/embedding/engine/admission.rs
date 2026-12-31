//! Both the eager SDK request and the standalone lazy validator traverse these checks.
use super::{EmbeddingError, Input, Issue, Purpose, Settings, Truncation};
use crate::embedding::{
    errors,
    request::{CapabilityDecision, CapabilityFact, request_capabilities},
};

/// Access to request facts, requested in validation order.
pub(crate) trait Facts {
    type Error;
    fn purpose(&self) -> Result<Option<Purpose>, Self::Error>;
    fn empty(&self) -> Result<bool, Self::Error>;
    fn empty_items(&mut self) -> Result<Vec<u32>, Self::Error>;
    fn width(&mut self) -> Result<Option<f64>, Self::Error>;
    fn capability(&mut self, query: CapabilityFact) -> Result<bool, Self::Error>;
    fn compatible(&self) -> Result<bool, Self::Error>;
}

fn invalid(message: impl Into<String>) -> EmbeddingError {
    EmbeddingError::Request(Issue::new(errors::REQUEST_INVALID, message))
}

/// Stop before reading any downstream fact of a rejected request.
pub(crate) fn inspect<F: Facts>(source: &mut F) -> Result<Result<Purpose, EmbeddingError>, F::Error> {
    let Some(purpose) = source.purpose()? else {
        return Ok(Err(invalid(
            "Embedding purpose must be \"retrieval-query\" or \"retrieval-document\"",
        )));
    };
    if source.empty()? {
        return Ok(Err(invalid("Embedding request carries no input values")));
    }
    let empty = source.empty_items()?;
    if !empty.is_empty() {
        let message = format!("Embedding input is empty at {} item(s)", empty.len());
        let issue = Issue::new(errors::REQUEST_INVALID, message).items(empty);
        return Ok(Err(EmbeddingError::Request(issue)));
    }
    let width = source.width()?;
    let decision = request_capabilities(width, |query| source.capability(query))?;
    if let Some(error) = refused(decision, width) {
        return Ok(Err(error));
    }
    if !source.compatible()? {
        return Ok(Err(EmbeddingError::Request(Issue::new(
            errors::SPACE_INCOMPATIBLE,
            "Expected embedding space is incompatible with the prepared call",
        ))));
    }
    Ok(Ok(purpose))
}

fn refused(decision: CapabilityDecision, width: Option<f64>) -> Option<EmbeddingError> {
    let issue = match decision {
        CapabilityDecision::Accept => return None,
        CapabilityDecision::MalformedDimension => {
            return Some(invalid("Embedding dimensions must be a positive integer"));
        }
        CapabilityDecision::UnsupportedDimension => Issue::new(
            errors::DIMENSIONS_UNSUPPORTED,
            format!(
                "Embedding model does not support {} dimensions",
                ryu_js::Buffer::new().format(width.unwrap_or_default())
            ),
        ),
        CapabilityDecision::UnsupportedTruncation => Issue::new(
            errors::TRUNCATION_UNSUPPORTED,
            "Provider route exposes no truncation parameter",
        ),
    };
    Some(EmbeddingError::Request(issue))
}

pub(super) struct Captured<'a> {
    pub settings: &'a Settings,
    pub purpose: Option<Purpose>,
    pub inputs: &'a [Input],
    pub space: &'a str,
}

impl Facts for Captured<'_> {
    type Error = EmbeddingError;

    fn purpose(&self) -> Result<Option<Purpose>, Self::Error> {
        Ok(self.purpose)
    }

    fn empty(&self) -> Result<bool, Self::Error> {
        Ok(self.inputs.is_empty())
    }

    fn empty_items(&mut self) -> Result<Vec<u32>, Self::Error> {
        Ok((0..)
            .zip(self.inputs)
            .filter_map(|(i, input)| (input.bytes == 0).then_some(i))
            .collect())
    }

    fn width(&mut self) -> Result<Option<f64>, Self::Error> {
        Ok(self.settings.dimensions)
    }

    fn capability(&mut self, query: CapabilityFact) -> Result<bool, Self::Error> {
        let settings = self.settings;
        Ok(match query {
            CapabilityFact::WidthDeclared => settings.supported_dimensions.is_some(),
            CapabilityFact::WidthAccepted => settings
                .supported_dimensions
                .as_ref()
                .is_some_and(|v| v.contains(&settings.dimensions.unwrap_or(f64::NAN))),
            CapabilityFact::AllowsTruncation => settings.truncation == Truncation::Allow,
            CapabilityFact::TruncationUnsupported => settings.truncation_unsupported,
        })
    }

    fn compatible(&self) -> Result<bool, Self::Error> {
        use super::ExpectedSpace;
        Ok(match &self.settings.expected_space {
            ExpectedSpace::Any => true,
            ExpectedSpace::Invalid => false,
            ExpectedSpace::Id(expected) => expected == self.space,
        })
    }
}

pub(crate) fn oversized(limit: f64, tokens: f64) -> bool {
    tokens > limit
}

pub(crate) fn lengths(limit: f64, indexes: Vec<u32>) -> Result<(), EmbeddingError> {
    if indexes.is_empty() {
        return Ok(());
    }
    let display = ryu_js::Buffer::new().format(limit).to_owned();
    let message = format!("Embedding input exceeds the declared limit of {display} tokens");
    Err(EmbeddingError::Limit(
        Issue::new(errors::INPUT_TOO_LARGE, message).items(indexes).limit(limit),
    ))
}
