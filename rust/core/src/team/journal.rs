//! The wire adapter serializes only published effects. A resident host takes the operation by value.
use super::memory::Kind;
use crate::run_engine::agent::{MemorySnapshot, StoreOperation};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RestoredItem {
    pub(crate) id: String,
    pub(crate) kind: Kind,
    pub(crate) content: String,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}

#[derive(Serialize)]
pub(crate) struct Request {
    pub(crate) id: u32,
    #[serde(flatten)]
    pub(crate) operation: StoreOperation,
}

#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum Step {
    Call {
        request: Request,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        board: bool,
    },
    Board(super::forum::BoardAnswer),
    Ready(Value),
}

impl Step {
    pub(crate) fn render(self) -> Value {
        match self {
            Self::Ready(v) => v,
            other => serde_json::json!(other),
        }
    }
}
pub(crate) enum Receipt {
    Loaded(String, MemorySnapshot),
    Missing,
    Committed(String),
    Failed { cancelled: bool },
}

impl From<Value> for Receipt {
    fn from(mut result: Value) -> Self {
        let cancelled = result.pointer("/facts/callerAborted") == Some(&Value::Bool(true));
        let revision = result.get_mut("revision").map(Value::take);
        match (result.get("status").and_then(Value::as_str), revision) {
            (Some("loaded"), Some(Value::String(revision))) => {
                if let Some(value) = result.get_mut("snapshot")
                    && let Ok(snapshot) = serde_json::from_value(value.take())
                {
                    return Self::Loaded(revision, snapshot);
                }
                Self::Failed { cancelled }
            }
            (Some("not-found"), _) => Self::Missing,
            (Some("committed"), Some(Value::String(revision))) => Self::Committed(revision),
            _ => Self::Failed { cancelled },
        }
    }
}
