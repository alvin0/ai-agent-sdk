//! Protocol decisions for a JSON-RPC peer.
use super::{cards, contexts::Contexts, messages, policy, server::check, tasks::TaskState, wire};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;

/// Maximum number of remembered contexts in the default link.
pub const CONTEXTS: u32 = 1_000;
/// Default inactivity window, in milliseconds.
pub const CONTEXT_TTL: u32 = 30 * 60_000;
/// Default logical message budget, in bytes.
pub const MESSAGE_BYTES: u32 = 1_048_576;
/// Default HTTP receive budget, in bytes.
pub const WIRE_BYTES: u32 = 16_777_216;

/// A validation, transport, remote RPC or execution failure.
#[derive(Debug)]
pub struct A2aError(pub String);

impl fmt::Display for A2aError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for A2aError {}
impl From<serde_json::Error> for A2aError {
    fn from(e: serde_json::Error) -> Self {
        Self(e.to_string())
    }
}

/// An advertised protocol interface.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Interface {
    /// Absolute URL.
    pub url: String,
    /// Transport binding, normally JSONRPC.
    pub protocol_binding: String,
    /// Protocol version, normally 1.0.
    pub protocol_version: String,
    /// Tenant name, empty for the default tenant.
    #[serde(default)]
    pub tenant: String,
}

/// Discovery card preserving optional capabilities and extensions.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct AgentCard {
    /// Agent name, also the default link id.
    pub name: String,
    /// Public purpose.
    pub description: String,
    /// Advertised interfaces in preference order.
    pub supported_interfaces: Vec<Interface>,
    /// Application version.
    pub version: String,
    #[serde(flatten)]
    pub(super) fields: serde_json::Map<String, Value>,
}

impl AgentCard {
    /// Build the default 1.0.0 card for a JSON-RPC interface.
    pub fn new(name: &str, url: &str) -> Result<Self, A2aError> {
        Self::configured(name, name, None, json!({"url":url}))
    }

    /// Validate the public identity and project card options using the shared definition rules.
    pub fn configured(id: &str, name: &str, description: Option<&str>, options: Value) -> Result<Self, A2aError> {
        policy::key(&json!(id), "A2A linked agent id", false).map_err(A2aError)?;
        let agent = json!({"id":id,"name":name,"description":description});
        let card = cards::card(&agent, &options).map_err(A2aError)?;
        Ok(serde_json::from_value(card)?)
    }

    /// Enforce the card size budget and require at least one interface.
    pub fn validate(&self, options: &LinkOptions) -> Result<(), A2aError> {
        check(
            "Agent Card",
            serde_json::to_vec(self)?.len(),
            options.max_response_bytes,
        )?;
        super::links::interfaces(self.supported_interfaces.len())
    }
    /// Select the first compatible JSON-RPC endpoint.
    pub fn endpoint(&self) -> Result<&str, A2aError> {
        self.supported_interfaces
            .iter()
            .find(|i| i.protocol_binding == "JSONRPC" && i.protocol_version == "1.0")
            .map(|i| i.url.as_str())
            .ok_or_else(|| A2aError("No A2A JSONRPC 1.0 interface".into()))
    }
}

/// Message from a team member. The link remembers the latest context by team and sender.
#[derive(Clone)]
#[non_exhaustive]
pub struct SendMessage {
    /// Team identity.
    pub team_id: String,
    /// Member identity.
    pub sender: String,
    /// Unique id supplied by the sender.
    pub message_id: String,
    /// User text to send.
    pub text: String,
    /// Ordered attachments and text in place of the text field. Empty by default.
    pub parts: Vec<super::tasks::TaskPart>,
    /// Agent attribution. Omitted by default.
    pub sender_agent_id: Option<String>,
    /// Explicit task conversation. Absent by default.
    pub context_id: Option<String>,
}

impl SendMessage {
    /// Start a text message without a pinned context or agent identity.
    pub fn text(team: &str, sender: &str, id: &str, text: &str) -> Self {
        Self {
            team_id: team.into(),
            sender: sender.into(),
            message_id: id.into(),
            text: text.into(),
            parts: Vec::new(),
            sender_agent_id: None,
            context_id: None,
        }
    }

