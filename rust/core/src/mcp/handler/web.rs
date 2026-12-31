//! HTTP envelopes for a stateless MCP endpoint. I/O and deadlines belong to the host.
use super::{McpError, McpHandler, McpRequestAuthInfo};
use crate::{
    io::{HttpRequest, HttpResponse},
    mcp::{request_size_fits, server},
    run_engine::agent::Cancel,
};
use serde::Serialize;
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
    header(request, "accept").is_some_and(|v| v.split(',').any(|mime| mime.trim().starts_with(kind)))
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
    if !header(request, "content-type").is_some_and(|v| v.starts_with("application/json")) {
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
        let body = request.body.unwrap_or_default();
        if !fits(body.len(), self.options.max_input_bytes) {
            return Ok(too_large(false));
        }
        let message = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(error) if error.is_data() => return Ok(failed(400, -32600, "Invalid Request")),
            Err(_) => return Ok(failed(400, -32700, "Parse error")),
        };
        let modern = match self.negotiate(&message) {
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
        if !fits(answer.body.len(), self.options.max_output_bytes) {
            return Ok(too_large(true));
        }
        Ok(answer)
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
