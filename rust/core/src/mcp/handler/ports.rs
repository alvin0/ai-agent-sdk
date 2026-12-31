//! Agent sessions and tool approval are owned by the hosting application.
use super::{McpError, McpHandler};
use crate::run_engine::agent::{Cancel, ToolDecision, ToolReview, ToolSchema, pending::ApprovalDecision};
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeMap, pin::Pin, sync::Arc};

/// Bearer metadata verified by the hosting HTTP middleware. Never inferred from request headers.
#[derive(Clone)]
#[non_exhaustive]
pub struct McpRequestAuthInfo {
    /// Access token supplied by the middleware.
    pub token: String,
    /// Authenticated client identifier.
    pub client_id: String,
    /// Granted scopes.
    pub scopes: Vec<String>,
    /// Expiration in epoch seconds. Absent by default.
    pub expires_at: Option<u64>,
    /// Resource URI. Absent by default.
    pub resource: Option<String>,
    /// Application claims, empty by default.
    pub extra: BTreeMap<String, Value>,
}
impl McpRequestAuthInfo {
    /// Capture an authenticated identity and its granted permissions.
    pub fn new(token: impl Into<String>, client: impl Into<String>, scopes: impl IntoIterator<Item = String>) -> Self {
        Self {
            token: token.into(),
            client_id: client.into(),
            scopes: scopes.into_iter().collect(),
            expires_at: None,
            resource: None,
            extra: BTreeMap::new(),
        }
    }
}

/// Protocol era of an incoming request.
#[derive(Clone, Copy, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Era {
    /// Versioned JSON-RPC over legacy transports.
    #[default]
    Legacy,
    /// The request carries modern protocol metadata.
    Modern,
}

/// Facts made available to session factories. No mutable protocol state is shared.
#[derive(Clone)]
#[non_exhaustive]
pub struct McpAgentSessionContext {
    /// Requested conversation, absent by default.
    pub conversation_id: Option<String>,
    /// Authentication metadata. None unless supplied by the application.
    pub auth: Option<Arc<McpRequestAuthInfo>>,
    /// Request protocol.
    pub era: Era,
    /// JSON-RPC id rendered as text.
    pub request_id: String,
    /// Scoped request cancellation.
    pub cancel: Cancel,
}

/// A single server invocation. Its future may borrow the exported object.
pub type McpFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, McpError>> + Send + 'a>>;

/// A named server agent. Most applications can use McpSessionAgent directly.
pub trait McpAgent: Send + Sync + 'static {
    /// Agent identity, independent of its public tool name.
    fn id(&self) -> &str;
    /// Optional tool description, generated from the agent name by default.
    fn description(&self) -> Option<&str> {
        None
    }
    /// Session agents accept a conversation id. One-shot agents do not.
    fn session(&self) -> bool {
        true
    }
    /// Run one admitted turn, returning an SDK response for projection.
    fn run(&self, context: McpAgentSessionContext, input: String) -> McpFuture<'_, AgentReply>;
}

/// Result of a single turn, with the session id when known.
pub enum AgentReply {
    /// A session factory returned an agent with a different id.
    WrongSession(String),
    /// Completed SDK answer and optional conversation id.
    Answer {
        /// Owning snapshot of the answer.
        response: Box<crate::run_engine::agent::Response>,
        /// Actual session id or None for one-shot agents.
        conversation_id: Option<String>,
    },
}

/// Approval port, implemented by the SDK's ApprovalBroker.
pub trait McpApprovals: Send + Sync + 'static {
    /// Ask about a validated tool call.
    fn request(&self, review: ToolReview, reason: Option<String>) -> McpFuture<'_, ApprovalDecision>;
}
pub(super) type Before = Box<dyn Fn(ToolReview) -> Pin<Box<dyn Future<Output = ToolDecision> + Send>> + Send + Sync>;

impl McpHandler {
    /// Register a named agent. Export names must be unique across agents and tools.
    pub fn agent(mut self, name: impl Into<String>, agent: impl McpAgent) -> Result<Self, McpError> {
        let label = agent.id();
        let session = agent.session();
        let name = name.into();
        let description = agent
            .description()
            .map(str::to_string)
            .unwrap_or_else(|| super::super::exports::description(if session { label } else { &name }, session));
        let schema = ToolSchema {
            name,
            description,
            parameters: super::super::exports::parameters(session),
            timeout: None,
        };
        self.insert(schema, super::Target::Agent(Box::new(agent)))?;
        Ok(self)
    }

    /// Review validated tool arguments before invocation. None by default.
    pub fn before<F, Fut>(mut self, review: F) -> Self
    where
        F: Fn(ToolReview) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ToolDecision> + Send + 'static,
    {
        self.review.push(Box::new(move |input| Box::pin(review(input))));
        self
    }

    /// Select an approval broker. A request for approval without one is refused.
    pub fn approvals(mut self, broker: impl McpApprovals) -> Self {
        self.approvals = Some(Box::new(broker));
        self
    }
}
