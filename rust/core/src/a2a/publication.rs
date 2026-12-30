//! Application executor output. Store assembled artifacts, stream only the incoming fragments.
use super::{
    handler::{AgentMessage, TaskEvent},
    messages::{field, insert},
    peer::A2aError,
    tasks::{Task, TaskPart, TaskState},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// One named artifact or a fragment. The id is stable across updates.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TaskArtifact {
    /// Artifact identity, scoped to this task.
    pub artifact_id: String,
    /// Optional display name, empty by default.
    pub name: String,
    /// Optional description, empty by default.
    pub description: String,
    /// Text or attachment parts in publication order.
    pub parts: Vec<TaskPart>,
    /// Application attributes, empty by default.
    pub metadata: BTreeMap<String, Value>,
    /// Extension identifiers, empty by default.
    pub extensions: Vec<String>,
}
impl TaskArtifact {
    /// Create an artifact without display metadata or extensions.
    pub fn new(id: impl Into<String>, parts: Vec<TaskPart>) -> Self {
        Self {
            artifact_id: id.into(),
            name: String::new(),
            description: String::new(),
            parts,
            metadata: BTreeMap::new(),
            extensions: Vec::new(),
        }
    }
    fn wire(&self) -> Value {
        let mut value = json!({"artifactId":self.artifact_id,"parts":AgentMessage::wire_parts(&self.parts)});
        for (key, text) in [("name", &self.name), ("description", &self.description)] {
            if !text.is_empty() {
                insert(&mut value, key, json!(text));
            }
        }
        if !self.metadata.is_empty() {
            insert(&mut value, "metadata", json!(self.metadata));
        }
        if !self.extensions.is_empty() {
            insert(&mut value, "extensions", json!(self.extensions));
        }
        value
    }
    fn append(&mut self, piece: &Self) {
        self.parts.extend_from_slice(&piece.parts);
        if !piece.name.is_empty() {
            self.name.clone_from(&piece.name);
        }
        if !piece.description.is_empty() {
            self.description.clone_from(&piece.description);
        }
        self.metadata.extend(piece.metadata.clone());
    }
}

/// The incremental output of an application executor, retained with the task.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskOutput {
    /// Complete artifacts in first-publication order.
    pub artifacts: Vec<TaskArtifact>,
    /// Status messages in arrival order.
    pub messages: Vec<AgentMessage>,
    /// Whether the current status carries the last message.
    pub has_message: bool,
}

/// An artifact as delivered to subscribers before assembly.
#[derive(Clone)]
pub struct ArtifactUpdate {
    /// Id of the task that owns the artifact.
    pub task_id: String,
    /// Conversation where the update was published.
    pub context_id: String,
    /// Only the parts of this update.
    pub artifact: TaskArtifact,
    /// Append to the existing artifact instead of replacing it.
    pub append: bool,
    /// Whether this is the final fragment.
    pub last_chunk: bool,
}
impl ArtifactUpdate {
    pub(super) fn wire(&self) -> Value {
        let mut value = json!({"taskId":self.task_id,"contextId":self.context_id,"artifact":self.artifact.wire()});
        if self.append {
            insert(&mut value, "append", json!(true));
        }
        if self.last_chunk {
            insert(&mut value, "lastChunk", json!(true));
        }
        json!({"artifactUpdate":value})
    }
}

/// An executor publication to reduce against the most recently saved task.
pub enum Publication {
    /// Start a task without automatic agent outputs.
    Snapshot,
    /// Update a task status with an optional message.
    Status(TaskState, Option<AgentMessage>),
    /// Add, append to, or replace an artifact.
    Artifact {
        /// Incremental parts.
        artifact: TaskArtifact,
        /// Extend the previous artifact of the same id.
        append: bool,
        /// This artifact is complete.
        last_chunk: bool,
    },
}
impl Task {
    /// Apply one event to this snapshot. Persist the updated task before sending the returned event.
    pub fn apply(&mut self, change: Publication) -> Result<TaskEvent, A2aError> {
        let output = self.output.get_or_insert_with(Default::default);
        match change {
            Publication::Snapshot => Ok(TaskEvent::Snapshot(self.clone())),
            Publication::Status(state, message) => {
                if message.as_ref().is_some_and(|m| m.context_id != self.context_id) {
                    return Err(A2aError("Cannot publish a message to another conversation".into()));
                }
                self.state = state;
                output.has_message = message.is_some();
                output.messages.extend(message);
                Ok(TaskEvent::Status(self.clone()))
            }
            Publication::Artifact {
                artifact,
                append,
                last_chunk,
            } => {
                match output
                    .artifacts
                    .iter_mut()
                    .find(|a| a.artifact_id == artifact.artifact_id)
                {
                    Some(stored) if append => stored.append(&artifact),
                    Some(stored) => stored.clone_from(&artifact),
                    None => output.artifacts.push(artifact.clone()),
                }
                let update = ArtifactUpdate {
                    task_id: self.id.clone(),
                    context_id: self.context_id.clone(),
                    artifact,
                    append,
                    last_chunk,
                };
                Ok(TaskEvent::ArtifactUpdate(update))
            }
        }
    }
}
impl TaskOutput {
    pub(super) fn wire(&self, task: &Task, mut earlier: Vec<Value>) -> Value {
        let mut result = json!({"id":task.id,"contextId":task.context_id});
        let mut status = json!({"state":task.state});
        earlier.extend(self.messages.iter().map(|message| {
            let mut item = field(&message.payload(), "message").clone();
            insert(&mut item, "taskId", json!(task.id));
            item
        }));
        if self.has_message
            && let Some(current) = earlier.last()
        {
            insert(&mut status, "message", current.clone());
        }
        if !self.artifacts.is_empty() {
            insert(
                &mut result,
                "artifacts",
                Value::Array(self.artifacts.iter().map(TaskArtifact::wire).collect()),
            );
        }
        if !earlier.is_empty() {
            insert(&mut result, "history", Value::Array(earlier));
        }
        insert(&mut result, "status", status);
        result
    }
}
