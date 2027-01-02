use super::{InvalidUsage, UsageCoverageSummary, converted};
use crate::accounting::{
    UsageCounterTotal,
    budget::{self, AttemptDispatch},
    classification::{self, Attempts, Coverage},
    sum_usage_counters,
    usage::summary::{self, Charges, Evidence},
};
use crate::run_engine::agent::{AttemptUsage, Usage, tokens};
use serde::Serialize;
use serde_json::Value;

/// One physical attempt. An unknown dispatch can incur a charge.
#[derive(Clone, Copy, Debug)]
pub struct AttemptEvidence {
    /// Whether the call reached the provider.
    pub dispatch_state: AttemptDispatch,
    /// Completeness of this attempt's counters.
    pub coverage: Coverage,
    /// Known counters. Use empty usage for an unreported bill.
    pub reported: Usage,
    /// Estimates for unreported counters. Absent by default.
    pub estimated: Option<Usage>,
}

impl AttemptEvidence {
    /// Record one provider attempt without an estimate.
    pub fn new(dispatch_state: AttemptDispatch, coverage: Coverage, reported: Usage) -> Self {
        Self {
            dispatch_state,
            coverage,
            reported,
            estimated: None,
        }
    }

    fn charge(&self) -> (AttemptDispatch, Option<f64>) {
        (
            self.dispatch_state,
            budget::tokens(
                self.reported.raw(),
                self.estimated.map(Usage::raw),
                self.coverage == Coverage::Complete,
                None,
            ),
        )
    }
}

impl From<&AttemptUsage> for AttemptEvidence {
    fn from(record: &AttemptUsage) -> Self {
        Self {
            estimated: record.estimated,
            ..Self::new(record.dispatch_state, record.coverage, record.usage)
        }
    }
}

struct Physical<'a>(&'a [AttemptEvidence], Option<Usage>);
impl Attempts for Physical<'_> {
    type Error = std::convert::Infallible;
    fn len(&self) -> usize {
        self.0.len()
    }
    fn sent(&mut self, index: usize) -> Result<bool, Self::Error> {
        Ok(self
            .0
            .get(index)
            .is_some_and(|row| row.dispatch_state != AttemptDispatch::NotSent))
    }
    fn reported(&mut self, index: usize) -> Result<bool, Self::Error> {
        Ok(self.0.get(index).is_some_and(|row| row.reported.has_counters()))
    }
    fn complete(&mut self, index: usize) -> Result<bool, Self::Error> {
        Ok(self.0.get(index).is_some_and(|row| row.coverage == Coverage::Complete))
    }
    fn estimated(&mut self) -> Result<bool, Self::Error> {
        Ok(self.1.is_some_and(Usage::has_counters))
    }
}

/// Coverage of one call. No dispatched attempts means usage does not apply.
pub fn classify_usage_coverage(attempts: &[AttemptEvidence], estimated: Option<Usage>) -> Coverage {
    let Ok(class) = Physical(attempts, estimated).classify();
    class
}

/// Count possible sends with no reported counters. A reported zero counts as evidence.
pub fn possibly_billed_attempts_without_usage(attempts: &[AttemptEvidence]) -> u64 {
    let Ok(count) = Physical(attempts, None).missing();
    count
}

/// Evidence for one logical model invocation, including its retries.
#[derive(Clone, Debug)]
pub struct CallUsage {
    /// Provider evidence in request order.
    pub attempts: Vec<AttemptEvidence>,
    /// Counters for the logical call.
    pub reported: Usage,
    /// Optional estimates, used only for missing buckets.
    pub estimated: Option<Usage>,
    /// Defaults to the coverage of the supplied attempts.
    pub coverage: Coverage,
    /// Defaults to true only for complete coverage.
    pub authoritative: bool,
    /// Already settled budget. Absent by default.
    pub budget_tokens: Option<u64>,
}

impl CallUsage {
    /// Classify the supplied attempts once. Pass None when no usage was estimated.
    pub fn new(attempts: impl Into<Vec<AttemptEvidence>>, reported: Usage, estimated: Option<Usage>) -> Self {
        let attempts = attempts.into();
        let coverage = classify_usage_coverage(&attempts, estimated);
        Self {
            attempts,
            reported,
            estimated,
            coverage,
            authoritative: coverage == Coverage::Complete,
            budget_tokens: None,
        }
    }

    fn logical(&self) -> Option<f64> {
        logical(self.reported, self.estimated, self.authoritative, self.budget_tokens)
    }

    /// Logical cost before retry reconciliation. Returns None without evidence.
    pub fn budget_token_total(&self) -> Option<u64> {
        count(self.logical())
    }
}

