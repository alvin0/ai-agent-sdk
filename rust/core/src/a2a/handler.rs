//! Unary and streaming JSON-RPC requests for an authenticated A2A server.
use super::{
    fault::Fault,
    list::ListTasksRequest,
    messages::{self, field, items, text},
    peer::{AgentCard, SendMessage},
    tasks::{Role, ServerCallContext, Task, TaskState},
    wire::decode_part,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// One server operation after envelope and card validation.
pub enum Method {
    /// Submit a unary or streaming message.
    Send(SendMessage),
    /// Subscribe to active work.
    Subscribe(String),
    /// Look up a visible snapshot.
    Get(String),
    /// Interrupt running or queued work.
    Cancel(String),
    /// Query this caller's visible tasks.
    List(ListTasksRequest),
    /// Request the authenticated agent card.
    Extended,
}
/// Request with a validated envelope. The response always echoes its id.
pub struct Incoming {
    pub(super) id: Value,
    pub(super) envelope: Value,
    pub(super) method: String,
}
/// Optional settings from the sender.
#[derive(Default, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
#[non_exhaustive]
pub struct MessageConfiguration {
    /// Requested media types in order. Empty means no preference.
    pub accepted_output_modes: Vec<String>,
    /// Maximum history to return. None leaves it untrimmed.
    pub history_length: Option<u32>,
    /// Return a submitted snapshot before execution finishes. Defaults to false.
    pub return_immediately: bool,
}
/// Additional message fields retained by the server for JSON-RPC task lookup.
#[derive(Clone, Serialize, Deserialize)]
pub struct History {
    request: Value,
    reply_id: String,
    pub(super) timestamp: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    earlier: Vec<Value>,
}
impl History {
    pub(super) fn contains(&self, id: &str) -> bool {
        self.earlier
            .iter()
            .chain(std::iter::once(&self.request))
            .any(|m| m.get("messageId").and_then(Value::as_str) == Some(id))
    }
}
pub(super) fn history_length(params: &Value) -> Option<u32> {
    params
        .get("historyLength")?
        .as_i64()
        .map(|n| u32::try_from(n.max(0)).unwrap_or(u32::MAX))
}
impl Incoming {
    /// A transport-supplied tenant takes precedence over request parameters.
    pub fn caller(&self, mut caller: ServerCallContext) -> ServerCallContext {
        if caller.tenant.is_empty() {
            caller.tenant = text(&self.envelope, "tenant").to_owned();
        }
        caller
    }
    /// Retrieve sender settings without mutating the stored history.
    pub fn configuration(&self) -> MessageConfiguration {
        let options = field(&self.envelope, "configuration");
        MessageConfiguration {
            accepted_output_modes: items(options, "acceptedOutputModes")
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            history_length: history_length(options),
            return_immediately: field(options, "returnImmediately") == true,
        }
    }
    /// Streaming is a property of the method.
    pub fn streaming(&self) -> bool {
        matches!(self.method.as_str(), "SendStreamingMessage" | "SubscribeToTask")
    }
    /// Optional task target supplied with a follow-up message.
    pub fn target(&self) -> Option<&str> {
        self.envelope
            .pointer("/message/taskId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    }
    /// Check the method and its arguments before consulting the task store.
    pub fn method(&self, caller: &ServerCallContext, card: &AgentCard) -> Result<Method, Fault> {
        if self.streaming() && !card.streaming() {
            return Err(Fault::unsupported(format!(
                "Method {} requires streaming capability.",
                self.method
            )));
        }
        let id = text(&self.envelope, "id");
        Ok(match self.method.as_str() {
            "SendMessage" | "SendStreamingMessage" => Method::Send(self.send(caller)?),
            "GetTask" => Method::Get(id.into()),
            "CancelTask" => Method::Cancel(id.into()),
            "SubscribeToTask" => Method::Subscribe(id.into()),
            "ListTasks" => Method::List(ListTasksRequest::parse(&self.envelope)?),
            "GetExtendedAgentCard" => Method::Extended,
            "CreateTaskPushNotificationConfig"
            | "GetTaskPushNotificationConfig"
            | "DeleteTaskPushNotificationConfig"
            | "ListTaskPushNotificationConfigs" => return Err(Fault::push()),
            _ => return Err(Fault::method()),
        })
    }
    fn send(&self, caller: &ServerCallContext) -> Result<SendMessage, Fault> {
        let message = field(&self.envelope, "message");
        let id = text(message, "messageId");
        if id.is_empty() {
            let suffix = if self.streaming() { " for streaming" } else { "" };
            return Err(Fault::params(format!("message.messageId is required{suffix}.")));
        }
        let mut input = SendMessage::text(&caller.tenant, &caller.principal, id, "");
        input.parts = items(message, "parts")
            .iter()
            .map(decode_part)
            .collect::<Result<_, _>>()
            .map_err(|_| Fault::params("Invalid A2A message part."))?;
        let context = text(message, "contextId");
        input.context_id = (!context.is_empty()).then(|| context.to_owned());
        Ok(input)
    }
    /// Check completion and context affinity for a subscription or second turn.
    pub fn check_target(&self, task: &Task) -> Result<(), Fault> {
        if !task.active() && !matches!(task.state, TaskState::InputRequired | TaskState::AuthRequired) {
            let op = if self.target().is_some() {
                "modified"
            } else {
                "subscribed to"
            };
            return Err(Fault::unsupported(format!(
                "Task {} is in a terminal state ({}) and cannot be {op}.",
                task.id,
                task.state.number()
            )));
        }
        let context = text(field(&self.envelope, "message"), "contextId");
        if !context.is_empty() && context != task.context_id {
            return Err(Fault::params(format!(
                "contextId mismatch: message contextId '{context}' does not match task '{}' contextId '{}'",
                task.id, task.context_id
            )));
        }
        Ok(())
    }
    /// Format one JSON-RPC stream event as an SSE record.
    pub fn event(&self, name: &str, event: &TaskEvent) -> Vec<u8> {
        let frame = json!({"jsonrpc":"2.0","id":self.id,"result":event.payload(name)});
        format!("data: {frame}\n\n").into_bytes()
    }
    /// Keep previous history and stable reply ids on task lookup.
    pub fn history(&self, reply_id: String, timestamp: String, prior: Option<&Task>) -> History {
        let message = field(&self.envelope, "message");
        let request = json!({"role":Role::User,"messageId":field(message,"messageId"),"parts":field(message,"parts")});
        let earlier = prior.map_or_else(Vec::new, |task| items(&to_wire("", task), "history").to_vec());
        History {
            request,
            reply_id,
            timestamp,
            earlier,
        }
    }
    /// Return a task with the requested history window.
    pub fn reply(&self, name: &str, task: &Task) -> Vec<u8> {
        let send = self.method == "SendMessage";
        let length = if send {
            self.configuration().history_length
        } else {
            history_length(&self.envelope)
        };
        let value = limited(name, task, length);
        self.result(if send { json!({"task":value}) } else { value })
    }
    /// Return a public extended card, or the protocol refusal when no card was installed.
    pub fn extended(&self, card: Option<&AgentCard>) -> Result<Vec<u8>, Fault> {
        let value = card.ok_or_else(|| Fault::unsupported("Agent does not support authenticated extended card."))?;
        Ok(self.result(json!(value)))
    }
}
impl AgentCard {
    /// Whether the card advertises streaming.
    pub fn streaming(&self) -> bool {
        self.fields
            .get("capabilities")
            .is_some_and(|caps| field(caps, "streaming") == true)
    }
    /// Configure an advertised capability, preserving all other card metadata.
    pub fn set_capability(&mut self, name: &str, enabled: bool) {
        let fields = self.fields.entry("capabilities").or_insert_with(|| json!({}));
        messages::insert(fields, name, json!(enabled));
    }
}

pub(super) fn limited(name: &str, task: &Task, length: Option<u32>) -> Value {
    let mut value = to_wire(name, task);
    if let Some(count) = length.and_then(|n| usize::try_from(n).ok())
        && let Some(object) = value.as_object_mut()
    {
        if count == 0 {
            object.remove("history");
        } else if let Some(history) = object.get_mut("history").and_then(Value::as_array_mut) {
            history.drain(..history.len().saturating_sub(count));
        }
    }
    value
}

/// Standalone agent reply or a message attached to a task's status.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentMessage {
    /// Unique response id.
    pub message_id: String,
    /// Conversation to continue.
    pub context_id: String,
    /// Ordered text and attachments.
    pub parts: Vec<super::tasks::TaskPart>,
}
impl AgentMessage {
    fn describe(part: &mut Value, input: &super::tasks::TaskPart) {
        if input.media_type.is_empty()
            && let Some(obj) = part.as_object_mut()
        {
            obj.remove("mediaType");
        }
        if !input.filename.is_empty() {
            messages::insert(part, "filename", json!(input.filename));
        }
    }
    pub(super) fn wire_parts(input: &[super::tasks::TaskPart]) -> Value {
        let mut parts = super::wire::parts(&json!({"parts":input}));
        if let Some(items) = parts.as_array_mut() {
            for (part, input) in items.iter_mut().zip(input) {
                Self::describe(part, input);
            }
        }
        parts
    }
    pub(super) fn payload(&self) -> Value {
        let parts = Self::wire_parts(&self.parts);
        json!({"message":{"messageId":self.message_id,"contextId":self.context_id,"role":Role::Agent,"parts":parts}})
    }
}
/// Response from an application executor. The built-in executor always returns a task.
#[derive(Clone)]
pub enum ServerReply {
    /// A stored task.
    Task(Task),
    /// A direct message.
    Message(AgentMessage),
}
impl Incoming {
    /// Encode a standalone message from an application executor.
    pub fn message(&self, message: &AgentMessage) -> Vec<u8> {
        self.result(message.payload())
    }
}

/// Ordered public events for one execution.
#[derive(Clone)]
pub enum TaskEvent {
    /// Standalone message, both initial and terminal.
    Message(AgentMessage),
    /// Initial state at submission or subscription.
    Snapshot(Task),
    /// One newly available result.
    Artifact(Task),
    /// A fragment of one named artifact, which can arrive before the task ends.
    ArtifactUpdate(super::publication::ArtifactUpdate),
    /// State transition including the terminal status.
    Status(Task),
}
impl TaskEvent {
    pub(super) fn payload(&self, name: &str) -> Value {
        match self {
            TaskEvent::ArtifactUpdate(update) => update.wire(),
            TaskEvent::Message(message) => message.payload(),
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
    let mut history = task.history.as_ref().map(|h| h.earlier.clone()).unwrap_or_default();
    if let Some(output) = &task.output {
        if let Some(data) = &task.history {
            let mut request = data.request.clone();
            messages::insert(&mut request, "contextId", json!(task.context_id));
            history.push(request);
        }
        return output.wire(task, history);
    }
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
