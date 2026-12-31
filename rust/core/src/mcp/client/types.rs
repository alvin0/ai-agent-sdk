use super::super::catalog;
use super::super::{defaults, options, result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fmt, sync::Arc};

pub(crate) const CLIENT: &str = "ai-agent-sdk";
pub(crate) const VERSION: &str = "0.0.0";

/// A connection, protocol or tool admission failure.
#[derive(Debug)]
#[non_exhaustive]
pub struct McpError {
    /// Details of the failed operation.
    pub message: String,
    /// JSON-RPC error code for remote failures only.
    pub code: Option<i64>,
    /// Authorization action when required. Absent for other failures.
    pub authorization: Option<super::auth::Authorization>,
}

impl McpError {
    /// Connection status for the failure, normally "failed".
    pub fn status(&self) -> &'static str {
        self.authorization.as_ref().map_or("failed", |a| a.status)
    }

    /// A local transport or protocol error without a JSON-RPC code.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: None,
            authorization: None,
        }
    }

    pub(super) fn fault(error: Value) -> Self {
        Self {
            message: error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("MCP error")
                .to_owned(),
            authorization: None,
            code: error.get("code").and_then(Value::as_i64),
        }
    }
}

impl fmt::Display for McpError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.message)
    }
}
impl std::error::Error for McpError {}

/// Negotiation policy when connecting to a server.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// Probe for discovery and fall back to initialization when unsupported.
    #[default]
    Auto,
    /// Open a legacy session with initialize and notifications/initialized.
    Legacy,
}

/// Shared HTTP and subprocess client settings.
#[derive(Clone)]
#[non_exhaustive]
pub struct ClientOptions {
    /// Local server identifier used in SDK tool names.
    pub server_name: String,
    /// Client identity, defaults to ai-agent-sdk.
    pub client_name: String,
    /// Identity version, defaults to 0.0.0.
    pub client_version: String,
    /// Probe for discovery by default.
    pub protocol: Protocol,
    /// Prefix local tool names with the server identifier, on by default.
    pub prefix_tool_names: bool,
    /// Permit concurrent calls to tools with an explicit read-only hint. Defaults to false.
    pub trust_read_only_annotations: bool,
    /// At most 1024 tools before filtering by default.
    pub max_tools: u32,
    /// Combined catalog size. Defaults to 4 MiB.
    pub max_catalog_bytes: u32,
    /// Maximum individual tool result size. Defaults to 4 MiB.
    pub max_tool_result_bytes: u32,
}

impl ClientOptions {
    /// Configure one local server name with the shared client defaults.
    pub fn new(server_name: impl Into<String>) -> Self {
        Self {
            server_name: server_name.into(),
            client_name: CLIENT.into(),
            client_version: VERSION.into(),
            protocol: Protocol::Auto,
            prefix_tool_names: true,
            trust_read_only_annotations: false,
            max_tools: defaults::MAX_TOOLS,
            max_catalog_bytes: defaults::CATALOG,
            max_tool_result_bytes: defaults::RESULT,
        }
    }

    pub(super) fn validate(&self) -> Result<(), McpError> {
        options::server_name(&json!(self.server_name)).map_err(McpError::fault)?;
        for (field, value) in [
            ("maxTools", self.max_tools),
            ("maxCatalogBytes", self.max_catalog_bytes),
            ("maxToolResultBytes", self.max_tool_result_bytes),
        ] {
            options::positive_integer(&json!({"field":field,"value":value})).map_err(McpError::fault)?;
        }
        Ok(())
    }

    pub(super) fn catalog(&self, rows: Vec<Value>, generation: &Arc<()>) -> Result<Vec<RemoteTool>, McpError> {
        let mut names = catalog::Names::default();
        rows.into_iter()
            .map(|row| {
                let name = row
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| McpError::new("Missing MCP tool name"))?;
                let local = options::public_name(&self.server_name, name, self.prefix_tool_names);
                if !names.unique(&local) {
                    return Err(McpError::new(catalog::duplicate(&self.server_name, &local)));
                }
                let description = row
                    .get("description")
                    .and_then(Value::as_str)
                    .map(result::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| fallback_description(name, &self.server_name));
                let schema = row
                    .get("inputSchema")
                    .filter(|v| v.is_object())
                    .ok_or_else(|| McpError::new("Missing MCP tool input schema"))?;
                Ok(RemoteTool {
                    name: local,
                    remote_name: name.into(),
                    description,
                    input_schema: schema.clone(),
                    output_schema: row
                        .get("outputSchema")
                        .filter(|v| v.is_object())
                        .cloned()
                        .map(catalog::output_schema),
                    concurrency_safe: catalog::concurrency_safe(self.trust_read_only_annotations, || {
                        Ok::<_, McpError>(row.pointer("/annotations/readOnlyHint") == Some(&Value::Bool(true)))
                    })?,
                    generation: generation.clone(),
                    admitted: name.to_owned(),
                })
            })
            .collect()
    }
}

pub(super) fn size(value: &impl Serialize) -> Result<u64, McpError> {
    let encoded = serde_json::to_vec(value).map_err(|e| McpError::new(e.to_string()))?;
    u64::try_from(encoded.len()).map_err(|_| McpError::new("MCP value too large"))
}

pub(crate) fn fallback_description(name: &str, server: &str) -> String {
    format!("Tool '{name}' from MCP server '{server}'.")
}

/// An admitted tool. Its local name can be passed directly to the client.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RemoteTool {
    /// SDK tool name, prefixed by default.
    pub name: String,
    /// Unmodified identifier for the remote server.
    pub remote_name: String,
    /// Description or the server-specific fallback.
    pub description: String,
    /// JSON Schema for the tool's argument object.
    pub input_schema: Value,
    /// SDK result schema wrapping the remote structured content, absent by default.
    pub output_schema: Option<Value>,
    /// True only for trusted read-only tools.
    pub concurrency_safe: bool,
    pub(super) generation: Arc<()>,
    pub(super) admitted: String,
}

/// Remote result including structured data and optional protocol metadata.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct McpToolResult {
    /// Ordered content blocks.
    pub content: Vec<crate::model::ContentBlock>,
    /// Structured fields when provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub structured_content: Option<Value>,
    /// Whether the tool failed. Missing means success.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    /// Metadata and extensions from the peer.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}
