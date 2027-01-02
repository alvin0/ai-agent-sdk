//! The run owns accounting facts and renders its public terminal record once.
mod delivery;
mod external;
mod ledger;
pub use ledger::LedgerLimits;
mod operations;
mod records;
pub use records::*;
mod projection;
pub(super) mod transport;
pub use delivery::{Delivery, DeliveryBoundary, DeliveryMode};
pub(super) use ledger::{Caps, Failure, Ledger, ToolCap};
pub(super) use operations::{Opened, Tallies};
pub use operations::{OperationCounts, OperationTally};
pub(in crate::run_engine) use projection::call_budget;
use projection::{budget, estimated_totals};

use super::usage::UsageEvidence;
use crate::model::UsageCounters;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
/// Terminal status of a run or operation.
pub enum Status {
    /// Finished normally.
    Success,
    /// The operation failed.
    Error,
    /// The run was cancelled.
    Aborted,
    /// Admission was refused.
    Rejected,
    /// No final status was observed.
    Unknown,
}

pub use crate::accounting::classification::Coverage;

pub(super) use crate::accounting::budget::AttemptDispatch as DispatchState;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ModelRecord {
    #[serde(skip)]
    pub(super) usage_required: bool,
    pub(super) run_id: String,
    pub(super) trace_id: String,
    pub(super) model_call_id: String,
    pub(super) span_id: String,
    /// A refused request can lack both names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) model: Option<String>,
    pub(super) status: Status,
    pub(super) started_at: String,
    pub(super) ended_at: String,
    pub(super) duration_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) first_output_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) finish_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) dispatch_state: Option<DispatchState>,
    pub(super) coverage: Coverage,
    pub(super) reported: UsageCounters,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) estimated: Option<UsageCounters>,
    pub(super) attempts: Vec<AttemptRecord>,
    pub(super) possibly_billed_attempts_without_usage: u64,
    pub(super) authoritative: bool,
    pub(super) delivery: Delivery,
    #[serde(flatten)]
    pub(super) extra: Map<String, Value>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AttemptRecord {
    attempt_id: String,
    span_id: String,
    attempt_number: u32,
    status: Status,
    started_at: String,
    ended_at: String,
    duration_ms: f64,
    dispatch_state: DispatchState,
    coverage: Coverage,
    reported: UsageCounters,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl ModelRecord {
    /// The record as a run reports it. The text of an error stays with the
    /// call that failed.
    pub(super) fn reported(mut self) -> Self {
        let rows = self.attempts.iter_mut().map(|row| &mut row.extra);
        for error in rows.chain([&mut self.extra]).filter_map(|extra| extra.get_mut("error")) {
            *error = crate::accounting::terminal::safe_record_error(error);
        }
        self
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
/// Accounting coverage across runs. Counts start at zero.
pub struct CoverageCounts {
    /// Logical model calls.
    pub logical_calls: usize,
    /// Physical attempts recorded by the provider.
    pub attempts: usize,
    /// Calls with complete token counters.
    pub complete: u64,
    /// Calls with incomplete or inconsistent counters.
    pub partial: u64,
    /// Calls covered by an estimate.
    pub estimated: u64,
    /// Calls without reported or estimated usage.
    pub missing: u64,
    /// Calls for which usage does not apply.
    pub not_applicable: u64,
    /// Potentially billed attempts without complete usage.
    pub possibly_billed_attempts_without_usage: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UsageReport<'a> {
    pub(super) reported: Cow<'a, UsageCounters>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) estimated: Option<UsageCounters>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) budget_tokens: Option<f64>,
    coverage: CoverageCounts,
    #[serde(skip)]
    warnings: Vec<&'static str>,
    pub(super) authoritative: bool,
}

impl<'a> UsageReport<'a> {
    pub(super) fn new(usage: &'a UsageEvidence, calls: &[ModelRecord]) -> Self {
        let mut coverage = CoverageCounts::default();
        let mut authoritative = usage.authoritative;
        for call in calls {
            coverage.record(
                call.coverage,
                call.attempts.len(),
                call.possibly_billed_attempts_without_usage,
            );
            authoritative &= call.authoritative;
        }
        let (estimated, budget_tokens, warnings) = budget(calls, usage.overflow);
        Self {
            reported: Cow::Borrowed(&usage.reported),
            estimated,
            budget_tokens,
            coverage,
            authoritative: authoritative && warnings.is_empty(),
            warnings,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
/// Usage of a single settlement or a retained member across runs.
pub struct OwnedUsageReport {
    reported: UsageCounters,
    #[serde(skip_serializing_if = "Option::is_none")]
    estimated: Option<UsageCounters>,
    #[serde(skip_serializing_if = "Option::is_none")]
    budget_tokens: Option<serde_json::Number>,
    coverage: CoverageCounts,
    authoritative: bool,
}

impl UsageReport<'_> {
    /// Add the summaries to what the turns used. A run that never came to a turn has nothing to add.
    pub(super) fn include_summary(mut self, summary: Option<UsageEvidence>, idle: bool) -> Self {
        if let Some(summary) = summary {
            use super::usage::{projected, validate};
            let own = if idle {
                Default::default()
            } else {
                validate(&self.reported).counters
            };
            let counters = [own, validate(&summary.reported).counters];
            self.authoritative &= summary.authoritative;
            match crate::accounting::sum_usage_counters(counters) {
                Ok(totals) => {
                    self.reported = Cow::Owned(projected(totals.counters));
                    self.authoritative &= !totals.overflow;
                }
                Err(error) => {
                    self.reported = Cow::Owned(projected(error.counters));
                    self.authoritative = false;
                }
            }
        }
        self
    }

    pub(super) fn to_team_report(&self) -> OwnedUsageReport {
        OwnedUsageReport {
            reported: self.reported.as_ref().clone(),
            estimated: self.estimated.clone(),
            budget_tokens: self.budget_tokens.and_then(serde_json::Number::from_f64),
            coverage: self.coverage.clone(),
            authoritative: self.authoritative,
        }
    }
}

impl OwnedUsageReport {
    /// Provider counters without estimates. Missing counters stay absent.
    pub fn reported(&self) -> super::agent::Usage {
        (&self.reported).into()
    }

    /// Estimates, when provided.
    pub fn estimated(&self) -> Option<super::agent::Usage> {
        self.estimated.as_ref().map(super::agent::Usage::from)
    }

    /// Known contribution to the budget. This can be absent for a completed run.
    pub fn budget_tokens(&self) -> Option<u64> {
        self.budget_tokens.as_ref().and_then(|n| {
            n.as_u64()
                .or_else(|| super::agent::tokens::counter(&Value::from(n.clone())))
        })
    }

    /// How many calls and physical attempts contributed to this bill.
    pub fn coverage(&self) -> &CoverageCounts {
        &self.coverage
    }

    /// True only when the known charges are complete.
    pub fn authoritative(&self) -> bool {
        self.authoritative
    }

    pub(super) fn counters(&self) -> (super::agent::Usage, bool) {
        (self.reported(), self.authoritative)
    }

    pub(super) fn merge(&mut self, report: Self) {
        use super::usage::{projected, validate};
        let counters = [validate(&self.reported).counters, validate(&report.reported).counters];
        self.authoritative &= report.authoritative;
        match crate::accounting::sum_usage_counters(counters) {
            Ok(totals) => {
                self.reported = projected(totals.counters);
                self.authoritative &= !totals.overflow;
            }
            Err(error) => {
                self.reported = projected(error.counters);
                self.authoritative = false;
            }
        }
        self.estimated = estimated_totals(self.estimated.as_ref().into_iter().chain(report.estimated.as_ref()));
        self.budget_tokens = crate::accounting::budget::merged(
            self.budget_tokens.as_ref().and_then(serde_json::Number::as_f64),
            report.budget_tokens.as_ref().and_then(serde_json::Number::as_f64),
        )
        .and_then(serde_json::Number::from_f64);
        self.coverage.merge(report.coverage);
    }
}

impl CoverageCounts {
    pub(super) fn record(&mut self, coverage: Coverage, attempts: usize, missing: u64) {
        self.logical_calls += 1;
        self.attempts += attempts;
        self.possibly_billed_attempts_without_usage =
            self.possibly_billed_attempts_without_usage.saturating_add(missing);
        *coverage.bucket([
            &mut self.complete,
            &mut self.partial,
            &mut self.estimated,
            &mut self.missing,
            &mut self.not_applicable,
        ]) += 1;
    }

    fn merge(&mut self, report: Self) {
        self.logical_calls = self.logical_calls.saturating_add(report.logical_calls);
        self.attempts = self.attempts.saturating_add(report.attempts);
        self.complete = self.complete.saturating_add(report.complete);
        self.partial = self.partial.saturating_add(report.partial);
        self.estimated = self.estimated.saturating_add(report.estimated);
        self.missing = self.missing.saturating_add(report.missing);
        self.not_applicable = self.not_applicable.saturating_add(report.not_applicable);
        self.possibly_billed_attempts_without_usage = self
            .possibly_billed_attempts_without_usage
            .saturating_add(report.possibly_billed_attempts_without_usage);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RunReport<'a> {
    pub(super) kind: &'static str,
    pub(super) run_id: &'a str,
    pub(super) trace_id: &'a str,
    pub(super) started_at: &'a str,
    pub(super) ended_at: &'a str,
    pub(super) duration_ms: f64,
    pub(super) status: Status,
    pub(super) usage: UsageReport<'a>,
    pub(super) model_calls: &'a [ModelRecord],
    pub(super) operation_counts: OperationCounts,
    pub(super) tool_source_snapshots: &'a [super::session::SourceReference],
    pub(super) errors: Value,
    pub(super) delivery: Delivery,
}

impl RunReport<'_> {
    pub(super) fn error_codes(&self) -> Vec<String> {
        self.errors
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row.get("code")?.as_str().map(str::to_owned))
            .collect()
    }
}

fn model_error(call: &ModelRecord) -> Option<&str> {
    call.extra.get("error")?.get("code")?.as_str()
}

/// The errors of a run in the order in which they happened.
pub(super) fn usage_diagnostics(
    (calls, failures): (&[ModelRecord], &[Failure]),
    usage: &UsageReport<'_>,
    reason: &super::Reason,
    ended: &[Option<&str>],
) -> Value {
    use crate::accounting::{policy::UsageDiagnostic, terminal::terminal_errors};
    use serde_json::{json, to_value};
    let missing = UsageDiagnostic::Missing.code();
    let coded = |code: Option<&str>| json!({ "code": code });
    let early = failures.iter().take_while(|failure| !failure.late).count();
    let (failures, late) = failures.split_at(early);
    let mut pending = failures.iter().peekable();
    let mut errors = Vec::new();
    // Match every recorded model error before projecting the terminal reason.
    // Unmatched provider diagnostics would otherwise follow the run failure.
    // An attempt adds its own error after the one of its call.
    for (index, call) in calls.iter().enumerate() {
        while let Some(failure) = pending.next_if(|failure| failure.after <= index) {
            errors.push(coded(failure.code.as_deref()));
        }
        if !call.authoritative
            && !call.usage_required
            && call.estimated.is_none()
            && !matches!(call.coverage, Coverage::NotApplicable)
            && model_error(call) != Some(missing)
        {
            errors.push(coded(Some(missing)));
        }
        let rows = call.attempts.iter().map(|row| &row.extra);
        let found = [&call.extra]
            .into_iter()
            .chain(rows)
            .filter_map(|extra| extra.get("error"));
        errors.extend(found.map(|error| json!({ "code": error.get("code") })));
    }
    errors.extend(pending.map(|failure| coded(failure.code.as_deref())));
    if let super::Reason::Error { failure } = reason
        && !failure.is_thrown()
    {
        errors.push(failure.diagnostic());
    }
    errors.extend(late.iter().map(|failure| coded(failure.code.as_deref())));
    errors.extend(ended.iter().map(|code| coded(*code)));
    errors.extend(
        usage
            .warnings
            .iter()
            .map(|name| crate::accounting::usage::overflow(name)),
    );
    let has_provider_errors = calls.iter().any(|call| {
        call.extra.contains_key("error") || call.attempts.iter().any(|attempt| attempt.extra.contains_key("error"))
    });
    if errors.is_empty() && !has_provider_errors {
        return Value::Array(Vec::new());
    }
    let calls = calls.iter().filter_map(|call| to_value(call).ok()).collect();
    let coverage = to_value(&usage.coverage).unwrap_or_default();
    let billed = usage.coverage.possibly_billed_attempts_without_usage;
    terminal_errors(errors, calls, coverage, billed).unwrap_or_else(|_| Value::Array(Vec::new()))
}
