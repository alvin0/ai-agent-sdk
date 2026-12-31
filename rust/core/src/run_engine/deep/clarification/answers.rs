//! Owned answers on the same question path used by all model tools.
use crate::run_engine::{
    Completion, EffectId,
    deep::clarification::{Answer, RequestId},
};
use serde::Serialize;
use std::collections::BTreeMap;

/// One or more user-provided strings for a single question.
#[derive(Clone, Debug, Serialize)]
pub struct UserInputAnswer {
    /// Selected labels or free-form values, in selection order.
    pub answers: Vec<String>,
}

/// Answers indexed by the question ID. Starts empty. The engine validates the complete set.
#[derive(Clone, Debug, Default, Serialize)]
pub struct UserInputResponse {
    /// A single entry per question.
    pub answers: BTreeMap<String, UserInputAnswer>,
}

impl UserInputResponse {
    /// Set or replace the answer to one question.
    pub fn answer(mut self, id: impl Into<String>, text: impl Into<String>) -> Self {
        self.answers.insert(
            id.into(),
            UserInputAnswer {
                answers: vec![text.into()],
            },
        );
        self
    }
}

/// Return the requested answers or withdraw the question.
#[derive(Clone, Debug)]
pub enum UserInputDecision {
    /// Return a complete set of answers.
    Answered(UserInputResponse),
    /// The user withdrew the question.
    Abort,
    /// The broker failed before answering. The tool receives this diagnostic.
    Failed(String),
}

impl From<UserInputResponse> for UserInputDecision {
    fn from(value: UserInputResponse) -> Self {
        Self::Answered(value)
    }
}

impl RequestId {
    /// An application-assigned id for a standalone request. Agent turns use the supplied tool call id.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
    /// The identity the broker must use to resolve a question.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Completion {
    /// Complete a user-input wait. None means the supplied time limit elapsed.
    pub fn user_input(id: EffectId, request_id: RequestId, decision: Option<UserInputDecision>) -> Self {
        let answer = match decision {
            None => Answer::Unanswered { request_id },
            Some(UserInputDecision::Failed(message)) => Answer::Failed {
                request_id,
                thrown: crate::run_engine::thrown::Thrown::execution(
                    crate::run_engine::protocol::ToolFailure {
                        code: "TOOL_FAILED".into(),
                        message,
                        extra: Default::default(),
                    },
                    false,
                ),
            },
            Some(UserInputDecision::Abort) => Answer::Aborted { request_id },
            Some(UserInputDecision::Answered(reply)) => Answer::Answered {
                request_id,
                response: serde_json::json!(reply),
            },
        };
        Self::UserInputSettled { id, answer }
    }
}