    /// Replace text with the team's ordered content, preserving all extension blocks.
    pub fn blocks(&mut self, blocks: Vec<crate::model::ContentBlock>) -> Result<(), A2aError> {
        self.parts = blocks
            .into_iter()
            .map(|block| {
                let part = messages::content_part(&serde_json::to_value(block)?);
                serde_json::from_value(part)
            })
            .collect::<Result<_, _>>()?;
        Ok(())
    }
    /// Convert ordered A2A parts to the same content blocks delivered by the JavaScript host.
    pub fn content(&self) -> Value {
        if self.parts.is_empty() {
            json!([{"type":"text","text":self.text}])
        } else {
            messages::parts_to_content(&json!(self.parts))
        }
    }
    fn frame(&self, context: Option<String>, options: &LinkOptions) -> Value {
        let mut input = json!({"teamId":self.team_id,"sender":self.sender,"messageId":self.message_id,
            "content":[{"type":"text","text":self.text}]});
        let mut config = json!({});
        if let Some(modes) = &options.accepted_output_modes {
            messages::insert(&mut config, "acceptedOutputModes", json!(modes));
        }
        if let Some(agent) = &self.sender_agent_id {
            messages::insert(&mut input, "senderAgentId", json!(agent));
        }
        if let Some(length) = options.history_length {
            messages::insert(&mut config, "historyLength", json!(length));
        }
        let context = self.context_id.as_ref().or(context.as_ref());
        let mut frame = messages::send_request(&input, &json!(context), &config);
        if !self.parts.is_empty()
            && let Some(message) = frame.get_mut("message")
        {
            messages::insert(message, "parts", json!(self.parts));
        }
        frame
    }
}

/// What the remote agent returned.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReplyKind {
    /// Direct message.
    Message,
    /// Task snapshot.
    Task,
}

/// The SDK projection of a unary reply.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct AgentReply {
    /// Message or task.
    pub kind: ReplyKind,
    /// True for an agent message or completed task.
    pub succeeded: bool,
    /// Text from message parts, artifacts or task history.
    pub text: String,
    /// Remote context, if assigned.
    pub context_id: Option<String>,
    /// Task identifier, if assigned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// Present for a task with status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<TaskState>,
}

/// Limits and origin policy for a single remote agent.
#[non_exhaustive]
pub struct LinkOptions {
    /// Base URL for well-known card discovery.
    pub base_url: String,
    /// Card URL or relative path. Defaults to .well-known/agent-card.json.
    pub card_path: String,
    /// Restrict discovery and all advertised interfaces. Unrestricted by default.
    pub allowed_origins: Option<Vec<String>>,
    /// Reject HTTP URLs. Disabled by default.
    pub require_https: bool,
    /// Allow private destinations. Enabled by default.
    pub allow_private_network: bool,
    /// Request a bounded history. Omitted by default.
    pub history_length: Option<u32>,
    /// Enable older JSON-RPC interfaces when offered by a card. Defaults to false.
    pub legacy_compat: bool,
    /// Interface selected during discovery. Defaults to JSON-RPC 1.0.
    pub binding: super::binding::Binding,
    /// Override the agent id, which otherwise comes from the card name.
    pub agent_id: Option<String>,
    /// Override streaming support advertised on the card. Defaults to card negotiation.
    pub streaming: Option<bool>,
    /// Defaults to text/plain and application/json.
    pub accepted_output_modes: Option<Vec<String>>,
    /// Extra request headers, omitted from discovery. Empty by default.
    pub service_parameters: std::collections::BTreeMap<String, String>,
    /// Follow at most five validated redirects. Defaults to false.
    pub allow_redirects: bool,
    /// Per-discovery and per-request time limit. Defaults to 2147483647 ms.
    pub timeout_ms: u32,
    /// Bound for canceling an interrupted read. Defaults to 30 seconds.
    pub teardown_timeout_ms: u32,
    /// Maximum updates per stream. Defaults to 10000.
    pub max_stream_events: u32,
    /// Maximum total size of serialized stream updates. Defaults to 8 MiB.
    pub max_stream_bytes: u32,
    /// Maximum contexts, 1000 by default.
    pub max_contexts: u32,
    /// Inactivity deadline, 30 minutes by default.
    pub context_ttl_ms: u32,
    /// Logical request size, 1 MiB by default.
    pub max_request_bytes: u32,
    /// Projected response size, 1 MiB by default.
    pub max_response_bytes: u32,
    /// Maximum bytes per HTTP response, 16 MiB by default.
    pub max_transport_bytes: u32,
}
impl LinkOptions {
    /// Start with the SDK link defaults. Restrict origins before accepting untrusted URLs.
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            card_path: ".well-known/agent-card.json".into(),
            allowed_origins: None,
            require_https: false,
            allow_private_network: true,
            history_length: None,
            agent_id: None,
            legacy_compat: false,
            binding: Default::default(),
            streaming: None,
            accepted_output_modes: None,
            service_parameters: Default::default(),
            allow_redirects: false,
            timeout_ms: super::links::DEADLINE,
            teardown_timeout_ms: super::links::TEARDOWN,
            max_stream_events: super::links::EVENTS,
            max_stream_bytes: super::links::STREAM_BYTES,
            max_contexts: CONTEXTS,
            context_ttl_ms: CONTEXT_TTL,
            max_request_bytes: MESSAGE_BYTES,
            max_response_bytes: MESSAGE_BYTES,
            max_transport_bytes: WIRE_BYTES,
        }
    }

    /// Validate a parsed discovery or interface URL before doing I/O.
    pub fn admit(
        &self,
        label: &str,
        (scheme, host): (&str, &str),
        (origin, user_info): (String, bool),
    ) -> Result<(), A2aError> {
        let url = json!({"protocol":format!("{scheme}:"),"hostname":host,"origin":origin,"credentials":user_info});
        let policy = json!({"requireHttps":self.require_https,"allowedOrigins":self.allowed_origins,
            "allowPrivateNetwork":self.allow_private_network});
        cards::endpoint(&url, &policy, label).map_err(A2aError)?;
        for (name, count) in [
            ("timeoutMs", self.timeout_ms),
            ("teardownTimeoutMs", self.teardown_timeout_ms),
            ("maxStreamEvents", self.max_stream_events),
            ("maxStreamBytes", self.max_stream_bytes),
            ("historyLength", self.history_length.unwrap_or(1)),
            ("maxContexts", self.max_contexts),
            ("contextTtlMs", self.context_ttl_ms),
            ("maxRequestBytes", self.max_request_bytes),
            ("maxResponseBytes", self.max_response_bytes),
            ("maxTransportBytes", self.max_transport_bytes),
        ] {
            if count == 0 {
                return Err(A2aError(format!("{name} must be a positive integer")));
            }
        }
        Ok(())
    }

    /// Enforce the transport limit before appending a chunk.
    pub fn check_size(&self, size: usize) -> Result<(), A2aError> {
        check("HTTP response", size, self.max_transport_bytes)
    }
}

