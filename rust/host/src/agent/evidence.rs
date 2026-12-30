//! Async application hooks for the portable evidence verifier.
use crate::Error;
use crate::core::tool_output::reduction::{
    EvidenceInput, EvidenceModelLimits, EvidenceReduction, EvidenceReply, EvidenceRequest, ProposedEvidence,
    reduce_with,
};
use std::{future::Future, pin::Pin, sync::Arc};

type Answer = Pin<Box<dyn Future<Output = Result<EvidenceReply, Error>> + Send>>;

/// A reusable source of unverified line proposals. No model is selected by default.
#[derive(Clone)]
pub struct EvidenceReducer(Arc<dyn Fn(EvidenceInput) -> Answer + Send + Sync>);

impl EvidenceReducer {
    /// Ask an async closure for a typed proposal. No byte limits are imposed on custom reducers.
    pub fn new<F, Fut>(reduce: F) -> Self
    where
        F: Fn(EvidenceInput) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<ProposedEvidence, Error>> + Send + 'static,
    {
        Self(Arc::new(move |input| {
            let candidate = reduce(input);
            Box::pin(async move { candidate.await.map(EvidenceReply::from) })
        }))
    }

    /// Send a numbered prompt to a generator. Default ceilings are 256 KiB in and 64 KiB out.
    pub fn model<F, Fut>(limits: EvidenceModelLimits, generate: F) -> Result<Self, Error>
    where
        F: Fn(EvidenceRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, Error>> + Send + 'static,
    {
        limits.validate()?;
        let generate = Arc::new(generate);
        Ok(Self(Arc::new(move |input| {
            let generate = generate.clone();
            Box::pin(async move {
                let text = generate(limits.request(input)?).await?;
                limits.parse(&text)
            })
        })))
    }

    /// Request a candidate without verifying it. Use reduce_evidence before replacing application text.
    /// A recognizable model response with invalid field types returns None.
    pub async fn reduce(&self, input: EvidenceInput) -> Result<Option<ProposedEvidence>, Error> {
        Ok(self.0(input).await?.proposal())
    }
}

/// Verify an extractive selection or return the original log. Pass an empty slice for no extra mandatory lines.
pub async fn reduce_evidence(
    input: EvidenceInput,
    reducer: &EvidenceReducer,
    required_lines: &[u32],
) -> EvidenceReduction {
    reduce_with(input, required_lines, |request| reducer.0(request)).await
}
