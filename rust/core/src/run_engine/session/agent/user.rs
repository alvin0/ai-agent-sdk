//! Typed prompts with optional caller-assigned identities. The session owns history admission.
use super::{Image, document::Document};
use crate::model::{ContentBlock, ExtraFields, Message};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Provenance for a user-role message. Defaults to the person making the request.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
#[non_exhaustive]
pub enum MessageSource {
    /// A person supplied this input.
    #[default]
    User,
    /// Content assembled by the application.
    App {
        /// Application component which produced the input.
        producer: String,
    },
    /// One result supplied on behalf of a tool call.
    Tool {
        /// Corresponding tool call.
        call_id: String,
    },
    /// Input supplied by a routed provider.
    Model {
        /// Route that produced the original message.
        provider: String,
        /// Model on that route.
        model: String,
        /// Provider-specific state. Omit when the provider supplied none.
        #[serde(skip_serializing_if = "Option::is_none")]
        replay_state: Option<Value>,
    },
    /// Mail from a team member.
    AgentMessage {
        /// Team instance.
        team_id: String,
        /// Delivery identifier.
        message_id: String,
        /// Sender's member name.
        sender: String,
        /// Sender's agent identity.
        sender_agent_id: String,
    },
    /// Input from an A2A protocol peer.
    A2aMessage {
        /// Peer context.
        context_id: String,
        /// Peer message.
        message_id: String,
        /// Optional task on the peer. Absent for standalone messages.
        #[serde(skip_serializing_if = "Option::is_none")]
        task_id: Option<String>,
    },
}

/// Ordered user input. The host assigns a fresh identity unless one is supplied.
#[derive(Clone, Debug, Default)]
pub struct UserMessage {
    id: Option<String>,
    content: Vec<ContentBlock>,
    source: MessageSource,
}

impl<T: Into<String>> From<T> for UserMessage {
    fn from(text: T) -> Self {
        Self::new().text(text)
    }
}

impl UserMessage {
    /// Begin an empty prompt from the user. Add content before running.
    pub fn new() -> Self {
        Self::default()
    }

    /// Preserve a caller-assigned message id. Each new input gets a fresh id by default.
    /// Duplicate ids are rejected by the history when admitting the message.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Supply provenance instead of the default user.
    pub fn source(mut self, source: MessageSource) -> Self {
        self.source = source;
        self
    }

    /// Append a text block, preserving preceding attachments.
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.content.push(ContentBlock {
            kind: "text".into(),
            fields: ExtraFields::from_iter([("text".into(), Value::String(text.into()))]),
        });
        self
    }

    /// Append an image. No image is included by default.
    pub fn image(mut self, image: Image) -> Self {
        self.content.push(image.into());
        self
    }

    /// Append a PDF or provider document reference. None are included by default.
    pub fn document(mut self, document: Document) -> Self {
        self.content.push(document.into());
        self
    }

    pub(super) fn needs_identity(&self) -> bool {
        self.id.is_none()
    }

    /// Build an identified message for use with a history store.
    /// The supplied id is the fallback if the message has no caller-assigned identity.
    pub fn into_message(self, id: impl Into<String>) -> Message {
        Message {
            role: "user".into(),
            content: self.content,
            extra: ExtraFields::from_iter([
                ("id".into(), Value::String(self.id.unwrap_or_else(|| id.into()))),
                ("source".into(), json!(self.source)),
            ]),
        }
    }
}

/// Direct invocations read the existing conversation without appending another user message.
#[derive(Debug, Clone, Copy)]
pub enum DirectEntry {
    /// Preserve the agent lifecycle around this turn.
    Agent,
    /// Show a single plain turn with literal answer markers.
    Turn,
}

/// A prompt, an attributed message or an invocation from existing history.
#[derive(Debug)]
pub enum UserInput {
    /// Process the session's pending messages without inventing an additional user prompt.
    Pending,
    /// Plain text. The session supplies user provenance.
    Text(String),
    /// An ordered message with explicit content blocks.
    Message(UserMessage),
    /// Use the caller's existing history.
    History(DirectEntry),
}

impl<T: Into<String>> From<T> for UserInput {
    fn from(value: T) -> Self {
        Self::Text(value.into())
    }
}

impl From<UserMessage> for UserInput {
    fn from(value: UserMessage) -> Self {
        Self::Message(value)
    }
}
