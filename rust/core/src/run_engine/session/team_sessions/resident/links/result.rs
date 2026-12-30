//! Transport-neutral results, shared by the admission and accounting paths.
use serde::Serialize;

/// The service either returned a message or supplied a task identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkedAgentResultKind {
    /// A direct response.
    Message,
    /// A task whose outcome is independent of the success of the delivery.
    Task,
}

/// An accepted response, retained in the mailbox. It contains no implicit token charge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedAgentResult {
    /// Direct answer or task.
    pub kind: LinkedAgentResultKind,
    /// Whether the task succeeded, true for a message.
    pub succeeded: bool,
    /// Remote agent's answer or diagnostic.
    pub text: String,
    /// Remote conversation.
    pub context_id: String,
    /// Provider task identifier, absent for an ordinary message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// Provider state, omitted by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

impl LinkedAgentResult {
    /// A successful message without a task identifier or state.
    pub fn message(context_id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            kind: LinkedAgentResultKind::Message,
            succeeded: true,
            text: text.into(),
            context_id: context_id.into(),
            task_id: None,
            state: None,
        }
    }

    /// A task result, with no state by default.
    pub fn task(
        context_id: impl Into<String>,
        task_id: impl Into<String>,
        text: impl Into<String>,
        succeeded: bool,
    ) -> Self {
        Self {
            kind: LinkedAgentResultKind::Task,
            succeeded,
            task_id: Some(task_id.into()),
            ..Self::message(context_id, text)
        }
    }

    /// Set the remote state. On a failed task the state explains the outcome to the lead.
    pub fn state(mut self, state: impl Into<String>) -> Self {
        self.state = Some(state.into());
        self
    }
}
