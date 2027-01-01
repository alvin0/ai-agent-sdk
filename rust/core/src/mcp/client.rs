//! MCP negotiation and request state independent of the endpoint transport.
pub mod auth;
pub mod http;
mod incoming;
pub use incoming::Incoming;
pub mod stdio;
mod types;
use super::catalog;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;
#[cfg(feature = "js-glue")]
pub(crate) use types::{CLIENT, VERSION, fallback_description};
pub use types::{ClientOptions, McpError, McpToolResult, Protocol, RemoteTool};

pub(super) const CURRENT: &str = "2026-07-28";
pub(super) const LEGACY: &str = "2025-11-25";

// Stdio can contain logging lines and SSE can carry other event formats.
// A complete JSON message beyond the tree limit must not be mistaken for
// unrelated traffic: waiting for another message could block indefinitely.
fn parse_message(bytes: &[u8]) -> Result<Option<Value>, McpError> {
    match serde_json::from_slice(bytes) {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.to_string().starts_with("recursion limit exceeded") => {
            Err(McpError::new(format!("Invalid MCP reply: {error}")))
        }
        Err(_) => Ok(None),
    }
}

/// A single RPC. Notifications do not carry an id or expect a response.
#[non_exhaustive]
pub struct Rpc {
    /// Complete JSON-RPC message to send.
    pub message: Value,
    /// Protocol version for transport metadata. Absent during initialization.
    pub version: Option<String>,
}

/// An ordered request transport. Implementors provide HTTP or process I/O.
pub trait Transport: Send {
    /// Probe for protocol discovery before the initial tools/list. Enabled for HTTP.
    fn discovery_probe(&self) -> bool {
        true
    }

    /// Write a request or notification and read the reply when required.
    fn exchange(&mut self, rpc: Rpc) -> impl Future<Output = Result<Option<Value>, McpError>> + Send;
    /// Attempt to notify a peer of cancellation. A transport may drop this notification.
    fn cancel(&mut self, _rpc: Rpc) -> impl Future<Output = ()> + Send {
        std::future::ready(())
    }
    /// Release the connection and stop any background work.
    fn close(&mut self) -> impl Future<Output = Result<(), McpError>> + Send;
}

/// A connected server and its published local tools.
pub struct Client<T> {
    options: ClientOptions,
    transport: T,
    version: Option<String>,
    sequence: u64,
    revision: u64,
    tools: Vec<RemoteTool>,
    generation: Arc<()>,
    closed: bool,
}

impl<T: Transport> Client<T> {
    /// Connect and publish the first catalog. Release transport resources on failure.
    pub async fn connect(options: ClientOptions, transport: T) -> Result<Self, McpError> {
        let mut client = Self {
            options,
            transport,
            version: None,
            sequence: 0,
            revision: 0,
            generation: Arc::default(),
            tools: Vec::new(),
            closed: false,
        };
        if let Err(error) = client.start().await {
            let _closed = client.close().await;
            return Err(error);
        }
        Ok(client)
    }

    /// Published catalog. Each successful refresh replaces the entire slice.
    pub fn tools(&self) -> &[RemoteTool] {
        &self.tools
    }

