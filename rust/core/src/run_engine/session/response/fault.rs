//! Why the caller of a run gets an error in place of a response.
use super::Active;
use crate::{
    accounting::policy::UsageDiagnostic,
    agent_loop::run_errors::{self, Cause, Diagnosis},
    run_engine::{FailureDiagnostic, ModelFailure, Reason},
};
use serde::Serialize;

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub(in crate::run_engine::session) enum TerminalFault<'a> {
    HostFailure { error: u32 },
    HistoryLimit { message: &'a str },
    EventBufferOverflow,
    InvalidContinuation,
    InvalidReply { message: &'a str },
    ProgramToolChoice { message: &'a str },
    LifecycleStopped { message: &'a str },
    AuditUnavailable,
    RuntimeAborted,
    UsageRequired,
    Memory { code: &'static str, message: &'static str },
    LedgerLimit { code: &'static str, message: &'a str },
}

impl<'a> TerminalFault<'a> {
    pub(in crate::run_engine::session) fn from_reason(reason: &'a Reason) -> Option<Self> {
        match reason {
            Reason::HostFailure { error } => Some(Self::HostFailure { error: *error }),
            Reason::HistoryLimit { message } => Some(Self::HistoryLimit { message }),
            Reason::EventBufferOverflow => Some(Self::EventBufferOverflow),
            Reason::Error { failure } if failure.code == UsageDiagnostic::Required.code() => Some(Self::UsageRequired),
            Reason::Error { failure } if failure.code == ModelFailure::OVER_LEDGER => Some(Self::LedgerLimit {
                code: ModelFailure::OVER_LEDGER,
                message: &failure.message,
            }),
            Reason::Error { failure } if failure.code == "PROGRAM_HIDDEN_CHOICE" => Some(Self::ProgramToolChoice {
                message: &failure.message,
            }),
            Reason::Error { failure } if failure.code == "INVALID_TURN_CONTINUATION" => Some(Self::InvalidContinuation),
            Reason::Error { failure } if matches!(&*failure.code, "INVALID_HOST_REPLY" | "INVALID_RUN_INPUT") => {
                Some(Self::InvalidReply {
                    message: &failure.message,
                })
            }
            Reason::Error { failure } if failure.code == ModelFailure::HOOK_STOP => Some(Self::LifecycleStopped {
                message: &failure.message,
            }),
            Reason::Aborted
            | Reason::Completed
            | Reason::ConcludedByTool { .. }
            | Reason::Error { .. }
            | Reason::MaxTokens
            | Reason::UsageUnavailable { .. }
            | Reason::BudgetExhausted { .. } => None,
        }
    }

    /// The failure that the session itself sees when the run ends.
    pub(in crate::run_engine::session) fn of_session(active: &Active) -> Option<Self> {
        if let Some(failure) = active.runtime_memory.failure {
            let (code, message) = failure.information();
            return Some(Self::Memory { code, message });
        }
        active.sealed.then_some(Self::RuntimeAborted)
    }

    /// The message of that error. The host keeps what a callback threw, and
    /// `thrown` describes it.
    pub(super) fn message(&self, thrown: Option<&FailureDiagnostic>) -> String {
        match self {
            Self::HostFailure { .. } => thrown.map_or(run_errors::UNKNOWN, FailureDiagnostic::message),
            Self::HistoryLimit { message }
            | Self::InvalidReply { message }
            | Self::ProgramToolChoice { message }
            | Self::LifecycleStopped { message }
            | Self::LedgerLimit { message, .. }
            | Self::Memory { message, .. } => message,
            Self::EventBufferOverflow => run_errors::EVENT_BUFFER_OVERFLOW,
            Self::InvalidContinuation => run_errors::INVALID_CONTINUATION,
            Self::AuditUnavailable => run_errors::AUDIT_UNAVAILABLE,
            Self::RuntimeAborted => run_errors::RUNTIME_ABORTED,
            Self::UsageRequired => UsageDiagnostic::Required.message(),
        }
        .to_owned()
    }
}

impl TerminalFault<'_> {
    fn diagnosis(&self) -> Diagnosis {
        match self {
            Self::HistoryLimit { .. } => Diagnosis::HistoryLimit,
            Self::HostFailure { .. } => Diagnosis::HostFailure,
            Self::Memory { .. } => Diagnosis::Memory,
            Self::LedgerLimit { .. } => Diagnosis::LedgerLimit,
            Self::RuntimeAborted => Diagnosis::RuntimeAborted,
            Self::EventBufferOverflow => Diagnosis::EventBufferOverflow,
            Self::InvalidContinuation => Diagnosis::InvalidContinuation,
            Self::InvalidReply { .. } => Diagnosis::InvalidReply,
            Self::ProgramToolChoice { .. } => Diagnosis::ProgramToolChoice,
            Self::LifecycleStopped { .. } => Diagnosis::LifecycleStopped,
            Self::AuditUnavailable => Diagnosis::AuditUnavailable,
            Self::UsageRequired => Diagnosis::UsageRequired,
        }
    }

    pub(in crate::run_engine::session) fn error(&self) -> crate::run_engine::agent::Error {
        use crate::run_engine::agent::Error;
        match self.diagnosis().cause() {
            Cause::Capacity => Error::limit("HISTORY_LIMIT", self.message(None)),
            Cause::Fixed(_, reason) if matches!(self, Self::RuntimeAborted) => {
                Error::Cancelled { reason: reason.into() }
            }
            Cause::Fixed(code, text) => Error::limit(code, text),
            Cause::Diagnostic(code, text) if matches!(self, Self::UsageRequired) => Error::model(code, text),
            Cause::Diagnostic(code, text) => Error::host(format!("{code}: {text}")),
            Cause::Reported => match self {
                Self::LedgerLimit { code, message } => Error::limit(*code, *message),
                Self::Memory { code, message } => Error::host(format!("{code}: {message}")),
                _ => Error::host(self.message(None)),
            },
            Cause::Invalid(text) => Error::config(text.map(str::to_owned).unwrap_or_else(|| self.message(None))),
            Cause::Stop => Error::Hook {
                code: ModelFailure::HOOK_STOP.into(),
                message: self.message(None),
            },
            Cause::Retained => Error::host(self.message(None)),
        }
    }
}
