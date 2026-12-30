//! Unary and streaming JSON-RPC requests for an authenticated A2A server.
use super::{
    messages::{self, field, items, text},
    peer::{A2aError, SendMessage},
    tasks::{Role, ServerCallContext, Task, TaskState},
    wire::decode_part,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Operation for the transport to dispatch after authenticating the caller.
pub enum Method {
    /// Run a text message.
    Send(SendMessage),
    /// Start execution and stream a task followed by updates.
    Stream(SendMessage),
    /// Subscribe to visible active work.
    Subscribe(String),
    /// Look up a visible snapshot.
    Get(String),
    /// Interrupt running or queued work.
    Cancel(String),
    /// Reject the input without accessing storage.
    Refuse,
}

/// Parsed request. The reply always echoes the input id.
pub struct Incoming {
    id: Value,
    envelope: Value,
    method: String,
}

/// Additional message fields retained by the server for JSON-RPC task lookup.
#[derive(Clone, Serialize, Deserialize)]
pub struct History {
    request: Value,
    reply_id: String,
    timestamp: String,
}

impl Incoming {
    /// Decode one JSON object with a string or numeric request id.
    pub fn parse(body: &[u8], limit: u32) -> Result<Self, A2aError> {
        super::server::check("input", body.len(), limit)?;
        let packet: Value = serde_json::from_slice(body)?;
        let id = field(&packet, "id");
        if text(&packet, "jsonrpc") != "2.0" || !(id.is_string() || id.is_number()) {
            return Err(A2aError("Invalid JSON-RPC request".into()));
        }
        Ok(Self {
            id: id.clone(),
            envelope: field(&packet, "params").clone(),
            method: text(&packet, "method").into(),
        })
    }

    /// Resolve a unary request using the identity authenticated by its host.
    pub fn method(&self, caller: &ServerCallContext) -> Result<Method, A2aError> {
        caller.validate()?;
        let id = text(&self.envelope, "id");
        Ok(match self.method.as_str() {
            "GetTask" if !id.is_empty() => Method::Get(id.into()),
            "CancelTask" if !id.is_empty() => Method::Cancel(id.into()),
            "SendMessage" => Method::Send(self.send(caller)?),
            "SendStreamingMessage" => Method::Stream(self.send(caller)?),
            "SubscribeToTask" if !id.is_empty() => Method::Subscribe(id.into()),
            _ => Method::Refuse,
        })
    }

    fn send(&self, caller: &ServerCallContext) -> Result<SendMessage, A2aError> {
        let message = field(&self.envelope, "message");
        let role = text(message, "role");
        let id = text(message, "messageId");
        let parts = items(message, "parts");
        if role != "ROLE_USER" || id.is_empty() || parts.is_empty() {
            return Err(A2aError("Invalid A2A message".into()));
        }
        let mut message_input = SendMessage::text(&caller.tenant, &caller.principal, id, "");
        message_input.parts = parts.iter().map(decode_part).collect::<Result<_, _>>()?;
        let context = text(message, "contextId");
        message_input.context_id = (!context.is_empty()).then(|| context.to_owned());
        Ok(message_input)
    }

    /// Format one JSON-RPC stream event as an SSE record.
    pub fn event(&self, name: &str, event: &TaskEvent) -> Result<Vec<u8>, A2aError> {
        let result = event.payload(name);
        let frame = json!({"jsonrpc":"2.0","id":self.id,"result":result});
        Ok(format!("data: {frame}\n\n").into_bytes())
    }
    /// Preserve submitted message parts and stable reply ids across GetTask calls.
    pub fn history(&self, reply_id: String, timestamp: String) -> History {
        let message = field(&self.envelope, "message");
        let request = json!({"role":Role::User,"messageId":field(message,"messageId"),"parts":field(message,"parts")});
        History {
            request,
            reply_id,
            timestamp,
        }
    }

    /// Encode the reply or the protocol's not-found and unknown-method errors.
    pub fn reply(&self, name: &str, task: Option<&Task>) -> Result<Vec<u8>, A2aError> {
        let mut packet = json!({"jsonrpc":"2.0","id":self.id});
        if let Some(task) = task {
            let value = to_wire(name, task);
            let result = if self.method == "SendMessage" {
                json!({"task":value})
            } else {
                value
            };
            messages::insert(&mut packet, "result", result);
        } else {
            let error = if matches!(self.method.as_str(), "GetTask" | "CancelTask") {
                let id = text(&self.envelope, "id");
                json!({"code":-32001,"message":format!("Task not found: {id}"),
                 "data":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo",
                 "reason":"TASK_NOT_FOUND","domain":"a2a-protocol.org"}]})
            } else {
                json!({"code":-32601,"message":"Invalid method."})
            };
            messages::insert(&mut packet, "error", error);
        }
        Ok(serde_json::to_vec(&packet)?)
    }
}

