//! An owned terminal record. Events deliberately exclude the private run ledger.
use super::super::{
    AttemptUsage, Delivery, ModelCallReport, OperationCounts, OperationStatus, SourceReference, SupportSafeError, Usage,
};
use crate::run_engine::report::OwnedUsageReport as RunUsageReport;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The engine's terminal accounting summary.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Report {
    #[serde(rename = "usage")]
    usage_report: RunUsageReport,
    /// Terminal record discriminator, always run-terminal-record.
    pub kind: &'static str,
    /// Overall execution status.
    pub status: OperationStatus,
    /// UTC timestamp of admission.
    pub started_at: String,
    /// UTC timestamp of the terminal event.
    pub ended_at: String,
    /// Logical model calls, including failures, in dispatch order.
    #[serde(rename = "modelCalls")]
    pub calls: Vec<ModelCallReport>,
    /// Number of operations by kind and terminal status.
    pub operation_counts: OperationCounts,
    /// Tool source revisions observed by this run.
    pub tool_source_snapshots: Vec<SourceReference>,
    /// Public diagnostics in ledger order.
    pub errors: Vec<SupportSafeError>,
    /// Receipts for critical observations.
    pub delivery: Delivery,
    /// Unique ID of this run.
    pub run_id: String,
    /// Correlation for this run's events.
    pub trace_id: String,
    /// Elapsed time measured by the host.
    pub duration_ms: f64,
    /// Number of model calls in the report.
    #[serde(skip)]
    pub model_calls: usize,
    /// Only contributions supplied by the estimator. Absent by default.
    #[serde(skip)]
    pub estimated: Option<Usage>,
    /// Token subtotal used for budgeting, including estimates. Absent if unknown.
    #[serde(skip)]
    pub budget_tokens: Option<u64>,
    /// Ordered error codes in this report, including accounting diagnostics. Empty by default.
    #[serde(skip)]
    pub error_codes: Vec<String>,
    /// Physical provider attempts, in model-call and dispatch order.
    #[serde(skip)]
    pub attempts: Arc<[AttemptUsage]>,
    /// Whether the engine has complete usage information.
    #[serde(skip)]
    pub authoritative: bool,
    /// All reported tokens, including interrupted calls.
    #[serde(skip)]
    pub usage: Usage,
    /// Number of steps attempted.
    #[serde(skip)]
    pub steps: u32,
    /// Number of tool calls charged.
    #[serde(skip)]
    pub tool_calls: u32,
}

/// Public terminal notification. Neither variant includes the underlying report.
#[derive(Serialize, Debug)]
#[serde(rename_all = "kebab-case", tag = "type")]
#[non_exhaustive]
pub enum PublicTerminal<'a> {
    /// The terminal bill without per-operation details.
    Usage {
        /// Settled usage, including any estimates.
        usage: &'a RunUsageReport,
    },
    /// A failure without the history of the run.
    Error {
        /// Last support-safe diagnostic, absent on a silent interruption.
        error: Option<&'a SupportSafeError>,
    },
}

impl Report {
    /// Forward only the terminal usage or failure. The host retains the full report.
    pub fn public_event(&self) -> PublicTerminal<'_> {
        match self.status {
            OperationStatus::Success => PublicTerminal::Usage {
                usage: self.usage_report(),
            },
            _ => PublicTerminal::Error {
                error: self.errors.last(),
            },
        }
    }

    /// Full bill including coverage and estimates. Absent counters remain absent.
    pub fn usage_report(&self) -> &RunUsageReport {
        &self.usage_report
    }

    pub(in crate::run_engine::session) fn capture(
        report: &crate::run_engine::report::RunReport<'_>,
        steps: u32,
        tool_calls: u32,
    ) -> Arc<Self> {
        let usage_report = report.usage.to_team_report();
        let attempts: Arc<[AttemptUsage]> = report.model_calls.iter().flat_map(|call| call.bills()).collect();
        let mut offset = 0;
        let calls = report
            .model_calls
            .iter()
            .map(|call| call.call_report(&attempts, &mut offset))
            .collect();
        let errors = report
            .errors
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| SupportSafeError::deserialize(row).ok())
            .collect();
        Arc::new(Report {
            kind: report.kind,
            status: report.status,
            started_at: report.started_at.into(),
            ended_at: report.ended_at.into(),
            operation_counts: report.operation_counts.clone(),
            tool_source_snapshots: report.tool_source_snapshots.to_vec(),
            errors,
            delivery: report.delivery.clone(),
            calls,
            run_id: report.run_id.into(),
            trace_id: report.trace_id.into(),
            duration_ms: report.duration_ms,
            model_calls: report.model_calls.len(),
            estimated: usage_report.estimated(),
            budget_tokens: usage_report.budget_tokens(),
            error_codes: report.error_codes(),
            attempts,
            authoritative: usage_report.authoritative(),
            steps,
            tool_calls,
            usage: usage_report.reported(),
            usage_report,
        })
    }
}

/// Borrowed terminal accounting before adding the receipt for terminal delivery itself.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TerminalRecord<'a> {
    /// The fixed "run-terminal-record" discriminator.
    pub kind: &'static str,
    /// Identity of the invocation.
    pub run_id: &'a str,
    /// Trace shared by the invocation and its calls.
    pub trace_id: &'a str,
    /// Start of the invocation in UTC.
    pub started_at: &'a str,
    /// End of the invocation in UTC.
    pub ended_at: &'a str,
    /// Elapsed time in milliseconds.
    pub duration_ms: f64,
    /// Terminal outcome.
    pub status: OperationStatus,
    /// Usage with missing values preserved.
    pub usage: &'a RunUsageReport,
    /// Logical calls in dispatch order.
    pub model_calls: &'a [ModelCallReport],
    /// Operation totals.
    pub operation_counts: &'a OperationCounts,
    /// Revisions used by the run.
    pub tool_source_snapshots: &'a [SourceReference],
    /// Public errors, in ledger order.
    pub errors: &'a [SupportSafeError],
}

impl Report {
    /// Borrow a terminal record for an exporter. It excludes the receipt for its own delivery.
    pub fn terminal_record(&self) -> TerminalRecord<'_> {
        TerminalRecord {
            kind: self.kind,
            run_id: &self.run_id,
            trace_id: &self.trace_id,
            started_at: &self.started_at,
            ended_at: &self.ended_at,
            duration_ms: self.duration_ms,
            status: self.status,
            usage: self.usage_report(),
            model_calls: &self.calls,
            operation_counts: &self.operation_counts,
            tool_source_snapshots: &self.tool_source_snapshots,
            errors: &self.errors,
        }
    }
}
