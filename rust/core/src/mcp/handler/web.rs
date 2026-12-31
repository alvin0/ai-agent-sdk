//! HTTP envelopes for a stateless MCP endpoint. I/O and deadlines belong to the host.
use super::{
    CURRENT, McpError, McpHandler, McpRequest, McpRequestAuthInfo, Method,
    frame::{Invalid, SUPPORTED, parse},
};
use crate::{
    io::{HttpRequest, HttpResponse},
    mcp::{request_size_fits, server},
    run_engine::agent::Cancel,
};
use futures_util::stream::{FuturesUnordered, StreamExt};
use serde::Serialize;
use serde_json::Value;
use serde_json::json;

pub(super) type Answer = HttpResponse<Vec<u8>>;

/// A notification published through the transport's event bus.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum McpServerEvent {
    /// The tool catalog has changed.
    ToolsListChanged,
    /// The prompt catalog has changed.
    PromptsListChanged,
    /// The resource catalog has changed.
    ResourcesListChanged,
    /// A subscribed resource has changed.
    ResourceUpdated {
        /// Updated resource identifier.
        uri: String,
    },
}

impl McpServerEvent {
    /// A complete JSON-RPC notification for a connected subscriber.
    pub fn message(&self) -> serde_json::Value {
        let mut message = json!({"jsonrpc":"2.0"});
        let method = match self {
            Self::ToolsListChanged => "notifications/tools/list_changed",
            Self::PromptsListChanged => "notifications/prompts/list_changed",
            Self::ResourcesListChanged => "notifications/resources/list_changed",
            Self::ResourceUpdated { uri } => {
                if let Some(map) = message.as_object_mut() {
                    map.insert("params".into(), json!({"uri":uri}));
                }
                "notifications/resources/updated"
            }
        };
        if let Some(map) = message.as_object_mut() {
            map.insert("method".into(), json!(method));
        }
        message
    }
}

fn header<'a>(request: &'a HttpRequest, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}
pub(super) fn response(status: u16, mime: &str, body: String) -> Answer {
    let headers = if mime.is_empty() {
        Vec::new()
    } else {
        vec![("content-type".into(), mime.into())]
    };
    HttpResponse {
        status,
        headers,
        body: body.into_bytes(),
    }
}
pub(super) fn failed(status: u16, code: i32, message: &str) -> Answer {
    let packet = json!({"jsonrpc":"2.0","id":null,"error":{"code":code,"message":message}});
    response(status, "application/json", packet.to_string())
}
fn too_large(outbound: bool) -> Answer {
    let payload = server::http_failure(&json!({"response":outbound}));
    response(
        if outbound { 500 } else { 413 },
        "application/json",
        payload.to_string(),
    )
}
fn fits(length: usize, limit: u32) -> bool {
    u32::try_from(length).is_ok_and(|bytes| request_size_fits(f64::from(bytes), f64::from(limit)))
}
fn accepts(request: &HttpRequest, kind: &str) -> bool {
    header(request, "accept").is_some_and(|v| {
        v.split(',')
            .any(|mime| mime.trim().to_ascii_lowercase().starts_with(kind))
    })
}
fn admit(request: &HttpRequest, limit: u32) -> Option<Answer> {
    if request.method != "POST" {
        return Some(failed(405, -32000, "Method not allowed."));
    }
    if !accepts(request, "application/json") || !accepts(request, "text/event-stream") {
        return Some(failed(
            406,
            -32000,
            "Not Acceptable: Client must accept both application/json and text/event-stream",
        ));
    }
    if !header(request, "content-type").is_some_and(|v| v.to_ascii_lowercase().starts_with("application/json")) {
        return Some(failed(
            415,
            -32000,
            "Unsupported Media Type: Content-Type must be application/json",
        ));
    }
    if let Some(length) = header(request, "content-length").and_then(|v| v.parse::<f64>().ok())
        && !request_size_fits(length, f64::from(limit))
    {
        return Some(too_large(false));
    }
    None
}

impl McpHandler {
    /// Handle a complete POST. Supply verified identity metadata from the host.
    /// Notifications have no body. A request returns an SSE frame by default.
    pub async fn fetch(
        &self,
        request: HttpRequest,
        auth: Option<McpRequestAuthInfo>,
        cancel: Cancel,
    ) -> Result<Answer, McpError> {
        if let Some(response) = admit(&request, self.options.max_input_bytes) {
            return Ok(response);
        }
        let protocol = header(&request, "mcp-protocol-version");
        let body = request.body.as_deref().unwrap_or_default();
        if !fits(body.len(), self.options.max_input_bytes) {
            return Ok(too_large(false));
        }
        let messages = match self.messages(body, protocol) {
            Ok(messages) => messages,
            Err(response) => return Ok(response),
        };
        let answer = if messages.len() > 1 {
            self.batch(messages, auth, cancel).await?
        } else if let Some(message) = messages.into_iter().next() {
            self.single(message, auth, (cancel, protocol)).await?
        } else {
            response(202, "", String::new())
        };
        if !fits(answer.body.len(), self.options.max_output_bytes) {
            return Ok(too_large(true));
        }
        Ok(answer)
    }

