//! Direct turns have a pull boundary. Rust decides which errors precede it.
use super::{Reason, TerminalFault};
use serde::Serialize;

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum Exit<'a> {
    Close,
    Error,
    Aborted,
    Reject { message: &'a str },
    TypeError { message: &'a str },
    RangeError { message: &'a str },
    Rethrow { error: u32 },
    Stopped { message: &'a str },
}

impl<'a> Exit<'a> {
    pub(super) fn from_terminal(reason: &'a Reason) -> Self {
        match TerminalFault::from_reason(reason) {
            Some(TerminalFault::ProgramToolChoice { message }) => Self::Reject { message },
            Some(TerminalFault::InvalidContinuation) => Self::TypeError {
                message: crate::agent_loop::run_errors::INVALID_CONTINUATION,
            },
            Some(TerminalFault::InvalidReply { message }) => Self::TypeError { message },
            Some(TerminalFault::HistoryLimit { message }) => Self::RangeError { message },
            Some(TerminalFault::HostFailure { error }) => Self::Rethrow { error },
            Some(TerminalFault::LifecycleStopped { message }) => Self::Stopped { message },
            Some(
                TerminalFault::EventBufferOverflow
                | TerminalFault::LedgerLimit { .. }
                | TerminalFault::AuditUnavailable
                | TerminalFault::RuntimeAborted
                | TerminalFault::UsageRequired
                | TerminalFault::Memory { .. },
            )
            | None => match reason {
                Reason::Aborted => Self::Aborted,
                Reason::Error { .. } => Self::Error,
                Reason::Completed
                | Reason::ConcludedByTool { .. }
                | Reason::BudgetExhausted { .. }
                | Reason::MaxTokens
                | Reason::UsageUnavailable { .. }
                | Reason::EventBufferOverflow
                | Reason::HostFailure { .. }
                | Reason::HistoryLimit { .. } => Self::Close,
            },
        }
    }
}
