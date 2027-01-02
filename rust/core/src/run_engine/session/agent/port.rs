//! Caller-owned operations for direct turns. One driver owns the pending callback per run.
use super::{Error, ModelCallReport, ModelRequest, OperationStatus, Report, TrackedOperationKind};
use std::{future::Future, pin::Pin, sync::Arc};

/// Failure codes used by the accounting boundary.
pub struct AccountingErrorCodes {
    /// A run failed after it was opened.
    pub run_failed: &'static str,
    /// An operation or ledger transition was invalid.
    pub ledger_state_invalid: &'static str,
}

/// Stable error codes for the public accounting API.
pub const AGENT_ACCOUNTING_ERROR_CODES: AccountingErrorCodes = AccountingErrorCodes {
    run_failed: "AGENT_RUN_FAILED",
    ledger_state_invalid: "LEDGER_STATE_INVALID",
};

/// An application decision about one logical request. Both stop flags default to false.
#[derive(Clone, Debug)]
pub struct ModelCallPolicyDecision {
    /// Accepted record, including any local estimate.
    pub report: ModelCallReport,
    /// Fail the run immediately because usage was required.
    pub usage_required: bool,
    /// Stop budgeted work because remaining tokens are unknown.
    pub usage_unavailable: bool,
}

impl ModelCallPolicyDecision {
    /// Keep the provider evidence and continue.
    pub fn accept(report: ModelCallReport) -> Self {
        Self {
            report,
            usage_required: false,
            usage_unavailable: false,
        }
    }
}

/// Futures returned to the driver. Cancellation drops a pending callback.
pub type AccountingFuture<T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send>>;

/// Optional invocation metadata for a caller that already opened a trace.
#[derive(Clone, Debug, Default)]
pub struct ModelInvocationContext {
    /// Report trace identifier. Defaults to the port's trace.
    pub trace_id: Option<String>,
    /// Agent that owns this call. Absent for anonymous turns.
    pub agent_id: Option<String>,
    /// Request headers and options. Defaults to the definition.
    pub provider_options: Option<Arc<super::ProviderOptions>>,
}

/// An operation begun by the direct-turn driver.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum StartRunOperationInput {
    /// A numbered turn with its resolved model.
    Turn { turn: u32, model: String },
    /// An application hook in the turn.
    Hook { name: &'static str },
    /// An approval requested by a tool.
    Approval { tool_call_id: String, tool_name: String },
}

impl StartRunOperationInput {
    /// Category charged to the public operation counters.
    pub fn kind(&self) -> TrackedOperationKind {
        match self {
            Self::Turn { .. } => TrackedOperationKind::Turn,
            Self::Hook { .. } => TrackedOperationKind::Hook,
            Self::Approval { .. } => TrackedOperationKind::UserInput,
        }
    }
}

/// The terminal result of a previously opened operation.
#[derive(Debug)]
#[non_exhaustive]
pub struct EndRunOperationInput<'a> {
    /// Operation status at settlement.
    pub status: OperationStatus,
    /// Reason when a turn produced an answer.
    pub reason: Option<&'a super::EndReason>,
    /// Steps completed by a turn, absent for hooks and approvals.
    pub steps: Option<u32>,
    /// Charged tool calls in this turn, absent for hooks and approvals.
    pub tool_calls: Option<u32>,
    /// Failure for a failed or interrupted operation.
    pub error: Option<&'a Error>,
}

/// External accounting for a direct invocation. The application owns finalization.
/// A shared implementation must separate concurrent runs by their operation IDs.
pub trait RunAccountingPort: Send + Sync + 'static {
    /// Caller-issued run identity. The driver allocates one if absent.
    fn run_id(&self) -> Option<&str> {
        None
    }
    /// Existing trace identifier. Defaults to an independent trace.
    fn trace_id(&self) -> Option<&str> {
        None
    }
    /// Invocation metadata for the provider. Empty by default.
    fn model_invocation(&self) -> ModelInvocationContext {
        ModelInvocationContext::default()
    }
    /// First mandatory stop from related work. Absent by default.
    fn usage_stop(&self) -> Option<ModelCallPolicyDecision> {
        None
    }
    /// Begin a turn or callback. Return the identifier to pass back at settlement.
    fn start_operation(&self, input: StartRunOperationInput) -> String;
    /// Settle a previously returned identifier exactly once.
    fn end_operation(&self, id: String, input: EndRunOperationInput<'_>);
    /// Decide before dispatching tools or publishing an answer.
    fn record_model_call(
        &self,
        report: ModelCallReport,
        request: ModelRequest,
    ) -> AccountingFuture<ModelCallPolicyDecision>;
    /// Record a diagnostic supplied by the owner. Does nothing by default.
    fn record_error(&self, _error: &Error) {}
    /// Called by the owner after all turns have settled. By default preserves the report.
    fn finalize(&self, report: Arc<Report>, _completed: bool, _error: Option<Error>) -> AccountingFuture<Arc<Report>> {
        Box::pin(async move { Ok(report) })
    }
}
