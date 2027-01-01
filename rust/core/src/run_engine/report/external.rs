//! Application-supplied bills for runs performed outside the team.
use super::{CoverageCounts, OwnedUsageReport};
use crate::run_engine::agent::Usage;

impl OwnedUsageReport {
    /// The caller supplies the reported counters, coverage and authority of one run.
    /// Estimates and a budget subtotal are absent unless explicitly supplied.
    pub fn new(reported: Usage, coverage: CoverageCounts, authoritative: bool) -> Self {
        Self {
            reported: reported.into(),
            estimated: None,
            budget_tokens: None,
            coverage,
            authoritative,
        }
    }

    /// Attach an estimate without changing the provider's reported counters.
    pub fn with_estimate(mut self, estimate: Usage) -> Self {
        self.estimated = Some(estimate.into());
        self
    }

    /// Attach a known budget subtotal. Zero is distinct from an unknown amount.
    pub fn with_budget_tokens(mut self, tokens: u64) -> Self {
        self.budget_tokens = Some(tokens.into());
        self
    }
}
