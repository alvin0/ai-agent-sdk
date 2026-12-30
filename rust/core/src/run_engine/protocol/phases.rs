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

/// How to present streamed reasoning. Providers may leave the classification unspecified.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReasoningKind {
    /// A summary of reasoning.
    Summary,
    /// Reasoning content.
    Content,
    /// No recognized classification. This is the default.
    #[default]
    Unknown,
}

impl ReasoningKind {
    pub(in crate::run_engine) fn fields(self) -> crate::model::ExtraFields {
        let value = match self {
            Self::Content => "content",
            Self::Summary => "summary",
            Self::Unknown => return crate::model::ExtraFields::new(),
        };
        crate::model::ExtraFields::from_iter([("kind".into(), Value::String(value.into()))])
    }

    pub(crate) fn from_chunk(kind: Option<&Value>) -> Self {
        match kind.and_then(Value::as_str) {
            Some("summary") => Self::Summary,
            Some("content") => Self::Content,
            _ => Self::Unknown,
        }
    }
}