/// Ordered public events for one execution.
#[derive(Clone)]
pub enum TaskEvent {
    /// Initial state at submission or subscription.
    Snapshot(Task),
    /// One newly available result.
    Artifact(Task),
    /// State transition including the terminal status.
    Status(Task),
}
impl TaskEvent {
    pub(super) fn payload(&self, name: &str) -> Value {
        match self {
            TaskEvent::Snapshot(task) => json!({"task":to_wire(name,task)}),
            TaskEvent::Status(task) => json!({"statusUpdate":{"taskId":task.id,"contextId":task.context_id,
                "status":field(&to_wire(name,task),"status")}}),
            TaskEvent::Artifact(task) => json!({"artifactUpdate":{"taskId":task.id,"contextId":task.context_id,
                "artifact":to_wire(name,task).pointer("/artifacts/0"),"lastChunk":true}}),
        }
    }

    /// Project a saved task into its ordered stream updates.
    pub fn published(task: &Task) -> Vec<Self> {
        match task.state {
            TaskState::Submitted => vec![Self::Snapshot(task.clone())],
            TaskState::Completed => vec![Self::Artifact(task.clone()), Self::Status(task.clone())],
            _ => vec![Self::Status(task.clone())],
        }
    }
}
fn to_wire(name: &str, task: &Task) -> Value {
    let mut status = json!({"state":task.state});
    let mut history = Vec::new();
    let mut result = json!({"id":task.id,"contextId":task.context_id});
    if let Some(data) = &task.history {
        let mut input = data.request.clone();
        messages::insert(&mut input, "taskId", json!(task.id));
        messages::insert(&mut input, "contextId", json!(task.context_id));
        messages::insert(&mut status, "timestamp", json!(data.timestamp));
        history.push(input);
    }
    if task.state == TaskState::Completed || task.failure.is_some() {
        let context = json!({"taskId":task.id,"contextId":task.context_id});
        let reply = task.history.as_ref().map_or(&task.id, |h| &h.reply_id);
        let text = task
            .failure
            .clone()
            .unwrap_or_else(|| messages::parts_text(&json!({"parts":task.parts})));
        let agent = messages::agent_message(&context, &json!(reply), &json!(text));
        let mut message = super::wire::outgoing(&agent);
        messages::insert(&mut message, "taskId", json!(task.id));
        messages::insert(&mut message, "role", json!(Role::Agent));
        messages::insert(&mut status, "message", message.clone());
        history.push(message);
        if task.state == TaskState::Completed {
            let final_event = messages::artifact(&context, name, &json!(task.id), &json!(text));
            let mut artifact = field(&final_event, "artifact").clone();
            if let Some(fields) = artifact.as_object_mut() {
                fields.remove("extensions");
            }
            let parts = super::wire::parts(&artifact);
            messages::insert(&mut artifact, "parts", parts);
            messages::insert(&mut result, "artifacts", json!([artifact]));
        }
    }
    if !history.is_empty() {
        messages::insert(&mut result, "history", json!(history));
    }
    messages::insert(&mut result, "status", status);
    result
}
