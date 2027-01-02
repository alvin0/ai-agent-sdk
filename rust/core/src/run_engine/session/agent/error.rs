//! Errors crossing the application boundary.
use std::{fmt, time::Duration};

/// A team or worker handle can no longer be used for the requested operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum TeamError {
    /// The team has been closed.
    Closed,
    /// The owner of the team has been dropped.
    Dropped,
    /// A worker was removed or its name was reused for another generation.
    Detached,
    /// The supplied handle belongs to another team.
    ForeignWorker,
}

impl fmt::Display for TeamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Closed => super::super::team_sessions::DISPOSED,
            Self::Dropped => "team dropped",
            Self::Detached => "worker is no longer attached",
            Self::ForeignWorker => "worker is no longer attached to this team",
        })
    }
}

impl std::error::Error for TeamError {}

/// A configuration error, host failure or interrupted operation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A team operation used a handle that is no longer valid.
    Team(TeamError),
    /// Cancellation or disposal exhausted the shared deadline.
    TeamTimeout {
        /// Stable cancellation or disposal error code.
        code: String,
        /// Public error text, including the deadline in milliseconds.
        message: String,
        /// Members with unsettled operations at the deadline, once per member.
        members: Vec<String>,
    },
    /// The agent or session could not be opened.
    Config { message: String },
    /// The supplied memory binding cannot be used for this session.
    MemoryBinding(super::MemoryErrorCode),
    /// Provider failure with retry metadata retained.
    Model {
        code: String,
        message: String,
        retryable: bool,
        retry_after: Option<Duration>,
        status: Option<u16>,
    },
    /// A lifecycle hook handler or transport failed.
    HookHandler {
        /// The handler diagnostic, without the request body.
        message: String,
    },
    /// A turn hook failed, timed out or did not stop within the teardown limit.
    Hook { code: String, message: String },
    /// A failure to prepare or run a tool.
    Tool { code: String, message: String },
    /// A tool error that ends the turn instead of requesting another model step.
    FatalTool {
        /// Stable application or SDK code.
        code: String,
        /// Model-safe error description.
        message: String,
    },
    /// A hard limit stopped work.
    Limit { code: String, message: String },
    /// The caller cancelled this operation.
    Cancelled { reason: String },
    /// A host capability or an engine exchange failed.
    Host { message: String },
}

impl Error {
    /// Safe message for the runtime run result. Internal diagnostics stay on the original error.
    pub fn run_message(&self) -> &str {
        let stop = match self {
            Self::Hook { code, message } if code == crate::run_engine::ModelFailure::HOOK_STOP => {
                Some(message.as_str())
            }
            _ => None,
        };
        crate::composition::run_failure_message(stop, |message| message)
    }

    /// Members still running at the team deadline, empty for all other errors.
    pub fn unresponsive_members(&self) -> &[String] {
        match self {
            Self::TeamTimeout { members, .. } => members,
            _ => &[],
        }
    }

    pub(super) fn from_tool_diagnostic(diagnostic: &crate::run_engine::FailureDiagnostic) -> Self {
        let failure = diagnostic.tool_failure();
        crate::run_engine::ToolError {
            code: failure.code,
            message: failure.message,
            disposition: crate::tool::errors::ToolErrorDisposition::of(diagnostic.fatal_tool),
        }
        .into()
    }

    /// Invalid agent or session settings.
    pub fn config(message: impl Into<String>) -> Self {
        Self::Config {
            message: message.into(),
        }
    }

    /// Report a lifecycle hook transport or execution failure.
    pub fn hook_handler(message: impl Into<String>) -> Self {
        Self::HookHandler {
            message: message.into(),
        }
    }

    /// Host capability failure.
    pub fn host(message: impl Into<String>) -> Self {
        Self::Host {
            message: message.into(),
        }
    }

    /// A non-retryable model error.
    pub fn model(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Model {
            code: code.into(),
            message: message.into(),
            status: None,
            retry_after: None,
            retryable: false,
        }
    }

    /// An execution failure that the model can react to.
    pub fn tool(message: impl Into<String>) -> Self {
        Self::Tool {
            code: crate::tool::errors::TOOL_ERROR_CODES.failed.into(),
            message: message.into(),
        }
    }

    /// The caller's wall-clock deadline elapsed while a run was active.
    pub fn deadline() -> Self {
        Self::limit("RUN_TIMEOUT", "the run exceeded its deadline")
    }

    /// An exceeded hard limit.
    pub fn limit(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Limit {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MemoryBinding(code) => f.write_str(code.message()),
            Self::Team(reason) => reason.fmt(f),
            Self::HookHandler { message }
            | Self::Config { message }
            | Self::Hook { message, .. }
            | Self::Host { message } => f.write_str(message),
            Self::Cancelled { reason } => f.write_str(reason),
            Self::Model { code, message, .. }
            | Self::Tool { code, message }
            | Self::FatalTool { code, message }
            | Self::Limit { code, message }
            | Self::TeamTimeout { code, message, .. } => {
                write!(f, "{code}: {message}")
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<crate::run_engine::WireFault> for Error {
    fn from(value: crate::run_engine::WireFault) -> Self {
        if let crate::run_engine::WireFault::Run(fault) = &value
            && fault.is_history_limit()
        {
            return Self::limit("HISTORY_LIMIT", fault.to_string());
        }
        Self::host(value.to_string())
    }
}
