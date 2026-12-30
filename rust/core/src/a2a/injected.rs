//! Typed replies for application transports that already implement the A2A protocol.
use super::{
    handler::TaskEvent,
    messages,
    peer::{A2aError, AgentReply, LinkOptions, LinkState, Outbound},
    tasks::{PartContent, Role, TaskPart},
    updates::{self, StreamResponse},
    wire,
};
use futures_util::{Stream, StreamExt, stream::BoxStream};
use serde_json::{Value, json};

/// Message or task update from a custom A2A client.
pub enum ClientEvent {
    /// Direct response without a task.
    Message {
        /// Unique response identifier.
        message_id: String,
        /// Conversation to continue.
        context_id: String,
        /// Sender, usually the agent.
        role: Role,
        /// Text and attachments in original order.
        parts: Vec<TaskPart>,
    },
    /// One snapshot or incremental update.
    Task(TaskEvent),
}

impl ClientEvent {
    /// A plain text reply from the agent.
    pub fn text(id: &str, context: &str, text: &str) -> Self {
        Self::Message {
            message_id: id.into(),
            context_id: context.into(),
            role: Role::Agent,
            parts: vec![TaskPart::new(PartContent::Text(text.into()), "text/plain")],
        }
    }

    fn packet(self, name: &str) -> Value {
        match self {
            Self::Message {
                message_id,
                context_id,
                role,
                parts,
            } => {
                let payload = json!({"messageId":message_id,"contextId":context_id,"role":role,"parts":parts});
                let mut message = wire::outgoing(&payload);
                messages::insert(&mut message, "role", json!(role));
                json!({"message":message})
            }
            Self::Task(event) => event.payload(name),
        }
    }

    /// Convert to the same observed event as a decoded HTTP response.
    pub fn into_update(self, name: &str) -> Result<StreamResponse, A2aError> {
        updates::project(&self.packet(name))
    }
}

/// An owned, interruptible sequence. Dropping it releases the transport.
pub struct ClientEvents(BoxStream<'static, Result<ClientEvent, A2aError>>);
impl ClientEvents {
    /// Read one event. None means the transport reached EOF.
    pub async fn next(&mut self) -> Result<Option<ClientEvent>, A2aError> {
        self.0.next().await.transpose()
    }
}

/// A complete reply or an asynchronous stream of task updates.
pub enum ClientResponse {
    /// One message or task snapshot.
    Unary(Box<ClientEvent>),
    /// A stream. It is reduced with the normal stream and byte limits.
    Stream(ClientEvents),
}
impl ClientResponse {
    /// Return a plain text reply from the agent.
    pub fn text(id: &str, context: &str, text: &str) -> Self {
        Self::Unary(Box::new(ClientEvent::text(id, context, text)))
    }
    /// Deliver events until the stream ends or the caller cancels it.
    pub fn stream(events: impl Stream<Item = Result<ClientEvent, A2aError>> + Send + 'static) -> Self {
        Self::Stream(ClientEvents(Box::pin(events)))
    }
}
impl LinkState {
    /// Adopt a typed response under the same budget as a wire reply.
    pub fn finish_event(
        &mut self,
        call: Outbound,
        event: ClientEvent,
        (name, options, time): (&str, &LinkOptions, f64),
    ) -> Result<AgentReply, A2aError> {
        let result = wire::result(json!({"result":event.packet(name)}))?;
        self.adopt(call, result, (options, time))
    }
}
