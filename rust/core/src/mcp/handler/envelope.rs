//! HTTP admission and framing for legacy and modern clients.
use super::{
    CURRENT, McpHandler, McpRequest, McpResponse, Method, Outcome,
    web::{Answer, response},
};
use serde_json::{Value, json};

const PROTOCOL: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const CLIENT: &str = "io.modelcontextprotocol/clientInfo";

/// Response representation for a modern HTTP request. Legacy clients receive SSE.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum ResponseMode {
    /// Use JSON for single replies, SSE for exchanges with notifications.
    #[default]
    Auto,
    /// Force SSE framing.
    Sse,
    /// Force JSON, omitting intermediate notifications.
    Json,
}
impl McpRequest {
    pub(super) fn meta(&self) -> Option<&Value> {
        match &self.method {
            Method::List { params } | Method::Ping { params } => params.meta.as_ref(),
            Method::Listen { params } => params.meta.as_ref(),
            Method::Call { params } => params.meta.as_ref(),
            _ => None,
        }
    }

    pub(super) fn rejection(&self, code: i32, message: &str, data: Value) -> Answer {
        let reply = json!({"jsonrpc":"2.0","error":{"code":code,"message":message,"data":data},"id":self.id});
        response(400, "application/json", reply.to_string())
    }
}
impl McpHandler {
    pub(super) fn negotiate(&self, request: &McpRequest, header: Option<&str>) -> Result<bool, Answer> {
        let meta = request.meta().unwrap_or(&Value::Null);
        let version = meta.get(PROTOCOL);
        if header == Some(CURRENT) && version.is_none() {
            let mut message =
                format!("Invalid params: the MCP-Protocol-Version header names protocol revision {CURRENT}, ");
            message.push_str("but the request is missing the required per-request envelope key(s): _meta");
            self.rejected(format!(
                "Rejected inbound request (modern-header-without-claim): {message}"
            ));
            return Err(request.rejection(-32602, &message, json!({"envelope":{"missing":["_meta"]}})));
        }
        if version.is_none() && !self.options.reject_legacy {
            return Ok(false);
        }
        if version.and_then(Value::as_str) != Some(CURRENT) {
            let message = match version.and_then(Value::as_str) {
                None => "Unsupported protocol version: the request did not name a protocol version".to_owned(),
                Some(other) => format!("Unsupported protocol version: {other}"),
            };
            let legacy = "Rejected 2025-era request on a modern-only endpoint (modern-only-missing-envelope)";
            self.rejected(format!("{legacy}: {message}"));
            return Err(request.rejection(-32022, &message, json!({"supported":[CURRENT]})));
        }
        for key in [CAPABILITIES, CLIENT] {
            if meta.get(key).is_none() {
                let message = format!("Invalid _meta envelope for protocol revision {CURRENT}: {key}: missing");
                self.rejected(format!("Rejected inbound request (envelope-invalid): {message}"));
                let data = json!({"envelope":{"key":key,"problem":"missing"}});
                return Err(request.rejection(-32602, &message, data));
            }
        }
        Ok(true)
    }

    pub(super) fn attach_identity(&self, reply: &mut McpResponse) {
        if let Outcome::Result(Value::Object(fields)) = &mut reply.outcome {
            let info = json!({"name":self.options.name,"version":self.options.version});
            fields.insert("_meta".into(), json!({"io.modelcontextprotocol/serverInfo":info}));
        }
    }
}

impl McpRequest {
    /// Notifications have no request id and never expect a reply.
    pub fn is_notification(&self) -> bool {
        self.id.is_none()
    }
}
impl McpResponse {
    /// Safe category for transport evidence. Successful replies have no code.
    pub fn error_code(&self) -> Option<&'static str> {
        matches!(self.outcome, Outcome::Error { .. }).then_some("MCP_PROTOCOL_ERROR")
    }
}