/// A pending unary call and its encoded envelope.
pub struct Outbound {
    key: String,
    pub(super) id: u64,
    /// Complete JSON-RPC payload.
    pub body: Vec<u8>,
}

/// Per-link conversation state. The transport serializes calls.
#[derive(Default)]
pub struct LinkState {
    contexts: Contexts,
    next: u64,
}
impl LinkState {
    /// Prepare one request, using milliseconds since the link opened.
    pub fn prepare(&mut self, input: SendMessage, options: &LinkOptions, time: f64) -> Result<Outbound, A2aError> {
        let key = json!([input.team_id, input.sender]).to_string();
        let limits = (f64::from(options.context_ttl_ms), f64::from(options.max_contexts));
        let context = self
            .contexts
            .reserve(&key, time, limits)
            .map_err(|()| A2aError(format!("A2A link reached its {}-context limit", options.max_contexts)))?;
        self.contexts.release(&key);
        let frame = input.frame(context, options);
        check("request", serde_json::to_vec(&frame)?.len(), options.max_request_bytes)?;
        self.next = self
            .next
            .checked_add(1)
            .ok_or_else(|| A2aError("Exhausted A2A request ids".into()))?;
        let id = self.next;
        let packet = options.binding.encode(&frame, id, options.streaming == Some(true));
        Ok(Outbound {
            key,
            id,
            body: serde_json::to_vec(&packet)?,
        })
    }

    /// Verify the RPC id and response budget before adopting the peer's context id.
    pub fn finish(
        &mut self,
        call: Outbound,
        body: &[u8],
        (options, time): (&LinkOptions, f64),
    ) -> Result<AgentReply, A2aError> {
        let value: Value = serde_json::from_slice(body)?;
        let result = options.binding.receive(value, call.id, None);
        self.adopt(call, wire::result(result)?, (options, time))
    }

    /// Finalize streaming after EOF and adopt the context only on success.
    pub fn finish_stream(
        &mut self,
        call: Outbound,
        updates: super::updates::Updates,
        (options, time): (&LinkOptions, f64),
    ) -> Result<AgentReply, A2aError> {
        self.adopt(call, updates.projection()?, (options, time))
    }

    fn adopt(
        &mut self,
        call: Outbound,
        projection: Value,
        (options, time): (&LinkOptions, f64),
    ) -> Result<AgentReply, A2aError> {
        check(
            "response",
            serde_json::to_vec(&projection)?.len(),
            options.max_response_bytes,
        )?;
        let reply: AgentReply = serde_json::from_value(projection)?;
        if let Some(id) = reply.context_id.as_ref().filter(|id| !id.is_empty()) {
            self.contexts.record(call.key, id.clone(), time);
        }
        Ok(reply)
    }
}
