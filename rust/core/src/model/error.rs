use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ModelErrorCode {
    Auth,
    RateLimit,
    Server,
    Timeout,
    Transport,
    Aborted,
    #[serde(rename = "MODEL_TEARDOWN_TIMEOUT")]
    TeardownTimeout,
    InvalidRequest,
    MalformedResponse,
    StreamClosed,
    UnsupportedContent,
    UnsupportedOption,
    Unknown,
    ContextWindowExceeded,
    Quota,
    EmptyResponse,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ErrorCause {
    pub name: String,
    pub message: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WireError {
    pub code: ModelErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<ErrorCause>,
}

impl WireError {
    pub fn new(code: ModelErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            cause: None,
        }
    }

    pub fn with_cause(mut self, name: impl Into<String>, message: impl Into<String>) -> Self {
        self.cause = Some(ErrorCause {
            name: name.into(),
            message: message.into(),
        });
        self
    }
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for WireError {}
