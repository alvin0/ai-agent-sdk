//! Shared provider conformance policies. Callers can exercise a real independent session.
use super::{check, defaults::FAILURE_SENTINEL, report, usage};
use crate::run_engine::agent::{Coverage, Event, Report};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Generation scenario selected by the runner.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum ProviderConformanceScenario {
    /// A successful stream with a final bill.
    Success,
    /// A successful stream without a usage chunk.
    MissingUsage,
}

/// Identity requested by a provider-author fixture.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConformanceCaseInput {
    /// Expected behavior of the fixture.
    pub scenario: ProviderConformanceScenario,
    /// Provider id.
    pub id: String,
    /// Registration route.
    pub route: String,
    /// Sentinel for the fixture. Error reporting may never leak this value.
    pub private_sentinel: &'static str,
}

pub(crate) fn labels(scenario: &str) -> (String, String) {
    (format!("case-{scenario}"), format!("route-{scenario}"))
}

impl ProviderConformanceScenario {
    /// Generate the ids and private test value supplied to the fixture.
    pub fn input(self) -> ProviderConformanceCaseInput {
        let (id, route) = labels(super::string(Some(&json!(self))));
        ProviderConformanceCaseInput {
            scenario: self,
            id,
            route,
            private_sentinel: FAILURE_SENTINEL,
        }
    }
}

/// Whether a conformance check was met.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    /// All checked conditions were met.
    Passed,
    /// An assertion, fixture or deadline failed.
    Failed,
}

/// A single support-safe check result.
#[derive(Serialize, Deserialize)]
pub struct ProviderConformanceCheck {
    /// Stable case identifier.
    pub id: String,
    /// Outcome.
    pub status: CheckStatus,
    /// Public diagnostic, omitting private fixture and provider errors.
    pub message: String,
}

/// Results of the generation checks that the standalone runner performed.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConformanceReport {
    /// Report schema version.
    pub schema_version: u32,
    /// Aggregate outcome.
    pub status: CheckStatus,
    /// Successful checks.
    pub passed: u32,
    /// Unsuccessful checks.
    pub failed: u32,
    /// Outcomes in the same order as the TypeScript runner.
    pub checks: Vec<ProviderConformanceCheck>,
}

/// Ordered stream observations from an isolated session.
#[derive(Default)]
pub struct GenerationEvidence {
    delta: bool,
    last_usage: bool,
}
impl GenerationEvidence {
    /// Inspect one event before the next network read.
    pub fn observe(&mut self, event: &Event) {
        // The public Rust stream interleaves span and turn lifecycle events with
        // the generated output. Only the output sequence is compared here.
        match event {
            Event::TextDelta { .. } => {
                self.delta = true;
                self.last_usage = false;
            }
            Event::Usage(_) => self.last_usage = true,
            _ => {}
        }
    }
}

/// Apply shared stream-order and accounting rules to the evidence collected for each run.
#[derive(Default)]
pub struct GenerationChecks(Vec<Value>);

impl GenerationChecks {
    /// Include stream and bill evidence. None reports an unrecoverable fixture failure for the case.
    pub fn push(
        &mut self,
        scenario: ProviderConformanceScenario,
        evidence: Option<(GenerationEvidence, &Report, Option<u64>)>,
    ) {
        let status = |id: &str, ok: bool| check(&json!({"id":id,"failed":!ok}));
        let bill = |kind: &str| {
            evidence
                .as_ref()
                .is_some_and(|(_, report, expected)| check_usage(report, *expected, kind))
        };
        match scenario {
            ProviderConformanceScenario::Success => {
                let ordered = evidence
                    .as_ref()
                    .is_some_and(|(row, _, _)| super::order(row.delta, row.last_usage).is_ok());
                self.0.push(status("success-stream-order", ordered));
                self.0.push(status("complete-usage", bill("complete")));
            }
            ProviderConformanceScenario::MissingUsage => self.0.push(status("missing-usage-honesty", bill("missing"))),
        }
    }

    /// Assemble a schema-versioned report after both cases have terminated.
    pub fn finish(self) -> Result<ProviderConformanceReport, serde_json::Error> {
        let statuses: Vec<_> = self.0.iter().filter_map(|row| row.get("status")).collect();
        let totals = report(&json!(statuses));
        let read = |key| {
            totals
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or_default()
        };
        Ok(ProviderConformanceReport {
            schema_version: read("schemaVersion"),
            passed: read("passed"),
            failed: read("failed"),
            status: serde_json::from_value(totals.get("status").cloned().unwrap_or_default())?,
            checks: serde_json::from_value(Value::Array(self.0))?,
        })
    }
}

fn check_usage(report: &Report, expected: Option<u64>, kind: &str) -> bool {
    let count = |kind| report.attempts.iter().filter(|row| row.coverage == kind).count();
    let mut data = json!({"kind":kind,"usage":{
                    "authoritative":report.authoritative,"reported":report.usage,
                    "coverage":{"complete":count(Coverage::Complete),"missing":count(Coverage::Missing)}}});
    if let Some(expected) = expected
        && let Some(object) = data.as_object_mut()
    {
        object.insert("expected".into(), json!(expected));
    }
    usage(&data).is_ok()
}
