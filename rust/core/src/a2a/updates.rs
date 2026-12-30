//! Decode JSON-RPC events before notifying the listener and reducing the final reply.
use super::{
    Sse, Stream,
    messages::{self, field, insert, text},
    peer::{A2aError, LinkOptions, Outbound},
    rpc,
    tasks::{TaskPart, TaskState},
    wire,
};
use serde::Serialize;
use serde_json::{Value, json};

/// One type of streaming response.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UpdateKind {
    /// Task snapshot.
    Task,
    /// Standalone response.
    Message,
    /// Increment of an artifact.
    Artifact,
    /// Task status change.
    Status,
}

/// An immutable event. Serialization preserves optional protocol fields.
#[derive(Clone, Serialize)]
#[serde(transparent)]
pub struct StreamResponse {
    event: Value,
    #[serde(skip)]
    kind: UpdateKind,
}

impl StreamResponse {
    /// Which response was received.
    pub const fn kind(&self) -> UpdateKind {
        self.kind
    }
    fn value(&self) -> &Value {
        field(field(&self.event, "payload"), "value")
    }
    /// Task identifier. May be absent on a standalone message.
    pub fn task_id(&self) -> Option<&str> {
        self.value()
            .get(if self.kind == UpdateKind::Task { "id" } else { "taskId" })
            .and_then(Value::as_str)
    }
    /// Conversation the event belongs to.
    pub fn context_id(&self) -> &str {
        text(self.value(), "contextId")
    }
    /// Status of this snapshot or status update.
    pub fn state(&self) -> Option<TaskState> {
        self.value()
            .pointer("/status/state")
            .and_then(Value::as_i64)
            .and_then(TaskState::from_number)
    }
    /// Artifact id for an artifact update.
    pub fn artifact_id(&self) -> Option<&str> {
        self.value().pointer("/artifact/artifactId").and_then(Value::as_str)
    }
    /// Whether this update appends to the previous artifact.
    pub fn append(&self) -> bool {
        field(self.value(), "append") == true
    }
    /// Whether this is the last increment of the artifact.
    pub fn last_chunk(&self) -> bool {
        field(self.value(), "lastChunk") == true
    }
    /// Text and attachments from a message, artifact update or status message.
    pub fn parts(&self) -> Result<Vec<TaskPart>, A2aError> {
        let value = self.value();
        let content = value
            .get("artifact")
            .or_else(|| value.pointer("/status/message"))
            .unwrap_or(value);
        Ok(serde_json::from_value(json!(messages::items(content, "parts")))?)
    }
}

/// Bounded SSE and ordered task reduction for one request.
pub struct Updates {
    id: u64,
    binding: super::binding::Binding,
    events: u32,
    bytes: u32,
    decoder: crate::http::Decoder,
    sse: Sse,
    stream: Stream,
}
impl Updates {
    /// Start an empty reducer correlated to a single outbound RPC id.
    pub fn new(call: &Outbound, options: &LinkOptions) -> Self {
        let events = options.max_stream_events;
        let bytes = options.max_stream_bytes;
        Self {
            id: call.id,
            binding: options.binding,
            events,
            bytes,
            decoder: Default::default(),
            sse: Default::default(),
            stream: Stream::new(f64::from(events), f64::from(bytes)),
        }
    }
    /// Feed a network read. None signals EOF. Deliver only admitted events.
    pub fn push(&mut self, chunk: Option<&[u8]>, mut observe: impl FnMut(&StreamResponse)) -> Result<(), A2aError> {
        self.try_push(chunk, |event| {
            observe(event);
            Ok(())
        })
    }

    /// Deliver events until the first failure or interruption, including between frames in one read.
    /// Discard the reducer after any error.
    pub fn try_push<E: From<A2aError>>(
        &mut self,
        chunk: Option<&[u8]>,
        mut observe: impl FnMut(&StreamResponse) -> Result<(), E>,
    ) -> Result<(), E> {
        let eof = chunk.is_none();
        let mut piece = self.decoder.decode(chunk.unwrap_or_default());
        if eof && self.decoder.has_tail() {
            piece.to_mut().push(char::REPLACEMENT_CHARACTER);
        }
        let (frames, failure) = self.sse.push_batch(&piece, eof);
        for frame in frames {
            let event = decode(self.id, self.binding, &frame)?;
            self.accept(event, &mut observe)?;
        }
        if let Some(error) = failure {
            return Err(A2aError(error).into());
        }
        Ok(())
    }
    /// Apply stream limits before observing and reducing a decoded event.
    pub fn accept<E: From<A2aError>>(
        &mut self,
        event: StreamResponse,
        observe: impl FnOnce(&StreamResponse) -> Result<(), E>,
    ) -> Result<(), E> {
        let size = u32::try_from(serde_json::to_vec(&event).map_err(A2aError::from)?.len()).unwrap_or(u32::MAX);
        if let Some(breach) = self.stream.admit(f64::from(size)) {
            return Err(A2aError(breach.message(self.events, self.bytes)).into());
        }
        observe(&event)?;
        self.stream.reduce(&event.event);
        Ok(())
    }

    pub(super) fn projection(&self) -> Result<Value, A2aError> {
        self.stream.finish().map_err(|error| A2aError(error.into()))
    }
}
fn decode(id: u64, binding: super::binding::Binding, frame: &str) -> Result<StreamResponse, A2aError> {
    let packet = match binding {
        super::binding::Binding::Rpc => rpc::decode(frame, &json!(id), "SendStreamingMessage", true),
        _ => binding.receive(serde_json::from_str(frame)?, id, Some(frame)),
    };
    if let Some(detail) = packet.get("message").and_then(Value::as_str) {
        return Err(A2aError(detail.into()));
    }
    project(field(&packet, "result"))
}
pub(super) fn project(result: &Value) -> Result<StreamResponse, A2aError> {
    let (name, kind) = [
        ("task", UpdateKind::Task),
        ("message", UpdateKind::Message),
        ("statusUpdate", UpdateKind::Status),
        ("artifactUpdate", UpdateKind::Artifact),
    ]
    .into_iter()
    .find(|(name, _)| result.get(name).is_some_and(Value::is_object))
    .ok_or_else(|| A2aError("Invalid A2A streaming response".into()))?;
    let mut value = field(result, name).clone();
    match kind {
        UpdateKind::Message => value = wire::decode(value),
        UpdateKind::Task => wire::normalize_task(&mut value)?,
        UpdateKind::Status => wire::status(&mut value)?,
        UpdateKind::Artifact => {
            let mut artifact = wire::decode(field(&value, "artifact").clone());
            for key in ["name", "description"] {
                default(&mut artifact, key, json!(""));
            }
            default(&mut artifact, "extensions", json!([]));
            insert(&mut value, "artifact", artifact);
            for key in ["append", "lastChunk"] {
                default(&mut value, key, json!(false));
            }
        }
    }
    Ok(StreamResponse {
        kind,
        event: json!({"payload":{"$case":name,"value":value}}),
    })
}

pub(super) fn default(value: &mut Value, key: &str, fallback: Value) {
    if value.get(key).is_none() {
        insert(value, key, fallback);
    }
}
