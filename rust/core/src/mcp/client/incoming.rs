//! Match incoming messages to the single outstanding RPC on either transport.
use super::{Client, McpError, McpToolResult, Rpc, Transport};
use futures_util::future::{Either, select};
use serde_json::{Value, json};
use std::pin::pin;

/// How the receiving transport should handle an incoming JSON-RPC message.
pub enum Incoming {
    /// The requested reply, including remote errors.
    Matched(Value),
    /// Write a response to a request from the server, then keep reading.
    Answer(Rpc),
    /// A notification or a response for a different call.
    Ignore,
}

impl Rpc {
    /// Match the id and distinguish requests from responses, even if ids coincide.
    pub fn incoming(&self, message: Value) -> Incoming {
        let Some(id) = message.get("id") else {
            return Incoming::Ignore;
        };
        if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Incoming::Ignore;
        }
        if let Some(method) = message.get("method").and_then(Value::as_str) {
            let response = match method {
                "ping" => json!({"jsonrpc":"2.0","id":id,"result":{}}),
                _ => json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}}),
            };
            return Incoming::Answer(Self {
                message: response,
                version: self.version.clone(),
            });
        }
        if self.message.get("id") == Some(id) {
            return Incoming::Matched(message);
        }
        Incoming::Ignore
    }
}

impl<T: Transport> Client<T> {
    /// Call a tool until the supplied signal is cancelled.
    /// A pre-cancelled call consumes no id. In flight, notify the peer best-effort.
    pub async fn call_cancellable(
        &mut self,
        name: &str,
        arguments: Value,
        cancel: &crate::run_engine::agent::Cancel,
    ) -> Result<McpToolResult, McpError> {
        let id = self.sequence;
        let reason = {
            let signal = pin!(cancel.cancelled());
            let call = pin!(self.call(name, arguments));
            match select(signal, call).await {
                Either::Left((reason, _)) => reason.to_owned(),
                Either::Right((result, _)) => return result,
            }
        };
        if self.sequence != id {
            let message = json!({"jsonrpc":"2.0","method":"notifications/cancelled",
                "params":{"requestId":id,"reason":reason}});
            self.transport
                .cancel(Rpc {
                    message,
                    version: self.version.clone(),
                })
                .await;
        }
        Err(McpError::new(reason))
    }
}
