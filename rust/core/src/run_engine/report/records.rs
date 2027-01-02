//! Public, non-borrowing projections of the engine's settled operation records.
use super::{CoverageCounts, Delivery, DispatchState, ModelRecord, OperationCounts, OperationTally, Status};
use crate::run_engine::agent::{AttemptUsage, ReportError, Usage};
use serde::{Deserialize, Serialize, Serializer};
use std::{
    ops::{Deref, Range},
    sync::Arc,
};

/// Status of a run, call or single operation.
pub type OperationStatus = Status;

/// Type of activity counted during a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum TrackedOperationKind {
    /// One turn, including finalization.
    Turn,
    /// One logical model call.
    ModelCall,
    /// One physical send.
    ProviderAttempt,
    /// One tool operation.
    Tool,
    /// A context summary.
    Compaction,
    /// A hook invocation.
    Hook,
    /// A question to the user.
    UserInput,
    /// A skill operation.
    Skill,
    /// A memory operation.
    Memory,
    /// A credential request.
    Credential,
    /// An integration operation.
    Integration,
}

impl OperationCounts {
    /// Read a single bucket. Operations that never started have zero counts.
    pub fn get(&self, kind: TrackedOperationKind) -> &OperationTally {
        use TrackedOperationKind::*;
        match kind {
            Turn => &self.turn,
            ModelCall => &self.model_call,
            ProviderAttempt => &self.provider_attempt,
            Tool => &self.tool,
            Compaction => &self.compaction,
            Hook => &self.hook,
            UserInput => &self.user_input,
            Skill => &self.skill,
            Memory => &self.memory,
            Credential => &self.credential,
            Integration => &self.integration,
        }
    }
}

/// A public error with billing context. Provider bodies and original host exceptions are excluded.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SupportSafeError {
    /// Stable diagnostic code.
    pub code: String,
    /// Stage at which the failure was reported.
    pub stage: String,
    /// Public description.
    pub message: String,
    /// Provider family, if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Provider route, if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    /// Redacted origin of the failing request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// HTTP response code if the provider replied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// Public request id when supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// Retry hint if available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    /// Whether the provider could have received the request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dispatch_state: Option<DispatchState>,
    /// Coverage at settlement.
    pub usage_coverage: CoverageCounts,
    /// Potentially billed attempts with incomplete usage.
    pub possibly_billed_attempts_without_usage: u64,
}

/// Physical sends in one logical call, shared with the flattened report.
#[derive(Clone, Debug)]
pub struct CallAttempts {
    rows: Arc<[AttemptUsage]>,
    range: Range<usize>,
}

impl<'a> IntoIterator for &'a CallAttempts {
    type Item = &'a AttemptUsage;
    type IntoIter = std::slice::Iter<'a, AttemptUsage>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl Deref for CallAttempts {
    type Target = [AttemptUsage];
    fn deref(&self) -> &Self::Target {
        self.rows.get(self.range.clone()).unwrap_or_default()
    }
}

impl Serialize for CallAttempts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.deref().serialize(serializer)
    }
}

/// One logical request and all its physical attempts, including failed retries.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ModelCallReport {
    /// Run owning this call.
    pub run_id: String,
    /// Trace of this run.
    pub trace_id: String,
    /// Id shared by all attempts of the call.
    pub model_call_id: String,
    /// Span of this call.
    pub span_id: String,
    /// Requested provider route. Absent for some rejected calls.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Family declared by the plugin, if installed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_family: Option<String>,
    /// Exact plugin installation, if available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_plugin_id: Option<String>,
    /// Requested model. Absent for some rejected calls.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Terminal state.
    pub status: Status,
    /// UTC timestamp at dispatch.
    pub started_at: String,
    /// UTC timestamp at settlement.
    pub ended_at: String,
    /// Monotonic elapsed time in milliseconds.
    pub duration_ms: f64,
    /// Delay to first output, omitted for silent calls.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_output_ms: Option<f64>,
    /// Provider finish reason if one arrived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    /// Logical dispatch state, even for an adapter without attempt records.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dispatch_state: Option<DispatchState>,
    /// Extent of the usage evidence.
    pub coverage: super::Coverage,
    /// Provider counters with absence preserved.
    pub reported: Usage,
    /// Estimator contribution, absent by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated: Option<Usage>,
    /// Each send in order, empty for providers without physical instrumentation.
    pub attempts: CallAttempts,
    /// Potentially billed attempts without complete counters.
    pub possibly_billed_attempts_without_usage: u64,
    /// Whether the reported totals cover all potentially billed work.
    pub authoritative: bool,
    /// Observation delivery for this request.
    pub delivery: Delivery,
    /// Provider-safe failure if available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ReportError>,
}

impl ModelRecord {
    pub(in crate::run_engine) fn owned_call(&self) -> ModelCallReport {
        let mut offset = 0;
        self.call_report(&self.bills().collect(), &mut offset)
    }

    pub(in crate::run_engine) fn call_report(&self, rows: &Arc<[AttemptUsage]>, offset: &mut usize) -> ModelCallReport {
        let start = *offset;
        *offset += self.attempts.len();
        let text = |key| {
            self.extra
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        ModelCallReport {
            run_id: self.run_id.clone(),
            trace_id: self.trace_id.clone(),
            model_call_id: self.model_call_id.clone(),
            span_id: self.span_id.clone(),
            provider: self.provider.clone(),
            model: self.model.clone(),
            provider_family: text("providerFamily"),
            provider_plugin_id: text("providerPluginId"),
            status: self.status,
            started_at: self.started_at.clone(),
            ended_at: self.ended_at.clone(),
            duration_ms: self.duration_ms,
            first_output_ms: self.first_output_ms,
            finish_reason: self.finish_reason.clone(),
            dispatch_state: self.dispatch_state,
            coverage: self.coverage,
            reported: Usage::from(&self.reported),
            estimated: self.estimated.as_ref().map(Usage::from),
            attempts: CallAttempts {
                rows: rows.clone(),
                range: start..*offset,
            },
            possibly_billed_attempts_without_usage: self.possibly_billed_attempts_without_usage,
            authoritative: self.authoritative,
            delivery: self.delivery.clone(),
            error: self.extra.get("error").and_then(|e| ReportError::deserialize(e).ok()),
        }
    }
}
impl ModelRecord {
    pub(in crate::run_engine) fn accept(
        &mut self,
        decision: ModelCallReport,
    ) -> Result<(), crate::run_engine::agent::Error> {
        use crate::run_engine::agent::Error;
        if self.model_call_id != decision.model_call_id
            || self.run_id != decision.run_id
            || self.trace_id != decision.trace_id
        {
            return Err(Error::host("accounting reply identifies a different model call"));
        }
        self.status = decision.status;
        self.delivery = decision.delivery;
        self.reported = decision.reported.into();
        self.estimated = decision.estimated.map(Into::into);
        self.coverage = decision.coverage;
        self.dispatch_state = decision.dispatch_state;
        self.possibly_billed_attempts_without_usage = decision.possibly_billed_attempts_without_usage;
        self.authoritative = decision.authoritative;
        self.finish_reason = decision.finish_reason;
        self.provider = decision.provider;
        self.model = decision.model;
        self.started_at = decision.started_at;
        self.ended_at = decision.ended_at;
        self.duration_ms = decision.duration_ms;
        self.first_output_ms = decision.first_output_ms;
        self.span_id = decision.span_id;
        self.extra.remove("error");
        if let Some(failure) = decision.error {
            let value = serde_json::to_value(failure).map_err(|_| Error::host("invalid accounting error"))?;
            self.extra.insert("error".into(), value);
        }
        Ok(())
    }
}
