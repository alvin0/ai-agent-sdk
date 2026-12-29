//! Failures carry structured evidence in addition to the public diagnostic.
use crate::embedding::errors;
use std::fmt;

/// One provider rejection, before the retry policy is applied.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderError {
    /// Stable provider failure code.
    pub code: String,
    /// Message supplied by the provider.
    pub message: String,
    /// Whether this class of failure can be retried.
    pub retryable: bool,
    /// Optional provider requested delay.
    pub retry_after_ms: Option<f64>,
    /// Transport status, if known.
    pub status: Option<u16>,
    /// Original input positions, populated by the machine when absent.
    pub item_indexes: Vec<u32>,
}

impl ProviderError {
    /// Construct a rejection with no transport metadata.
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        let code = code.into();
        Self {
            retryable: crate::runtime::config::DEFAULT_CODES.contains(&code.as_str()),
            code,
            message: message.into(),
            retry_after_ms: None,
            status: None,
            item_indexes: Vec::new(),
        }
    }
}

/// A validation failure, with only the evidence relevant to that rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    /// Stable SDK code.
    pub code: &'static str,
    /// Public diagnostic.
    pub message: String,
    /// Original input positions.
    pub item_indexes: Vec<u32>,
    /// Offending coordinate within a vector.
    pub position: Option<u32>,
    /// Expected width or token bound.
    pub limit: Option<f64>,
}

impl Issue {
    pub(super) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            item_indexes: Vec::new(),
            position: None,
            limit: None,
        }
    }

    pub(super) fn items(mut self, items: Vec<u32>) -> Self {
        self.item_indexes = items;
        self
    }

    pub(super) fn limit(mut self, limit: f64) -> Self {
        self.limit = Some(limit);
        self
    }
}

/// Stage at which a call was cancelled.
#[derive(Clone, Debug, PartialEq)]
pub enum Cancellation {
    /// The call stopped before the planner was exhausted.
    Call,
    /// A batch was cancelled before a send.
    Dispatch(Vec<u32>),
    /// A retry timer was interrupted.
    Wait(Vec<u32>),
}

/// All failures of a logical embedding call.
#[derive(Clone, Debug, PartialEq)]
pub enum EmbeddingError {
    /// Invalid model, options or host protocol.
    Configuration(String),
    /// A prepared generation could not serve this request.
    Request(Issue),
    /// An input violated a declared bound.
    Limit(Issue),
    /// A physical send failed.
    Provider(ProviderError),
    /// The provider's vectors failed validation.
    InvalidVector(Issue),
    /// The operation was cancelled.
    Cancelled(Cancellation),
}

impl EmbeddingError {
    /// Stable machine-readable failure code.
    pub fn code(&self) -> &str {
        match self {
            Self::Configuration(_) => errors::CONFIGURATION_INVALID,
            Self::Request(i) | Self::InvalidVector(i) | Self::Limit(i) => i.code,
            Self::Provider(failure) => &failure.code,
            Self::Cancelled(_) => errors::ABORTED,
        }
    }

    /// Original input positions affected by the failure.
    pub fn item_indexes(&self) -> &[u32] {
        match self {
            Self::Configuration(_) | Self::Cancelled(Cancellation::Call) => &[],
            Self::Request(i) | Self::InvalidVector(i) | Self::Limit(i) => &i.item_indexes,
            Self::Provider(failure) => &failure.item_indexes,
            Self::Cancelled(Cancellation::Dispatch(items) | Cancellation::Wait(items)) => items,
        }
    }

    pub(super) fn protocol() -> Self {
        Self::Configuration("invalid embedding receipt".into())
    }
}

impl fmt::Display for EmbeddingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Configuration(message) => message,
            Self::Request(i) | Self::InvalidVector(i) | Self::Limit(i) => &i.message,
            Self::Provider(failure) => &failure.message,
            Self::Cancelled(Cancellation::Call) => "embedding call aborted before every batch was dispatched",
            Self::Cancelled(Cancellation::Dispatch(_)) => "embedding call aborted before dispatch",
            Self::Cancelled(Cancellation::Wait(_)) => "embedding call aborted while waiting to retry",
        })
    }
}

impl std::error::Error for EmbeddingError {}
