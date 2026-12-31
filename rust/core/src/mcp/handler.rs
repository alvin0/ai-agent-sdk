//! Serve application tools over JSON-RPC without owning the transport.
use super::{
    TextEncoding,
    client::{CURRENT, LEGACY, McpError},
    server,
};
use crate::run_engine::agent::{Cancel, Tool, ToolContext, ToolSchema};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
mod dispatch;
mod envelope;
mod header;
mod listen;
mod ports;
mod reply;
mod scope;
mod web;
use crate::run_engine::agent::ToolReview;
use dispatch::Invocation;
pub use envelope::ResponseMode;
pub use header::HeaderPolicy;
pub use ports::{AgentReply, Era, McpAgent, McpAgentSessionContext, McpApprovals, McpFuture, McpRequestAuthInfo};
pub use scope::{McpOperation, McpServerErrorContext, McpServerFailure};
pub use web::McpServerEvent;

/// Identity and byte budgets for an MCP tool server.
#[non_exhaustive]
pub struct McpServerOptions {
    /// Public server name.
    pub name: String,
    /// Public server version.
    pub version: String,
    /// Maximum number of exported agents and tools combined. Defaults to 1,024.
    pub max_exports: u32,
    /// Byte budget for export metadata. Defaults to 4 MiB.
    pub max_definition_bytes: u32,
    /// Optional instructions returned during initialization. Absent by default.
    pub instructions: Option<String>,
    /// Refuse requests without modern protocol metadata. Off by default.
    pub reject_legacy: bool,
    /// Listener capacity. Defaults to 1,024. Zero refuses new subscriptions.
    /// With the SDK's static catalog every accepted listen completes immediately, so no
    /// keepalive timer is needed.
    pub max_subscriptions: u32,
    /// Modern reply format. Defaults to automatic selection.
    pub response_mode: ResponseMode,
    /// Return private exception details to clients. Disabled by default.
    pub expose_internal_errors: bool,
    /// Per-operation deadline. Also bounds each HTTP body read and stdio read or write.
    /// Defaults to the maximum timer delay (2,147,483,647 ms).
    pub operation_timeout_ms: u32,
    /// Time to settle a cancelled invocation. Defaults to 30 seconds.
    pub teardown_timeout_ms: u32,
    /// Maximum time to await a diagnostic observer. Defaults to five seconds.
    pub observer_timeout_ms: u32,
    /// Raw HTTP adapter stream limit. Defaults to 4 MiB, before the handler's own input checks.
    pub max_request_body_size: u32,
    /// Argument budget before execution. Defaults to 1 MiB.
    pub max_input_bytes: u32,
    /// Result budget after execution. Defaults to 4 MiB.
    pub max_output_bytes: u32,
}

