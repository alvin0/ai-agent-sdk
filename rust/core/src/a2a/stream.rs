use serde_json::{Value, json};
use std::borrow::Cow;

use super::{
    A2AStream, ARTIFACT_TEXT, ARTIFACT_UPDATE, COMPLETED, ID_EMPTY, MESSAGE, MESSAGE_ONLY, MESSAGE_TASK, MISSING, NULL,
    STATUS_TEXT, STATUS_UPDATE, SUCCEEDED, TASK, TASK_ONLY, UNDEFINED,
    messages::{self, field, insert, insert_state, parts_text, text},
};

// Task snapshots replace each other. Keep the latest wire value and
// materialize its history and artifacts only for a task-only result.
#[derive(serde::Deserialize)]
struct TaskEvent<'a> {
    #[serde(borrow)]
    payload: TaskPayload<'a>,
}
#[derive(serde::Deserialize)]
struct TaskPayload<'a> {
    #[serde(rename = "$case")]
    kind: &'a str,
    value: &'a serde_json::value::RawValue,
}
#[derive(serde::Deserialize)]
struct TaskHead<'a> {
    id: &'a str,
    #[serde(rename = "contextId")]
    context_id: &'a str,
    status: TaskStatus,
}
#[derive(serde::Deserialize)]
struct TaskStatus {
    state: u64,
}

// Ordinary text responses need only a projection of the peer message. Keep
// the general path for escaped strings, omitted fields and exotic shapes.
#[cfg(feature = "js-glue")]
mod capture;

enum Task {
    Parsed(Value),
    Encoded(String),
    #[cfg(feature = "js-glue")]
    Host,
}

pub struct Stream {
    policy: A2AStream,
    task: Option<Task>,
    message: Option<Value>,
    state: Option<Value>,
    task_id: String,
    context_id: String,
    artifact_text: String,
    status_text: String,
}

impl Stream {
    #[must_use]
    pub fn new(max_events: f64, max_bytes: f64) -> Self {
        Self {
            policy: A2AStream::new(max_events, max_bytes),
            task: None,
            message: None,
            state: None,
            task_id: String::new(),
            context_id: String::new(),
            artifact_text: String::new(),
            status_text: String::new(),
        }
    }

