//! Connect to an MCP tool catalog. Requires the `companion-mcp` feature.
use crate::core::mcp::client::http::Session;
pub use crate::core::mcp::client::{
    Client, ClientOptions, Incoming, McpError, McpToolResult, Protocol, RemoteTool, Rpc, Transport,
    auth::{Authorization, BearerAuth, Challenge},
    http::HttpOptions,
};
use reqwest::{RequestBuilder, Url};
use serde_json::Value;

/// A client connected to an HTTP MCP endpoint.
pub type HttpClient = Client<Http>;

/// HTTP transport with a dedicated redirect-free pool for the admitted origin.
pub struct Http {
    url: Url,
    client: reqwest::Client,
    session: Session,
    notifications: Option<reqwest::Response>,
}

/// Validate the endpoint, negotiate the MCP protocol and discover the first catalog.
/// HTTPS is required. Private networks and redirects are disabled by default.
/// JSON and SSE replies must nest fewer than 128 arrays and objects, including
/// the RPC envelope. Deeper replies return an MCP recursion limit error.
pub async fn connect_http(options: ClientOptions, http: HttpOptions) -> Result<HttpClient, McpError> {
    let url = Url::parse(&http.url).map_err(|_| McpError::new("Invalid MCP endpoint"))?;
    let host = url.host_str().unwrap_or_default();
    let credentials = !url.username().is_empty() || url.password().is_some();
    let session = http.admit(url.scheme(), host, (url.origin().ascii_serialization(), credentials))?;
    let client = crate::client::new().map_err(|_| McpError::new("Cannot create MCP transport"))?;
    Client::connect(
        options,
        Http {
            url,
            client,
            session,
            notifications: None,
        },
    )
    .await
}

impl Http {
    async fn prepare(&self, rpc: &Rpc, stream: bool) -> Result<RequestBuilder, McpError> {
        let mut request = if stream {
            self.client.get(self.url.clone())
        } else {
            self.client.post(self.url.clone())
        };
        for (name, value) in self.session.headers(rpc, stream).await? {
            request = request.header(name, value);
        }
        Ok(request)
    }

    async fn send(&self, rpc: &Rpc, body: Vec<u8>) -> Result<reqwest::Response, McpError> {
        let response = self
            .prepare(rpc, false)
            .await?
            .body(body.clone())
            .send()
            .await
            .map_err(|_| McpError::new("MCP request failed"))?;
        let challenge = response.headers().get("www-authenticate").and_then(|v| v.to_str().ok());
        if !self.session.replay(response.status().as_u16(), challenge).await? {
            return Ok(response);
        }
        drop(response);
        self.prepare(rpc, false)
            .await?
            .body(body)
            .send()
            .await
            .map_err(|_| McpError::new("MCP request failed"))
    }

    async fn post(&mut self, rpc: &Rpc) -> Result<reqwest::Response, McpError> {
        let body = serde_json::to_vec(&rpc.message).map_err(|e| McpError::new(e.to_string()))?;
        let response = self.send(rpc, body).await?;
        let id = response.headers().get("mcp-session-id").and_then(|v| v.to_str().ok());
        self.session.accept(response.status().as_u16(), id)?;
        Ok(response)
    }

    async fn streamed(&mut self, rpc: &Rpc, mut response: reqwest::Response) -> Result<Value, McpError> {
        let mut stream = self.session.replies();
        loop {
            let chunk = response
                .chunk()
                .await
                .map_err(|_| McpError::new("MCP response failed"))?;
            for event in stream.messages(chunk.as_deref())? {
                match rpc.incoming(event?) {
                    Incoming::Ignore => (),
                    Incoming::Matched(value) => return Ok(value),
                    Incoming::Answer(reply) => drop(self.post(&reply).await?),
                }
            }
            if chunk.is_none() {
                return Err(McpError::new("Missing MCP reply"));
            }
        }
    }
}

impl Transport for Http {
    async fn exchange(&mut self, rpc: Rpc) -> Result<Option<Value>, McpError> {
        let mut response = self.post(&rpc).await?;
        if rpc.subscribes() {
            self.notifications = self
                .prepare(&rpc, true)
                .await?
                .send()
                .await
                .ok()
                .filter(|r| r.status().is_success());
            return Ok(None);
        }
        let media = response.headers().get("content-type").and_then(|v| v.to_str().ok());
        if Session::streaming(media) {
            return self.streamed(&rpc, response).await.map(Some);
        }
        let mut data = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| McpError::new("MCP response failed"))?
        {
            self.session.check(data.len().saturating_add(chunk.len()))?;
            data.extend_from_slice(&chunk);
        }
        let reply = Session::decode(&data)?;
        Ok(Some(reply))
    }

    async fn cancel(&mut self, rpc: Rpc) {
        let _sent = tokio::time::timeout(std::time::Duration::from_millis(250), self.post(&rpc)).await;
    }

    async fn close(&mut self) -> Result<(), McpError> {
        self.notifications = None;
        Ok(())
    }
}

mod agents;
mod handler;
pub use handler::McpHandler;
mod process;
mod serve;
mod web;
pub use crate::core::io::{HttpRequest, HttpResponse};
pub use crate::core::mcp::handler::{
    AgentReply, Era, HeaderPolicy, McpAgent, McpAgentSessionContext, McpApprovals, McpFuture, McpOperation, McpRequest,
    McpRequestAuthInfo, McpResponse, McpServerErrorContext, McpServerEvent, McpServerFailure, McpServerOptions,
    ResponseMode,
};
pub use agents::{McpConversation, McpSessionAgent};
pub use process::{Process, StdioClient, StdioOptions, StdioStartupError, connect_stdio};
pub use serve::{McpCloseError, McpServerCloseReport, McpServerHandle, McpServerState, McpStdioServer, serve_stdio};
pub use web::{McpNotifier, McpWebServer};