impl McpServerOptions {
    /// Start with the SDK input and output budgets.
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
            instructions: None,
            response_mode: ResponseMode::Auto,
            reject_legacy: false,
            max_subscriptions: 1024,
            expose_internal_errors: false,
            operation_timeout_ms: 2_147_483_647,
            teardown_timeout_ms: 30_000,
            observer_timeout_ms: 5_000,
            max_exports: 1024,
            max_definition_bytes: 4 * 1024 * 1024,
            max_request_body_size: 4 * 1024 * 1024,
            max_input_bytes: 1024 * 1024,
            max_output_bytes: super::defaults::RESULT,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Id {
    Text(String),
    Number(i64),
}

#[derive(Deserialize)]
#[serde(tag = "method")]
enum Method {
    #[serde(rename = "initialize")]
    Initialize { params: Init },
    #[serde(rename = "server/discover")]
    Discover,
    #[serde(rename = "tools/list")]
    List {
        #[serde(default)]
        params: List,
    },
    #[serde(rename = "tools/call")]
    Call { params: Call },
    #[serde(rename = "subscriptions/listen")]
    Listen {
        #[serde(default)]
        params: listen::Listen,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
struct Init {
    #[serde(rename = "protocolVersion")]
    version: String,
}

#[derive(Default, Deserialize)]
struct List {
    #[serde(rename = "_meta")]
    meta: Option<Value>,
}

#[derive(Deserialize)]
struct Call {
    name: String,
    #[serde(default = "empty")]
    arguments: Value,
    #[serde(rename = "_meta")]
    meta: Option<Value>,
}

fn empty() -> Value {
    json!({})
}

/// A request or notification deserialized from an incoming JSON-RPC message.
#[derive(Deserialize)]
pub struct McpRequest {
    jsonrpc: String,
    id: Option<Id>,
    #[serde(flatten)]
    method: Method,
}

/// A serializable JSON-RPC response preserving the caller's string or numeric id.
#[derive(Serialize)]
pub struct McpResponse {
    jsonrpc: &'static str,
    id: Id,
    #[serde(flatten)]
    outcome: Outcome,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Result(Value),
    Error { code: i32, message: &'static str },
}

struct Entry {
    schema: ToolSchema,
    target: Target,
}
enum Target {
    Tool(Box<dyn Tool>),
    Agent(Box<dyn McpAgent>),
}

/// A shareable catalog and transport-independent request handler.
pub struct McpHandler {
    options: McpServerOptions,
    hooks: scope::Hooks,
    entries: Vec<Entry>,
    review: Vec<ports::Before>,
    approvals: Option<Box<dyn McpApprovals>>,
}

impl McpHandler {
    /// Begin with no tools. Each invocation gets an independent cancellation scope.
    pub fn new<F: Future<Output = ()> + Send + 'static>(
        options: McpServerOptions,
        timer: impl Fn(std::time::Duration) -> F + Send + Sync + 'static,
    ) -> Self {
        Self {
            options,
            hooks: scope::Hooks::new(timer),
            entries: Vec::new(),
            review: Vec::new(),
            approvals: None,
        }
    }

    /// Inspect immutable server options, including transport byte budgets.
    pub fn options(&self) -> &McpServerOptions {
        &self.options
    }

    /// Expose one SDK tool. Capture its schema once and reject conflicting names.
    pub fn tool(mut self, tool: impl Tool + 'static) -> Result<Self, McpError> {
        let schema = tool.schema();
        self.insert(schema, Target::Tool(Box::new(tool)))?;
        Ok(self)
    }

    /// Dispatch one message. Notifications do not produce responses.
    pub async fn handle(&self, request: McpRequest, cancel: Cancel) -> Option<McpResponse> {
        self.handle_with_auth(request, cancel, None).await
    }

    /// Supply caller-verified authentication metadata. Requests without middleware have no identity.
    pub async fn handle_with_auth(
        &self,
        request: McpRequest,
        cancel: Cancel,
        auth: Option<McpRequestAuthInfo>,
    ) -> Option<McpResponse> {
        let id = request.id?;
        let outcome = if request.jsonrpc != "2.0" {
            Outcome::Error {
                code: -32600,
                message: "Invalid Request",
            }
        } else {
            self.dispatch(request.method, &id, (cancel, auth.map(Arc::new))).await
        };
        Some(McpResponse {
            jsonrpc: "2.0",
            id,
            outcome,
        })
    }

    fn initialize(&self, version: &str, info: Value) -> Value {
        let version = match version {
            "2025-06-18" | "2025-03-26" | "2024-11-05" => version,
            _ => LEGACY,
        };
        let mut init = json!({"protocolVersion":version,"serverInfo":info,"capabilities":{"tools":{}}});
        if let Some(map) = init.as_object_mut()
            && let Some(text) = &self.options.instructions
        {
            map.insert("instructions".into(), json!(text));
        }
        init
    }

    async fn dispatch(
        &self,
        method: Method,
        id: &Id,
        (cancel, auth): (Cancel, Option<Arc<McpRequestAuthInfo>>),
    ) -> Outcome {
        let info = json!({"name":self.options.name,"version":self.options.version});
        let result = match method {
            Method::Initialize {
                params: Init { version },
            } => self.initialize(&version, info),
            Method::Discover => json!({"resultType":"complete","supportedVersions":[CURRENT],
                "serverInfo":info,"capabilities":{"tools":{}}}),
            Method::List { params: List { meta } } => {
                let tools: Vec<_> = self
                    .entries
                    .iter()
                    .map(|entry| {
                        let schema = &entry.schema;
                        json!({"name":schema.name,"description":schema.description,"inputSchema":schema.parameters})
                    })
                    .collect();
                complete(json!({"tools":tools}), meta)
            }
            Method::Call {
                params: Call { name, arguments, meta },
            } => {
                let call_id = match id {
                    Id::Text(text) => text.clone(),
                    Id::Number(n) => n.to_string(),
                };
                let context = ToolContext {
                    call_id,
                    turn: 1,
                    step: 1,
                    cancel,
                };
                let era = if meta
                    .as_ref()
                    .and_then(|v| v.get("io.modelcontextprotocol/protocolVersion"))
                    .is_some()
                {
                    Era::Modern
                } else {
                    Era::Legacy
                };
                let reply = self
                    .scoped_call(name, arguments, Invocation { context, auth, era })
                    .await;
                complete(reply.get("result").cloned().unwrap_or_default(), meta)
            }
            Method::Unknown | Method::Listen { .. } => {
                return Outcome::Error {
                    code: -32601,
                    message: "Method not found",
                };
            }
        };
        Outcome::Result(result)
    }

    async fn scoped_call(&self, name: String, args: Value, request: Invocation) -> Value {
        let entry = self.entries.iter().find(|e| e.schema.name == name);
        let operation = if matches!(entry.map(|e| &e.target), Some(Target::Agent(_))) {
            McpOperation::Agent
        } else {
            McpOperation::Tool
        };
        let context = McpServerErrorContext {
            operation,
            export_name: name.clone(),
            request_id: request.context.call_id.clone(),
        };
        let cancel = request.context.cancel.clone();
        let work = self.call(entry, (name, args), request);
        self.guarded(context, cancel, work).await
    }

    async fn call(
        &self,
        entry: Option<&Entry>,
        (name, args): (String, Value),
        request: Invocation,
    ) -> Result<Value, McpError> {
        if let Some(Entry {
            target: Target::Agent(agent),
            ..
        }) = entry
        {
            return self.run_agent(agent.as_ref(), (name, args), request).await;
        }
        Ok(self.call_tool(entry, (name, args), request).await)
    }

    async fn call_tool(&self, entry: Option<&Entry>, (name, args): (String, Value), request: Invocation) -> Value {
        let admission = json!({"name":name,"hasCatalog":entry.is_some(),"argsBytes":args.to_string().len(),
            "maxInputBytes":self.options.max_input_bytes,"maxOutputBytes":self.options.max_output_bytes});
        let limit = match server::admit_tool(&admission) {
            Ok(limit) => limit,
            Err(failure) => return failure,
        };
        let Some(entry) = entry else {
            return server::unknown_tool(&json!(name));
        };
        if request.context.cancel.reason().is_some() {
            return server::failure("ABORTED", "Tool call cancelled");
        }
        let Target::Tool(tool) = &entry.target else {
            return server::unknown_tool(&json!(name));
        };
        let review = ToolReview {
            tool_name: name,
            args,
            context: request.context,
        };
        let output = match self.execute(tool.as_ref(), review).await {
            Ok(value) => value,
            Err(failure) => return failure,
        };
        let text = TextEncoding::Unicode.json_text(&output, true);
        let tool = json!({"content":[{"type":"text","text":text}],"value":output});
        server::finish_tool(
            &json!({"bytes":tool.to_string().len(),"tool":tool}),
            limit,
            TextEncoding::Unicode,
        )
    }
}

fn complete(mut result: Value, meta: Option<Value>) -> Value {
    if let Some(version) = meta.and_then(|value| value.get("io.modelcontextprotocol/protocolVersion").cloned())
        && version == CURRENT
        && let Some(map) = result.as_object_mut()
    {
        map.insert("resultType".into(), json!("complete"));
    }
    result
}
