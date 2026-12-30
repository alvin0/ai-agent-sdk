//! Shared task, session and payload admission for A2A servers.
use super::{
    peer::{A2aError, CONTEXT_TTL, CONTEXTS, MESSAGE_BYTES, SendMessage},
    policy,
};
use serde_json::json;

/// Bounds on conversation retention, active work and message sizes.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct ServerOptions {
    /// Maximum retained conversations. Defaults to 1000.
    pub max_sessions: u32,
    /// Total queued and executing tasks. Defaults to 1000.
    pub max_running_tasks: u32,
    /// Maximum queued and executing tasks per conversation. Defaults to 16.
    pub max_tasks_per_session: u32,
    /// Evict idle conversations after 30 minutes by default.
    pub session_ttl_ms: u32,
    /// Maximum serialized user message size. Defaults to 1 MiB.
    pub max_input_bytes: u32,
    /// Maximum UTF-8 answer size. Defaults to 1 MiB.
    pub max_output_bytes: u32,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            max_sessions: CONTEXTS,
            max_running_tasks: CONTEXTS,
            max_tasks_per_session: 16,
            session_ttl_ms: CONTEXT_TTL,
            max_input_bytes: MESSAGE_BYTES,
            max_output_bytes: MESSAGE_BYTES,
        }
    }
}

impl ServerOptions {
    /// Check the configured deployment limits before accepting work.
    pub fn validate(&self) -> Result<(), A2aError> {
        for (name, value) in [
            ("maxSessions", self.max_sessions),
            ("maxRunningTasks", self.max_running_tasks),
            ("maxTasksPerSession", self.max_tasks_per_session),
            ("sessionTtlMs", self.session_ttl_ms),
            ("maxInputBytes", self.max_input_bytes),
            ("maxOutputBytes", self.max_output_bytes),
        ] {
            if value == 0 {
                return Err(A2aError(format!("{name} must be a positive integer")));
            }
        }
        Ok(())
    }

    /// Admit a new task across the entire executor.
    pub fn admit(&self, active: usize, id: &str, duplicate: bool) -> Result<(), A2aError> {
        let fault = policy::task_admission(&json!({"count":active,"limit":self.max_running_tasks,
            "taskId":id,"duplicate":duplicate}));
        match fault.get("message").and_then(|v| v.as_str()) {
            Some(error) => Err(A2aError(error.to_owned())),
            None => Ok(()),
        }
    }

    /// Check the existing session's active count or admission of a new session.
    pub fn session(&self, count: usize, active: Option<u32>) -> Result<(), A2aError> {
        if let Some(active) = active {
            let max = self.max_tasks_per_session;
            if policy::at_capacity(&json!(active), &json!(max)) {
                return Err(A2aError(format!("A2A session reached its {max}-task limit")));
            }
        } else if policy::at_capacity(&json!(count), &json!(self.max_sessions)) {
            return Err(A2aError(format!(
                "A2A executor reached its {}-session limit",
                self.max_sessions
            )));
        }
        Ok(())
    }

    /// Check the serialized protocol envelope, including the original caller's context.
    pub fn input(&self, request: &SendMessage) -> Result<(), A2aError> {
        let input = json!({"messageId":request.message_id,"content":[{"type":"text","text":request.text}]});
        let message = super::messages::user_message(&input, &json!(request.context_id), None);
        let bytes = serde_json::to_vec(&message)?.len();
        check("input", bytes, self.max_input_bytes)
    }

    /// Refuse oversized results before constructing an artifact.
    pub fn output(&self, text: &str) -> Result<(), A2aError> {
        check("response", text.len(), self.max_output_bytes)
    }
}

pub(super) fn check(label: &str, bytes: usize, max: u32) -> Result<(), A2aError> {
    if u32::try_from(bytes).is_ok_and(|n| !oversized(f64::from(n), f64::from(max))) {
        return Ok(());
    }
    Err(A2aError(format!("A2A {label} exceeds the {max}-byte limit")))
}

/// Compare encoded byte lengths, preserving the JS host's safe-integer range.
pub(crate) fn oversized(bytes: f64, max: f64) -> bool {
    bytes > max
}
