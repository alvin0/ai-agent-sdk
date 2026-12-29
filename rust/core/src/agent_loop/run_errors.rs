//! The fixed texts of the errors that end a run. The engine reports them to a
//! team, and the host puts them into the public errors.
pub(crate) const RUNTIME_ABORTED: &str = "Runtime operation was aborted";
pub(crate) const AUDIT_UNAVAILABLE: &str = "audit observation checkpoint failed after run finalization";
pub(crate) const EVENT_BUFFER_OVERFLOW: &str = "public run event buffer exceeded its resource limit";
pub(crate) const INVALID_CONTINUATION: &str = "Turn continuation requires app-sourced user messages";
pub(crate) const UNKNOWN: &str = "the agent run failed";

/// The terminal diagnoses emitted by a session, independent of the public error classes.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Diagnosis {
    Memory,
    LedgerLimit,
    RuntimeAborted,
    UsageRequired,
    AuditUnavailable,
    HistoryLimit,
    EventBufferOverflow,
    LifecycleStopped,
    ProgramToolChoice,
    InvalidReply,
    InvalidContinuation,
    HostFailure,
}

/// How the caller obtains the cause of a failed run.
pub(crate) enum Cause {
    Capacity,
    Diagnostic(&'static str, &'static str),
    Fixed(&'static str, &'static str),
    Reported,
    Stop,
    Invalid(Option<&'static str>),
    Retained,
}

impl Diagnosis {
    pub(crate) fn cause(self) -> Cause {
        use crate::accounting::policy::UsageDiagnostic;
        match self {
            Self::Memory | Self::LedgerLimit => Cause::Reported,
            Self::RuntimeAborted => Cause::Fixed("RUNTIME_OPERATION_ABORTED", RUNTIME_ABORTED),
            Self::UsageRequired => {
                Cause::Diagnostic(UsageDiagnostic::Required.code(), UsageDiagnostic::Required.message())
            }
            Self::AuditUnavailable => Cause::Diagnostic("OBSERVABILITY_AUDIT_UNAVAILABLE", AUDIT_UNAVAILABLE),
            Self::HistoryLimit => Cause::Capacity,
            Self::EventBufferOverflow => Cause::Fixed("LEDGER_LIMIT_EXCEEDED", EVENT_BUFFER_OVERFLOW),
            Self::LifecycleStopped => Cause::Stop,
            Self::ProgramToolChoice | Self::InvalidReply => Cause::Invalid(None),
            Self::InvalidContinuation => Cause::Invalid(Some(INVALID_CONTINUATION)),
            Self::HostFailure => Cause::Retained,
        }
    }
}
