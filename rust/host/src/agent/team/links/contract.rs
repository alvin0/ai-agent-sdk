//! Linked transports receive the same attributed, framed message as a local session.
use super::super::resident;
use super::{Cancel, Error};
use crate::{ContentBlock, observability::Logger};
use std::future::Future;

pub use resident::{LinkedAgentResult, LinkedAgentResultKind};

/// A remote agent. The team serializes calls to each transport independently.
/// Cancelling the send drops its future. Use the signal to stop any work the transport spawned.
pub trait LinkedAgentTransport: Send + 'static {
    /// Stable protocol name for the member view.
    fn protocol(&self) -> &str;
    /// Stable identity assigned by the remote service.
    fn agent_id(&self) -> &str;
    /// Deliver one message and return the remote outcome. A failed task is a successful delivery.
    fn send(&mut self, input: LinkedAgentSendInput) -> impl Future<Output = Result<LinkedAgentResult, Error>> + Send;
}

/// The same input reaches each transport regardless of the protocol it uses.
pub struct LinkedAgentSendInput {
    /// Owning team's identity.
    pub team_id: String,
    /// Unique within the team. Also appears in the initial content block.
    pub message_id: String,
    /// Team address of the sender.
    pub sender: String,
    /// Stable identity of the sending agent.
    pub sender_agent_id: String,
    /// Attributed message header and caller content.
    pub content: Vec<ContentBlock>,
    /// Linked to the send, team and operation deadline.
    pub signal: Cancel,
    /// Runtime logger scoped to this interaction, if configured.
    pub logger: Option<Logger>,
}

/// Link one remote agent to a local address, with no description by default.
pub struct LinkAgentOptions<T> {
    /// Address used by local members.
    pub name: String,
    /// Role description, omitted by default.
    pub description: Option<String>,
    /// Transport owned by this team until unlink or disposal.
    pub transport: T,
}

impl<T: LinkedAgentTransport> LinkAgentOptions<T> {
    /// Start with the member name and transport.
    pub fn new(name: impl Into<String>, transport: T) -> Self {
        Self {
            name: name.into(),
            transport,
            description: None,
        }
    }

    /// Supply a description visible in the roster.
    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }
}