    async fn single(
        &self,
        message: McpRequest,
        auth: Option<McpRequestAuthInfo>,
        (cancel, protocol): (Cancel, Option<&str>),
    ) -> Result<Answer, McpError> {
        let modern = match self.negotiate(&message, protocol) {
            Ok(modern) => modern,
            Err(response) => return Ok(response),
        };
        if modern && let Some(response) = self.listen(&message) {
            return Ok(response);
        }
        let Some(mut reply) = self.handle_with_auth(message, cancel, auth).await else {
            return Ok(response(202, "", String::new()));
        };
        if modern {
            self.attach_identity(&mut reply);
        }
        let json = serde_json::to_string(&reply).map_err(|_| McpError::new("Invalid MCP reply"))?;
        let answer = if modern && self.options.response_mode != super::ResponseMode::Sse {
            response(200, "application/json", json)
        } else {
            response(200, "text/event-stream", format!("event: message\ndata: {json}\n\n"))
        };
        Ok(answer)
    }

    async fn batch(
        &self,
        messages: Vec<McpRequest>,
        auth: Option<McpRequestAuthInfo>,
        cancel: Cancel,
    ) -> Result<Answer, McpError> {
        let jobs = FuturesUnordered::new();
        let mut children = Vec::new();
        for request in messages {
            let child = Cancel::new();
            children.push(child.clone());
            jobs.push(self.handle_with_auth(request, child, auth.clone()));
        }
        let collect = collect_batch(jobs, self.options.max_output_bytes);
        let stop = std::pin::pin!(cancel.cancelled());
        let collect = std::pin::pin!(collect);
        match futures_util::future::select(stop, collect).await {
            futures_util::future::Either::Left((reason, _)) => {
                for child in children {
                    child.cancel(reason);
                }
                Err(McpError::new(reason))
            }
            futures_util::future::Either::Right((answer, _)) => answer,
        }
    }
}

impl McpHandler {
    /// Check both the declared and the observed sizes of an unparsed request stream.
    /// The host applies this before reading and again before dispatching a completed body.
    pub fn reject_body(&self, request: &HttpRequest, received: usize) -> Option<Answer> {
        let max = self.options.max_request_body_size;
        let declared = header(request, "content-length").and_then(|v| v.trim().parse::<f64>().ok());
        if declared.is_none_or(|n| n <= f64::from(max) || n.is_nan()) && fits(received, max) {
            return None;
        }
        let mut response = failed(
            413,
            -32000,
            &format!("Payload Too Large: Request body must not exceed {max} bytes"),
        );
        response.headers.push(("connection".into(), "close".into()));
        Some(response)
    }
}

impl McpHandler {
    fn messages(&self, body: &[u8], protocol: Option<&str>) -> Result<Vec<McpRequest>, Answer> {
        let value = serde_json::from_slice(body).map_err(|_| failed(400, -32700, "Parse error: Invalid JSON"))?;
        let messages = match value {
            Value::Array(rows) if rows.is_empty() => {
                return Err(self.invalid("empty-batch", "empty JSON-RPC batch", Value::Null));
            }
            Value::Array(rows) => self.decode_batch(rows)?,
            one => {
                let id = one.get("id").cloned().unwrap_or_default();
                match parse(one) {
                    Err(Invalid) => {
                        return Err(self.invalid(
                            "invalid-json-rpc-body",
                            "the request body is not a valid JSON-RPC message",
                            id,
                        ));
                    }
                    Ok(Some(request)) if !request.is_notification() => vec![request],
                    _ => Vec::new(),
                }
            }
        };
        if let Some(version) = protocol
            && version != CURRENT
            && !SUPPORTED.contains(&version)
        {
            let supported = SUPPORTED.join(", ");
            let text =
                format!("Bad Request: Unsupported protocol version: {version} (supported versions: {supported})");
            return Err(failed(400, -32000, &text));
        }
        Ok(messages)
    }

    fn decode_batch(&self, rows: Vec<Value>) -> Result<Vec<McpRequest>, Answer> {
        let count = rows.len();
        let mut messages = Vec::new();
        for row in rows {
            match parse(row) {
                Ok(Some(message)) if !message.is_notification() => messages.push(message),
                Err(Invalid) => {
                    return Err(self.invalid(
                        "batch-with-invalid-element",
                        "JSON-RPC batch contains an invalid message",
                        Value::Null,
                    ));
                }
                _ => {}
            }
        }
        if count > 1 && messages.iter().any(|m| matches!(m.method, Method::Initialize { .. })) {
            return Err(failed(
                400,
                -32600,
                "Invalid Request: Only one initialization request is allowed",
            ));
        }
        Ok(messages)
    }

    fn invalid(&self, code: &str, detail: &str, id: Value) -> Answer {
        let message = format!("Bad Request: {detail}");
        self.rejected(format!("Rejected inbound request ({code}): {message}"));
        let body = json!({"jsonrpc":"2.0","error":{"code":-32600,"message":message},"id":id});
        response(400, "application/json", body.to_string())
    }
}

async fn collect_batch(
    mut jobs: FuturesUnordered<impl Future<Output = Option<super::McpResponse>>>,
    limit: u32,
) -> Result<Answer, McpError> {
    let mut output = String::new();
    while let Some(reply) = jobs.next().await {
        let Some(packet) = reply else { continue };
        let body = serde_json::to_string(&packet).map_err(|_| McpError::new("Invalid MCP reply"))?;
        output.push_str(&format!("event: message\ndata: {body}\n\n"));
        if !fits(output.len(), limit) {
            return Ok(too_large(true));
        }
    }
    Ok(response(200, "text/event-stream", output))
}