fn count(value: Option<f64>) -> Option<u64> {
    value.and_then(|value| tokens::counter(&Value::from(value)))
}

fn logical(reported: Usage, estimated: Option<Usage>, exact: bool, stored: Option<u64>) -> Option<f64> {
    budget::tokens(
        reported.raw(),
        estimated.map(Usage::raw),
        exact,
        stored.and_then(|n| Value::from(n).as_f64()),
    )
}

/// A run bill with independent estimates, coverage and budget.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    /// Provider counters. An idle run has an exact zero bill.
    pub reported: Usage,
    /// Aggregate estimates if any were supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated: Option<Usage>,
    /// Reconciled attempt cost when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget_tokens: Option<u64>,
    /// Counts per coverage class.
    pub coverage: UsageCoverageSummary,
    /// All reports are authoritative and aggregation was exact.
    pub authoritative: bool,
}

/// Common token totals. Each field is absent when unreported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageTotals {
    /// Uncached input.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    /// Output including reasoning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    /// Input read from cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_input_tokens: Option<u64>,
    /// Reasoning subset of output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<u64>,
}

impl UsageSummary {
    /// Project only reported totals. Estimates never fill a missing field.
    pub fn get_usage_totals(&self) -> UsageTotals {
        let row = self.reported;
        UsageTotals {
            input_tokens: row.input_tokens,
            output_tokens: row.output_tokens,
            cached_input_tokens: row.cache_read_tokens,
            reasoning_tokens: row.reasoning_tokens,
        }
    }

    /// Exact legacy usage only when both input and output were reported.
    pub fn authoritative_token_usage(&self) -> Option<Usage> {
        let row = self.reported;
        classification::authoritative(
            self.authoritative,
            row.input_tokens.is_some(),
            row.output_tokens.is_some(),
        )
        .then_some(row)
    }

    /// Reconciled cost, falling back to reported and estimated buckets when absent.
    pub fn budget_token_total(&self) -> Option<u64> {
        count(logical(
            self.reported,
            self.estimated,
            self.authoritative,
            self.budget_tokens,
        ))
    }
}

struct Calls<'a>(&'a [CallUsage], bool);

impl Evidence for Calls<'_> {
    type Error = InvalidUsage;
    fn totals(&mut self, estimates: bool) -> Result<Option<UsageCounterTotal>, InvalidUsage> {
        let mut rows = self
            .0
            .iter()
            .filter_map(|call| if estimates { call.estimated } else { Some(call.reported) })
            .peekable();
        if rows.peek().is_none() {
            return Ok(None);
        }
        sum_usage_counters(rows.map(Usage::raw))
            .map(Some)
            .map_err(|_| InvalidUsage)
    }
    fn charges(&mut self, charges: &mut Charges) -> Result<(), InvalidUsage> {
        for call in self.0 {
            charges.record(call.logical(), call.attempts.iter().map(AttemptEvidence::charge));
        }
        Ok(())
    }
    fn exact(&mut self) -> Result<bool, InvalidUsage> {
        Ok(self.0.iter().all(|call| call.authoritative) && !self.1)
    }
}

/// Summarize validated logical calls with their attempts. Empty input produces a zero bill.
/// Invalid or inconsistent counters return InvalidUsage before any total is published.
pub fn summarize_model_call_usage(calls: &[CallUsage]) -> Result<UsageSummary, InvalidUsage> {
    UsageSummary::aggregate(calls, [])
}

impl UsageSummary {
    /// Summarize a ledger with its earlier diagnostic codes, typically from Report::error_codes.
    /// Use an empty iterator when there were no errors. An idle ledger always reports exact zero.
    pub fn aggregate<'a>(calls: &[CallUsage], errors: impl IntoIterator<Item = &'a str>) -> Result<Self, InvalidUsage> {
        let Ok(invalid) = crate::accounting::usage::invalid_evidence(
            errors.into_iter().map(Ok::<_, std::convert::Infallible>),
            |code, invalid| Ok(*code == invalid),
        );
        let mut coverage = UsageCoverageSummary::default();
        for call in calls {
            coverage.record(
                call.coverage,
                call.attempts.len(),
                possibly_billed_attempts_without_usage(&call.attempts),
            );
        }
        let totals = summary::summarize(&mut Calls(calls, invalid), calls.is_empty())?;
        Ok(UsageSummary {
            coverage,
            reported: converted(totals.reported),
            estimated: totals.estimated.map(converted),
            authoritative: totals.authoritative,
            budget_tokens: count(totals.budget),
        })
    }
}