    pub(crate) fn admit(&mut self, size: f64) -> Option<super::Breach> {
        self.policy.admit(size)
    }
    pub fn event(&mut self, size: f64) -> u32 {
        self.policy.event(size)
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn capture(&mut self, snapshot: &str) -> serde_json::Result<()> {
        let encoded = crate::js_json_utf16::encode(snapshot);
        if encoded.starts_with('[') {
            if let Ok((id, context, state, present)) = serde_json::from_str::<(&str, &str, u64, bool)>(&encoded) {
                id.clone_into(&mut self.task_id);
                context.clone_into(&mut self.context_id);
                self.state = present.then(|| Value::from(state));
            } else {
                let (id, context, state, present): (Value, Value, Value, bool) = serde_json::from_str(&encoded)?;
                id.as_str().unwrap_or_default().clone_into(&mut self.task_id);
                context.as_str().unwrap_or_default().clone_into(&mut self.context_id);
                self.state = present.then_some(state);
            }
            self.observe_status(TASK, String::new());
            self.task = Some(Task::Host);
        } else if let Some(message) = capture::message(&encoded) {
            text(&message, "contextId").clone_into(&mut self.context_id);
            text(&message, "taskId").clone_into(&mut self.task_id);
            self.message = Some(message);
            self.policy.observe(MESSAGE, UNDEFINED, false);
        } else {
            let mut event: Value = serde_json::from_str(&encoded)?;
            if let Some(payload) = event.get_mut("payload") {
                let value = payload.get_mut("value").map(Value::take).unwrap_or_default();
                self.reduce_payload(text(payload, "$case"), Cow::Owned(value));
            }
        }
        Ok(())
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn needs_task(&self) -> bool {
        matches!(self.task, Some(Task::Host)) && self.projection() & 7 == TASK_ONLY
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn attach(&mut self, task: &str) {
        self.task = Some(Task::Encoded(crate::js_json_utf16::encode(task).into_owned()));
    }

    pub fn reduce_json(&mut self, event: &str) -> serde_json::Result<()> {
        let encoded = crate::js_json_utf16::encode(event);
        if let Ok(TaskEvent { payload }) = serde_json::from_str::<TaskEvent>(&encoded)
            && payload.kind == "task"
            && let Ok(head) = serde_json::from_str::<TaskHead>(payload.value.get())
        {
            head.id.clone_into(&mut self.task_id);
            head.context_id.clone_into(&mut self.context_id);
            self.state = Some(Value::from(head.status.state));
            self.policy.observe(
                TASK,
                if head.status.state == messages::COMPLETED {
                    COMPLETED
                } else {
                    3
                },
                false,
            );
            if let Some(Task::Encoded(raw)) = &mut self.task {
                payload.value.get().clone_into(raw);
            } else {
                self.task = Some(Task::Encoded(payload.value.get().to_owned()));
            }
            return Ok(());
        }
        let mut event: Value = serde_json::from_str(&encoded)?;
        if let Some(payload) = event.get_mut("payload") {
            let value = payload.get_mut("value").map(Value::take).unwrap_or_default();
            self.reduce_payload(text(payload, "$case"), Cow::Owned(value));
        }
        Ok(())
    }

    pub fn reduce(&mut self, event: &Value) {
        let payload = field(event, "payload");
        self.reduce_payload(text(payload, "$case"), Cow::Borrowed(field(payload, "value")));
    }

    fn reduce_payload(&mut self, kind: &str, value: Cow<'_, Value>) {
        if !matches!(kind, "task" | "message" | "statusUpdate" | "artifactUpdate") {
            return;
        }
        self.task_id = text(&value, if kind == "task" { "id" } else { "taskId" }).into();
        self.context_id = text(&value, "contextId").into();
        match kind {
            "task" => {
                self.update_status(&value, TASK);
                self.task = Some(Task::Parsed(value.into_owned()));
            }
            "message" => {
                self.message = Some(messages::message_result(&value));
                self.policy.observe(MESSAGE, UNDEFINED, false);
            }
            "statusUpdate" => self.update_status(&value, STATUS_UPDATE),
            "artifactUpdate" => {
                let text = parts_text(field(&value, "artifact"));
                self.artifact_text.push_str(&text);
                self.policy.observe(ARTIFACT_UPDATE, UNDEFINED, !text.is_empty());
            }
            _ => {}
        }
    }

    fn update_status(&mut self, value: &Value, kind: u32) {
        let status = field(value, "status");
        self.state = status.get("state").cloned();
        let answer = if kind == STATUS_UPDATE {
            parts_text(field(status, "message"))
        } else {
            String::new()
        };
        self.observe_status(kind, answer);
    }

    fn observe_status(&mut self, kind: u32, answer: String) {
        let code = match self.state.as_ref() {
            None => UNDEFINED,
            Some(Value::Null) => NULL,
            Some(state) if state.as_u64() == Some(messages::COMPLETED) => COMPLETED,
            Some(_) => 3,
        };
        let has_answer = !answer.is_empty();
        if has_answer {
            self.status_text = answer;
        }
        self.policy.observe(kind, code, has_answer);
    }

    pub fn finish_json(&self) -> Result<String, &'static str> {
        self.finish()
            .map(|value| crate::js_json_utf16::decode_with(value.to_string(), true))
    }

    fn projection(&self) -> u32 {
        self.policy.result(if self.task_id.is_empty() { ID_EMPTY } else { 2 })
    }

    pub fn finish(&self) -> Result<Value, &'static str> {
        let projection = self.projection();
        let kind = projection & 7;
        let succeeded = projection & SUCCEEDED != 0;
        let streamed = if projection & ARTIFACT_TEXT != 0 {
            self.artifact_text.as_str()
        } else if projection & STATUS_TEXT != 0 {
            self.status_text.as_str()
        } else {
            ""
        };
        if kind == MESSAGE_ONLY
            && let Some(message) = &self.message
        {
            return Ok(message.clone());
        }
        if kind == TASK_ONLY
            && let Some(task) = &self.task
        {
            let parsed;
            let task = match task {
                #[cfg(feature = "js-glue")]
                Task::Host => return Err("Missing A2A task"),
                Task::Parsed(value) => value,
                Task::Encoded(raw) => {
                    parsed = serde_json::from_str(raw).map_err(|_| "Invalid A2A task")?;
                    &parsed
                }
            };
            let mut result = messages::task_result(task);
            insert(&mut result, "succeeded", json!(succeeded));
            if text(&result, "text").is_empty() {
                insert(&mut result, "text", json!(streamed));
            }
            insert_state(
                &mut result,
                self.state
                    .as_ref()
                    .filter(|v| !v.is_null())
                    .or_else(|| field(task, "status").get("state")),
            );
            return Ok(result);
        }
        if kind == MISSING {
            return Err("A2A stream ended without a message or task");
        }
        let answer = if kind == MESSAGE_TASK {
            self.message
                .as_ref()
                .map_or_else(String::new, |m| text(m, "text").to_owned())
        } else {
            String::new()
        };
        let mut result = json!({
            "kind": "task", "succeeded": succeeded, "text": if answer.is_empty() { streamed } else { &answer },
            "contextId": self.context_id, "taskId": self.task_id,
        });
        insert_state(&mut result, self.state.as_ref());
        Ok(result)
    }
}
