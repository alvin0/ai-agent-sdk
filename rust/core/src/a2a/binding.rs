//! Select a compatible card interface and encode each binding at the RPC boundary.
use super::{
    messages::{field, insert, items, text},
    peer::{A2aError, AgentCard},
    rpc, wire,
};
use serde_json::{Value, json};

/// Request and stream representation selected from the peer's advertised interfaces.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Binding {
    /// JSON-RPC with protocol version 1.0.
    #[default]
    Rpc,
    /// HTTP+JSON with protocol version 1.0.
    Rest,
    /// Compatibility with JSON-RPC 0.3. Disabled by default.
    Legacy,
}

impl Binding {
    /// Choose a supported endpoint before sending credentials.
    pub fn select(card: &AgentCard, legacy: bool) -> Result<(Self, &str), A2aError> {
        for item in &card.supported_interfaces {
            let binding = match (item.protocol_binding.as_str(), item.protocol_version.as_str()) {
                ("JSONRPC", "1.0") => Self::Rpc,
                ("HTTP+JSON", "1.0") => Self::Rest,
                ("JSONRPC", "0.3") if legacy => Self::Legacy,
                _ => continue,
            };
            return Ok((binding, &item.url));
        }
        Err(A2aError("No A2A JSONRPC 1.0 interface".into()))
    }

    /// Apply the negotiated path suffix, if any.
    pub fn endpoint(self, url: &str, stream: bool) -> String {
        if self != Self::Rest {
            return url.into();
        }
        let path = if stream { "message:stream" } else { "message:send" };
        format!("{}/{path}", url.trim_end_matches('/'))
    }
    /// Value of the A2A-Version request header.
    pub const fn version(self) -> &'static str {
        if matches!(self, Self::Legacy) { "0.3" } else { "1.0" }
    }
    /// Accepted response content type for this method.
    pub const fn accept(self, stream: bool) -> &'static str {
        if stream {
            "text/event-stream"
        } else if matches!(self, Self::Rest) {
            "application/a2a+json, application/json"
        } else {
            "application/json"
        }
    }
    pub(super) fn encode(self, frame: &Value, id: u64, stream: bool) -> Value {
        let params = wire::request(frame);
        let (method, params) = match self {
            Self::Rest => return params,
            Self::Rpc => (if stream { "SendStreamingMessage" } else { "SendMessage" }, params),
            Self::Legacy => (if stream { "message/stream" } else { "message/send" }, legacy(params)),
        };
        rpc::request(method, &params, &json!(id))
    }
    pub(super) fn receive(self, packet: Value, id: u64, event: Option<&str>) -> Value {
        if self == Self::Rest {
            return json!({"result":packet});
        }
        let method = if self == Self::Legacy {
            "message/send"
        } else {
            "SendMessage"
        };
        let mut result = rpc::response(&packet, &json!(id), method, event);
        if self == Self::Legacy
            && let Some(value) = result.get_mut("result")
        {
            let mut update = value.take();
            let variant = match text(&update, "kind") {
                "message" => {
                    insert(&mut update, "role", json!(super::tasks::Role::Agent));
                    "message"
                }
                "artifact-update" => "artifactUpdate",
                "status-update" => "statusUpdate",
                _ => "task",
            };
            if let Some(state) = update.pointer_mut("/status/state") {
                let label = state
                    .as_str()
                    .unwrap_or_default()
                    .replace('-', "_")
                    .to_ascii_uppercase();
                *state = json!(format!("TASK_STATE_{label}"));
            }
            *value = json!({(variant):update});
        }
        result
    }
}

fn legacy(mut params: Value) -> Value {
    if let Some(message) = params.get_mut("message") {
        insert(message, "kind", json!("message"));
        insert(message, "role", json!("user"));
        let parts = items(message, "parts")
            .iter()
            .map(|part| {
                if let Some(text) = part.get("text") {
                    return json!({"kind":"text","text":text});
                }
                if let Some(data) = part.get("data") {
                    return json!({"kind":"data","data":data});
                }
                let mut file = json!({"mimeType":field(part,"mediaType")});
                if let Some(url) = part.get("url") {
                    insert(&mut file, "uri", url.clone());
                }
                if let Some(bytes) = part.get("raw") {
                    insert(&mut file, "bytes", bytes.clone());
                }
                json!({"kind":"file","file":file})
            })
            .collect::<Vec<_>>();
        insert(message, "parts", json!(parts));
    }
    if let Some(config) = params.get_mut("configuration") {
        insert(config, "blocking", json!(true));
    }
    params
}
