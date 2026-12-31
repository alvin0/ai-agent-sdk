//! Tokio-backed request handling, also available without an HTTP or stdio transport.
use super::{
    McpAgent, McpApprovals, McpError, McpRequest, McpRequestAuthInfo, McpResponse, McpServerErrorContext,
    McpServerFailure, McpServerOptions,
};
use crate::{Cancel, Tool, ToolDecision, ToolReview};

/// An MCP catalog with a Tokio timer for each operation and observer.
pub struct McpHandler(pub(super) crate::core::mcp::handler::McpHandler);

impl McpHandler {
    /// Begin with an empty catalog. Deadlines start when the request runs.
    pub fn new(options: McpServerOptions) -> Self {
        Self(crate::core::mcp::handler::McpHandler::new(options, tokio::time::sleep))
    }
    /// Immutable identity and resource budgets.
    pub fn options(&self) -> &McpServerOptions {
        self.0.options()
    }

    /// Register a tool, rejecting conflicting names.
    pub fn tool(self, tool: impl Tool + 'static) -> Result<Self, McpError> {
        self.0.tool(tool).map(Self)
    }
    /// Register a direct or session agent under its public tool name.
    pub fn agent(self, name: impl Into<String>, agent: impl McpAgent) -> Result<Self, McpError> {
        self.0.agent(name, agent).map(Self)
    }
    /// Review validated tool calls in registration order. No reviewers by default.
    pub fn before<F, Fut>(self, review: F) -> Self
    where
        F: Fn(ToolReview) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ToolDecision> + Send + 'static,
    {
        Self(self.0.before(review))
    }
    /// Handle requests for approval. Refused by default.
    pub fn approvals(self, broker: impl McpApprovals) -> Self {
        Self(self.0.approvals(broker))
    }
    /// Receive private diagnostics, bounded by the observer timeout. No reporter by default.
    pub fn on_error<F: Future<Output = ()> + Send + 'static>(
        self,
        report: impl Fn(McpServerFailure, McpServerErrorContext) -> F + Send + Sync + 'static,
    ) -> Self {
        Self(self.0.on_error(report))
    }
    /// Dispatch an anonymous request. Notifications have no reply.
    pub async fn handle(&self, request: McpRequest, cancel: Cancel) -> Option<McpResponse> {
        self.0.handle(request, cancel).await
    }
    /// Dispatch with application-verified authentication. Anonymous when omitted.
    pub async fn handle_with_auth(
        &self,
        request: McpRequest,
        cancel: Cancel,
        auth: Option<McpRequestAuthInfo>,
    ) -> Option<McpResponse> {
        self.0.handle_with_auth(request, cancel, auth).await
    }
}
