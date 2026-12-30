//! Public provider-author checks against a real session with offline fixture adapters.
pub use crate::core::testkit::runner::{
    CheckStatus, ProviderConformanceCaseInput, ProviderConformanceCheck, ProviderConformanceReport,
    ProviderConformanceScenario,
};
use crate::{
    Error, Report, Session,
    core::testkit::{
        defaults::{CASE_TIMEOUT_MS, PROMPT},
        runner::{GenerationChecks, GenerationEvidence},
    },
};
use std::{sync::Arc, time::Duration};

/// A freshly opened session with the candidate registered for the requested scenario.
pub struct ProviderConformanceCase {
    session: Session,
    expected: Option<u64>,
    timeout: Duration,
}
impl ProviderConformanceCase {
    /// Use a five-second case deadline and no exact-total assertion.
    pub fn new(session: Session) -> Self {
        Self {
            session,
            expected: None,
            timeout: Duration::from_millis(CASE_TIMEOUT_MS),
        }
    }

    /// Expect an exact token bill in the success scenario.
    pub fn expected_total_tokens(mut self, total: u64) -> Self {
        self.expected = Some(total);
        self
    }

    /// Set a time limit including the first read and the final report.
    pub fn timeout(mut self, deadline: Duration) -> Self {
        self.timeout = deadline;
        self
    }

    async fn run(mut self) -> Result<(GenerationEvidence, Arc<Report>, Option<u64>), Error> {
        let mut run = self.session.stream(PROMPT);
        let mut proof = GenerationEvidence::default();
        while let Some(event) = run.next().await {
            proof.observe(&event?);
        }
        let output = run.finish().await?;
        Ok((proof, output.report, self.expected))
    }
}

/// Check successful event order, complete usage and missing usage. Uses a fresh session
/// for each scenario. Errors from the fixture, timeout and provider become failed checks.
pub async fn run_provider_conformance_suite(
    mut create: impl FnMut(ProviderConformanceCaseInput) -> Result<ProviderConformanceCase, Error>,
) -> Result<ProviderConformanceReport, Error> {
    let mut checks = GenerationChecks::default();
    for scenario in [
        ProviderConformanceScenario::Success,
        ProviderConformanceScenario::MissingUsage,
    ] {
        let result = match create(scenario.input()) {
            Ok(case) => tokio::time::timeout(case.timeout, case.run())
                .await
                .ok()
                .and_then(Result::ok),
            Err(_) => None,
        };
        match result {
            Some((proof, report, expected)) => checks.push(scenario, Some((proof, &report, expected))),
            None => checks.push(scenario, None),
        }
    }
    checks.finish().map_err(|e| Error::host(e.to_string()))
}