    /// Current catalog revision. Starts at one after discovery.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// A connected client is ready until closed.
    pub fn status(&self) -> &'static str {
        if self.closed { "closed" } else { "ready" }
    }

    /// Idempotently close this client and discard the catalog.
    pub async fn close(&mut self) -> Result<(), McpError> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        self.tools.clear();
        self.revision = catalog::advance(self.revision);
        self.transport.close().await
    }

    /// Request all catalog pages. Rejection leaves the existing catalog unchanged.
    pub async fn refresh(&mut self) -> Result<(), McpError> {
        let mut rows = Vec::new();
        let mut bytes = 2u64;
        let mut seen = HashSet::new();
        let mut params = Value::Null;
        loop {
            let page = self.request("tools/list", params).await?;
            let tools = page
                .get("tools")
                .and_then(Value::as_array)
                .ok_or_else(|| McpError::new("Invalid MCP tool catalog"))?;
            for tool in tools {
                bytes = bytes
                    .saturating_add(types::size(tool)?)
                    .saturating_add(u64::from(!rows.is_empty()));
                rows.push(tool.clone());
            }
            super::lifecycle::catalog_limit(&json!({"serverName":self.options.server_name,
                "count":rows.len(),"maxTools":self.options.max_tools,
                "bytes":bytes,"maxCatalogBytes":self.options.max_catalog_bytes}))
            .map_err(McpError::fault)?;
            let Some(cursor) = page.get("nextCursor").and_then(Value::as_str) else {
                break;
            };
            if !seen.insert(cursor.to_owned()) || tools.is_empty() {
                return Err(McpError::new("Invalid MCP catalog cursor"));
            }
            params = json!({"cursor":cursor});
        }
        self.tools = self.options.catalog(rows, &self.generation)?;
        self.revision = catalog::advance(self.revision);
        Ok(())
    }

    /// Call an admitted tool by its local name. Return remote tool errors as results.
    pub async fn call(&mut self, name: &str, arguments: Value) -> Result<McpToolResult, McpError> {
        let remote = self
            .tools
            .iter()
            .find(|item| item.name == name)
            .ok_or_else(|| McpError::new(format!("Unknown MCP tool '{name}'")))?
            .admitted
            .clone();
        self.call_remote(&remote, arguments).await
    }

    /// Call a saved tool from this connection. Reconnecting invalidates retained definitions.
    pub async fn call_tool(&mut self, tool: &RemoteTool, arguments: Value) -> Result<McpToolResult, McpError> {
        catalog::generation(!self.closed && Arc::ptr_eq(&tool.generation, &self.generation)).map_err(McpError::new)?;
        self.call_remote(&tool.admitted, arguments).await
    }

    async fn call_remote(&mut self, remote: &str, arguments: Value) -> Result<McpToolResult, McpError> {
        let value = self
            .request("tools/call", json!({"name":remote,"arguments":arguments}))
            .await?;
        super::remote_tool::check(
            &self.options.server_name,
            remote,
            types::size(&value)?,
            u64::from(self.options.max_tool_result_bytes),
        )
        .map_err(McpError::fault)?;
        serde_json::from_value(value).map_err(|error| McpError::new(error.to_string()))
    }

    fn identity(&self) -> Value {
        json!({"name":self.options.client_name,"version":self.options.client_version})
    }

    async fn start(&mut self) -> Result<(), McpError> {
        self.options.validate()?;
        if self.options.protocol == Protocol::Auto {
            self.version = Some(CURRENT.into());
            if !self.transport.discovery_probe() {
                return self.refresh().await;
            }
            match self.request("server/discover", Value::Null).await {
                Ok(result) if supports(&result) => return self.refresh().await,
                Err(error) if error.code != Some(-32601) => return Err(error),
                _ => self.version = None,
            }
        }
        let init = json!({"protocolVersion":LEGACY,"capabilities":{},"clientInfo":self.identity()});
        let reply = self.request("initialize", init).await?;
        let version = reply
            .get("protocolVersion")
            .and_then(Value::as_str)
            .filter(|v| matches!(*v, LEGACY | "2025-06-18" | "2025-03-26" | "2024-11-05"))
            .ok_or_else(|| McpError::new("Unsupported MCP version"))?;
        self.version = Some(version.to_owned());
        let message = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        self.transport
            .exchange(Rpc {
                message,
                version: self.version.clone(),
            })
            .await?;
        self.refresh().await
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, McpError> {
        if self.closed {
            return Err(McpError::new("MCP client is closed"));
        }
        let id = if method == "server/discover" {
            json!("server-discover-probe-1")
        } else {
            let id = self.sequence;
            self.sequence = id
                .checked_add(1)
                .ok_or_else(|| McpError::new("MCP request id overflow"))?;
            json!(id)
        };
        let mut message = json!({"jsonrpc":"2.0","id":id,"method":method});
        let current = self.version.as_deref() == Some(CURRENT);
        if let Some(fields) = message.as_object_mut()
            && (current || !params.is_null())
        {
            let mut params = params.as_object().cloned().unwrap_or_default();
            if current {
                params.insert(
                    "_meta".into(),
                    json!({"io.modelcontextprotocol/protocolVersion":CURRENT,
                    "io.modelcontextprotocol/clientInfo":self.identity(),
                    "io.modelcontextprotocol/clientCapabilities":{}}),
                );
            }
            fields.insert("params".into(), Value::Object(params));
        }
        let rpc = Rpc {
            message,
            version: self.version.clone(),
        };
        let reply = self
            .transport
            .exchange(rpc)
            .await?
            .ok_or_else(|| McpError::new("Missing MCP reply"))?;
        response(reply, id, current)
    }
}

fn supports(value: &Value) -> bool {
    value
        .get("supportedVersions")
        .and_then(Value::as_array)
        .is_some_and(|versions| versions.iter().any(|version| version == CURRENT))
}

fn response(reply: Value, id: Value, current: bool) -> Result<Value, McpError> {
    if reply.get("id") != Some(&id) || reply.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(McpError::new("Unexpected JSON-RPC response"));
    }
    if let Some(error) = reply.get("error") {
        return Err(McpError::fault(error.clone()));
    }
    let mut result = reply
        .get("result")
        .and_then(Value::as_object)
        .cloned()
        .ok_or_else(|| McpError::new("Missing MCP result"))?;
    if current && result.remove("resultType") != Some(json!("complete")) {
        return Err(McpError::new("Expected a complete MCP result"));
    }
    Ok(Value::Object(result))
}
