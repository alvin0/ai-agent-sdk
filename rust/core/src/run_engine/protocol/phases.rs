//! What a part of a reply is for.
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TextPhase {
    Commentary,
    FinalAnswer,
    Unknown,
}

impl TextPhase {
    pub(in crate::run_engine) fn from_chunk(phase: Option<&Value>) -> Self {
        match phase.and_then(Value::as_str) {
            Some("commentary") => Self::Commentary,
            Some("final-answer") => Self::FinalAnswer,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReasoningKind {
    Summary,
    Content,
    Unknown,
}

impl ReasoningKind {
    pub(in crate::run_engine) fn from_chunk(kind: Option<&Value>) -> Self {
        match kind.and_then(Value::as_str) {
            Some("summary") => Self::Summary,
            Some("content") => Self::Content,
            _ => Self::Unknown,
        }
    }
}
