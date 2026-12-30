//! Decisions that a turn hook returns. Only the exact words change the turn.
use super::{super::Fault, loose};
use crate::model::Message;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use std::sync::Arc;

/// Any answer other than `retry` lets the request fail.
#[derive(Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum RetryDecision {
    /// Keep the failure, including its partial output and usage.
    #[default]
    Fail,
    /// Ask the engine to repeat the request within the remaining budget.
    Retry,
}

impl<'de> Deserialize<'de> for RetryDecision {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        let answer = Value::deserialize(decoder)?;
        Ok(if answer.as_str() == Some("retry") {
            Self::Retry
        } else {
            Self::Fail
        })
    }
}

/// The messages that a hook puts first. Null leaves the place to the memory of
/// the session, and is an error when no memory takes it.
#[derive(Debug, Deserialize)]
#[serde(transparent)]
pub struct Prepend(Option<Vec<Arc<Message>>>);

impl Default for Prepend {
    fn default() -> Self {
        Self(Some(Vec::new()))
    }
}

impl From<Vec<Arc<Message>>> for Prepend {
    fn from(messages: Vec<Arc<Message>>) -> Self {
        Self(Some(messages))
    }
}

impl Prepend {
    pub(in crate::run_engine) fn resolve(self, memory: bool) -> Result<Vec<Arc<Message>>, Fault> {
        self.0
            .or_else(|| memory.then(Vec::new))
            .ok_or_else(|| Fault::InvalidHistoryContent {
                message: "decision.prepend is not iterable".into(),
            })
    }
}

#[derive(Debug)]
pub enum StepDecision {
    Proceed {
        prepend: Prepend,
        messages: Option<Vec<Arc<Message>>>,
    },
    Reject {
        reason: String,
    },
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct StepFields {
    kind: Value,
    prepend: Prepend,
    #[serde(deserialize_with = "list")]
    messages: Option<Vec<Arc<Message>>>,
    reason: Value,
}

/// A list can be absent. Null is not a list of messages.
fn list<'de, D: Deserializer<'de>>(decoder: D) -> Result<Option<Vec<Arc<Message>>>, D::Error> {
    Vec::deserialize(decoder).map(Some)
}

impl<'de> Deserialize<'de> for StepDecision {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        let fields: StepFields = loose::fields(decoder)?;
        Ok(if fields.kind.as_str() == Some("reject") {
            Self::Reject {
                reason: text(fields.reason),
            }
        } else {
            Self::Proceed {
                prepend: fields.prepend,
                messages: fields.messages,
            }
        })
    }
}

fn text(value: Value) -> String {
    match value {
        Value::String(text) => text,
        Value::Null => "the step was rejected without a reason".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Prepend, RetryDecision, StepDecision};
    use serde_json::{Value, from_value, json};

    #[test]
    fn only_the_exact_word_retries() -> Result<(), serde_json::Error> {
        assert_eq!(from_value::<RetryDecision>(json!("retry"))?, RetryDecision::Retry);
        for other in [
            json!("RETRY"),
            json!(true),
            json!({"kind": "retry"}),
            json!([]),
            Value::Null,
        ] {
            assert_eq!(from_value::<RetryDecision>(other)?, RetryDecision::Fail);
        }
        Ok(())
    }

    #[test]
    fn only_a_memory_takes_the_place_of_a_null_prepend() -> Result<(), serde_json::Error> {
        assert!(Prepend::default().resolve(false).is_ok());
        for memory in [false, true] {
            let null: Prepend = from_value(Value::Null)?;
            assert_eq!(null.resolve(memory).is_ok(), memory);
        }
        Ok(())
    }

    #[test]
    fn a_step_proceeds_unless_it_is_rejected() -> Result<(), serde_json::Error> {
        for other in [
            json!({}),
            json!([1]),
            json!("reject"),
            json!(5),
            json!({"kind": "stop", "extra": 1}),
        ] {
            assert!(matches!(
                from_value(other)?,
                StepDecision::Proceed { messages: None, .. }
            ));
        }
        assert!(from_value::<StepDecision>(json!({"messages": null})).is_err());
        assert!(from_value::<StepDecision>(json!({"prepend": 5})).is_err());
        let rejected = from_value(json!({"kind": "reject", "reason": "no", "extra": true}))?;
        assert!(matches!(rejected, StepDecision::Reject { reason } if reason == "no"));
        assert!(matches!(
            from_value(json!({"kind": "reject"}))?,
            StepDecision::Reject { .. }
        ));
        Ok(())
    }
}
