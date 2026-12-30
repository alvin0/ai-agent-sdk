//! Transport contract supplied by the team module when both parts land.
use crate::{Cancel, ContentBlock, Error, observability::Logger};

/// A remote peer owned and serialized by a team.
pub trait LinkedAgentTransport: Send + 'static {
    /// Transport identity for the roster.
    fn protocol(&self) -> &str;
    /// Agent id for the roster.
    fn agent_id(&self) -> &str;
    /// Send with the caller's message id, metadata, and cancellation token.
    fn send(&mut self, input: LinkedAgentSendInput) -> impl Future<Output = Result<LinkedAgentResult, Error>> + Send;
}

/// A send from one team member.
pub struct LinkedAgentSendInput {
    /// Team id.
    pub team_id: String,
    /// Unique team message id.
    pub message_id: String,
    /// Name of the sending member.
    pub sender: String,
    /// Agent representing that member.
    pub sender_agent_id: String,
    /// Ordered message content.
    pub content: Vec<ContentBlock>,
    /// Cancellation of this send only.
    pub signal: Cancel,
    /// Optional scoped logger.
    pub logger: Option<Logger>,
}

/// Message or task returned by the remote agent.
pub struct LinkedAgentResult {
    /// Remote conversation id.
    pub context_id: String,
    /// Text for the team.
    pub text: String,
    /// Task id, absent for direct messages.
    pub task_id: Option<String>,
    /// Whether execution succeeded.
    pub succeeded: bool,
    /// Remote task status.
    pub state: Option<String>,
}
impl LinkedAgentResult {
    pub(super) fn message(context_id: String, text: String) -> Self {
        Self {
            context_id,
            text,
            task_id: None,
            succeeded: true,
            state: None,
        }
    }
    pub(super) fn task(context_id: String, id: String, text: String, succeeded: bool) -> Self {
        Self {
            task_id: Some(id),
            succeeded,
            ..Self::message(context_id, text)
        }
    }
    pub(super) fn state(mut self, state: &str) -> Self {
        self.state = Some(state.to_owned());
        self
    }
}
