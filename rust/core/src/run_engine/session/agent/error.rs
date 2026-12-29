//! Errors crossing the application boundary.
use std::{fmt, time::Duration};

/// A configuration error, host failure or interrupted operation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The agent or session could not be opened.
    Config { message: String },
    /// Provider failure with retry metadata retained.
    Model {
        code: String,
        message: String,
        retryable: bool,
        retry_after: Option<Duration>,
        status: Option<u16>,
    },
    /// A failure to prepare or run a tool.
    Tool { code: String, message: String },
    /// A hard limit stopped work.
    Limit { code: String, message: String },
    /// The caller cancelled this operation.
    Cancelled { reason: String },
    /// A host capability or an engine exchange failed.
    Host { message: String },
}

impl Error {
    /// Invalid agent or session settings.
    pub fn config(message: impl Into<String>) -> Self {
        Self::Config {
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
            code: "TOOL_FAILED".into(),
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
            Self::Config { message } | Self::Host { message } => f.write_str(message),
            Self::Cancelled { reason } => f.write_str(reason),
            Self::Model { code, message, .. } | Self::Tool { code, message } | Self::Limit { code, message } => {
                write!(f, "{code}: {message}")
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<crate::run_engine::WireFault> for Error {
    fn from(value: crate::run_engine::WireFault) -> Self {
        Self::host(value.to_string())
    }
}
