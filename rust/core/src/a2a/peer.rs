//! Protocol decisions for a unary JSON-RPC peer.
use super::{cards, contexts::Contexts, messages, policy, rpc, tasks::TaskState, wire};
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
    fields: serde_json::Map<String, Value>,
}

impl AgentCard {
    /// Build the default 1.0.0 card for a JSON-RPC interface.
    pub fn new(name: &str, url: &str) -> Result<Self, A2aError> {
        policy::key(&json!(name), "A2A linked agent id", false).map_err(A2aError)?;
        let card = cards::card(&json!({"id":name,"name":name}), &json!({"url":url})).map_err(A2aError)?;
        Ok(serde_json::from_value(card)?)
    }

    /// Select the first compatible unary endpoint.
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
            sender_agent_id: None,
            context_id: None,
        }
    }

    fn frame(&self, context: Option<String>, options: &LinkOptions) -> Value {
        let mut input = json!({"teamId":self.team_id,"sender":self.sender,"messageId":self.message_id,
            "content":[{"type":"text","text":self.text}]});
        let mut config = json!({});
        if let Some(agent) = &self.sender_agent_id {
            messages::insert(&mut input, "senderAgentId", json!(agent));
        }
        if let Some(length) = options.history_length {
            messages::insert(&mut config, "historyLength", json!(length));
        }
        let context = self.context_id.as_ref().or(context.as_ref());
        messages::send_request(&input, &json!(context), &config)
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
        check("transport response", size, self.max_transport_bytes)
    }
}

fn check(label: &str, size: usize, limit: u32) -> Result<(), A2aError> {
    if size > usize::try_from(limit).unwrap_or(usize::MAX) {
        return Err(A2aError(format!("A2A {label} exceeds the {limit}-byte limit")));
    }
    Ok(())
}

/// A pending unary call and its encoded envelope.
pub struct Outbound {
    key: String,
    id: u64,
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
        let packet = rpc::request("SendMessage", &wire::request(&frame), &json!(id));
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
        let result = rpc::response(&value, &json!(call.id), "SendMessage", None);
        let projection = wire::result(result)?;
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
