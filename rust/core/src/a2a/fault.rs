//! JSON-RPC envelopes. Store, executor and host failure text stays local.
use super::{
    handler::Incoming,
    messages::{field, insert, text},
    peer::A2aError,
};
use serde_json::{Value, json};

/// Error returned to an A2A peer. Transport adapters encode it with the request id.
pub struct Fault {
    code: i32,
    reason: Option<&'static str>,
    message: String,
}
impl Fault {
    /// Normal end of execution with no message and no published task.
    pub fn empty_execution() -> Self {
        Self {
            code: -32603,
            reason: Some("INTERNAL_ERROR"),
            message: "Agent execution finished without a result, and no task context found.".into(),
        }
    }
    pub(super) fn params(message: impl Into<String>) -> Self {
        Self {
            code: -32602,
            reason: Some("INVALID_PARAMS"),
            message: message.into(),
        }
    }
    /// A method unavailable on this transport or card.
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self {
            code: -32004,
            reason: Some("UNSUPPORTED_OPERATION"),
            message: message.into(),
        }
    }
    /// A task that is absent or hidden from its caller.
    pub fn missing(id: &str) -> Self {
        Self {
            code: -32001,
            reason: Some("TASK_NOT_FOUND"),
            message: format!("Task not found: {id}"),
        }
    }
    /// A terminal task that can no longer be canceled.
    pub fn finished(id: &str) -> Self {
        Self {
            code: -32002,
            reason: Some("TASK_NOT_CANCELABLE"),
            message: format!("Task not cancelable: {id}"),
        }
    }
    pub(super) fn push() -> Self {
        Self {
            code: -32003,
            reason: Some("PUSH_NOTIFICATION_NOT_SUPPORTED"),
            message: "Push Notification is not supported".into(),
        }
    }
    pub(super) fn method() -> Self {
        Self {
            code: -32601,
            reason: None,
            message: "Invalid method.".into(),
        }
    }
    fn packet(self, id: &Value) -> Vec<u8> {
        let mut error = json!({"code":self.code,"message":self.message});
        if let Some(reason) = self.reason {
            insert(
                &mut error,
                "data",
                json!([{"@type":"type.googleapis.com/google.rpc.ErrorInfo",
                "reason":reason,"domain":"a2a-protocol.org"}]),
            );
        }
        json!({"jsonrpc":"2.0","id":id,"error":error}).to_string().into_bytes()
    }
}

impl From<A2aError> for Fault {
    fn from(_: A2aError) -> Self {
        Self {
            code: -32603,
            reason: None,
            message: "Internal error.".into(),
        }
    }
}

impl Incoming {
    /// Parse an HTTP payload or return its ready-to-send error envelope.
    pub fn parse(body: &[u8], limit: u32) -> Result<Self, Vec<u8>> {
        super::server::check("input", body.len(), limit).map_err(|e| Fault::params(e.0).packet(&Value::Null))?;
        let value: Value =
            serde_json::from_slice(body).map_err(|error| Fault::params(error.to_string()).packet(&Value::Null))?;
        let id = field(&value, "id");
        let method = text(&value, "method");
        let params = field(&value, "params");
        let invalid = |message| Fault::params(message).packet(id);
        if !value.is_object() && !value.is_array() {
            return Err(invalid("Invalid request body type."));
        }
        if text(&value, "jsonrpc") != "2.0" || method.is_empty() || !valid_id(id) {
            return Err(invalid("Invalid JSON-RPC Request."));
        }
        if method != "GetExtendedAgentCard" && !params.as_object().is_some_and(|obj| !obj.contains_key("")) {
            return Err(invalid("Invalid method parameters."));
        }
        Ok(Self {
            id: id.clone(),
            method: method.into(),
            envelope: params.clone(),
        })
    }
    /// Encode a refusal without echoing any untrusted error details.
    pub fn error(&self, fault: Fault) -> Vec<u8> {
        fault.packet(&self.id)
    }
    pub(super) fn result(&self, result: Value) -> Vec<u8> {
        json!({"jsonrpc":"2.0","id":self.id,"result":result})
            .to_string()
            .into_bytes()
    }
}

fn valid_id(id: &Value) -> bool {
    id.is_null() || id.is_string() || id.as_f64().is_some_and(|n| n.fract() == 0.0)
}

/// Live delivery failures. A failed store never discloses application details.
pub enum DeliveryFault {
    /// A required write did not finish.
    Store,
    /// A subscriber exceeded the configured number of buffered events.
    Lagged(u16),
}
impl From<DeliveryFault> for A2aError {
    fn from(value: DeliveryFault) -> Self {
        match value {
            DeliveryFault::Store => Self("A2A task store failed".into()),
            DeliveryFault::Lagged(limit) => Self(format!(
                "A2A subscriber exceeded the buffered event limit (max_buffered_events = {limit})"
            )),
        }
    }
}
impl From<DeliveryFault> for Fault {
    fn from(value: DeliveryFault) -> Self {
        let report = matches!(value, DeliveryFault::Lagged(_));
        let error = A2aError::from(value);
        if report {
            Self {
                code: -32603,
                reason: Some("INTERNAL_ERROR"),
                message: error.0,
            }
        } else {
            error.into()
        }
    }
}
