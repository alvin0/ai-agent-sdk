//! Serve application tools over JSON-RPC without owning the transport.
use super::{
    TextEncoding,
    client::{CURRENT, LEGACY, McpError},
    server,
};
use crate::run_engine::agent::{Cancel, Tool, ToolContext, ToolSchema};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Identity and byte budgets for an MCP tool server.
#[non_exhaustive]
pub struct McpServerOptions {
    /// Public server name.
    pub name: String,
    /// Public server version.
    pub version: String,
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
    tool: Box<dyn Tool>,
}

/// A shareable catalog and transport-independent request handler.
pub struct McpHandler {
    options: McpServerOptions,
    entries: Vec<Entry>,
}

impl McpHandler {
    /// Begin with no tools. Each invocation gets an independent cancellation scope.
    pub fn new(options: McpServerOptions) -> Self {
        Self {
            options,
            entries: Vec::new(),
        }
    }

    /// Expose one SDK tool. Capture its schema once and reject conflicting names.
    pub fn tool(mut self, tool: impl Tool + 'static) -> Result<Self, McpError> {
        let schema = tool.schema();
        if self.entries.iter().any(|entry| entry.schema.name == schema.name) {
            return Err(McpError::new(format!("duplicate tool name '{}'", schema.name)));
        }
        self.entries.push(Entry {
            schema,
            tool: Box::new(tool),
        });
        Ok(self)
    }

    /// Dispatch one message. Notifications do not produce responses.
    pub async fn handle(&self, request: McpRequest, cancel: Cancel) -> Option<McpResponse> {
        let id = request.id?;
        let outcome = if request.jsonrpc != "2.0" {
            Outcome::Error {
                code: -32600,
                message: "Invalid Request",
            }
        } else {
            self.dispatch(request.method, &id, cancel).await
        };
        Some(McpResponse {
            jsonrpc: "2.0",
            id,
            outcome,
        })
    }

    async fn dispatch(&self, method: Method, id: &Id, cancel: Cancel) -> Outcome {
        let info = json!({"name":self.options.name,"version":self.options.version});
        let result = match method {
            Method::Initialize {
                params: Init { version },
            } => {
                let version = match version.as_str() {
                    "2025-06-18" | "2025-03-26" | "2024-11-05" => version.as_str(),
                    _ => LEGACY,
                };
                json!({"protocolVersion":version,"serverInfo":info,"capabilities":{"tools":{}}})
            }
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
                let reply = self.call(name, arguments, context).await;
                complete(reply.get("result").cloned().unwrap_or_default(), meta)
            }
            Method::Unknown => {
                return Outcome::Error {
                    code: -32601,
                    message: "Method not found",
                };
            }
        };
        Outcome::Result(result)
    }

    async fn call(&self, name: String, args: Value, ctx: ToolContext) -> Value {
        let entry = self.entries.iter().find(|e| e.schema.name == name);
        let admission = json!({"name":name,"hasCatalog":entry.is_some(),"argsBytes":args.to_string().len(),
            "maxInputBytes":self.options.max_input_bytes,"maxOutputBytes":self.options.max_output_bytes});
        let limit = match server::admit_tool(&admission) {
            Ok(limit) => limit,
            Err(failure) => return failure,
        };
        let Some(entry) = entry else {
            return server::unknown_tool(&json!(name));
        };
        if ctx.cancel.reason().is_some() {
            return server::failure("ABORTED", "Tool call cancelled");
        }
        let Ok(work) = entry.tool.prepare(args, ctx) else {
            return server::failure("INVALID_ARGUMENTS", "Invalid tool arguments");
        };
        let Ok(output) = work.body.await else {
            return server::failure("TOOL_ERROR", "Tool execution failed");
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
