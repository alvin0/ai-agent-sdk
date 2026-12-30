//! Shared task, session and payload admission for A2A servers.
use super::{
    peer::{A2aError, CONTEXT_TTL, CONTEXTS, MESSAGE_BYTES, SendMessage},
    policy,
};
use serde_json::json;

/// Public explanation for an undisclosed execution error.
pub const FAILURE: &str = "Agent execution failed";

/// The fixed message for a private error. Only project a caller diagnostic when explicitly enabled.
pub fn public_failure(expose: bool) -> Option<&'static str> {
    (!expose).then_some(FAILURE)
}

impl ServerOptions {
    /// Apply the configured redaction policy to an executor error.
    pub fn failure(&self, error: &A2aError) -> String {
        public_failure(self.expose_internal_errors).map_or_else(|| error.to_string(), str::to_owned)
    }
}

/// Check access after the transport has resolved the principal.
pub fn authenticate(required: bool, authenticated: bool) -> Result<(), A2aError> {
    if required && !authenticated {
        return Err(A2aError("A2A authentication is required".into()));
    }
    Ok(())
}

/// Bounds on conversation retention, active work and message sizes.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct ServerOptions {
    /// Retained stream events per active task. Defaults to 1,024, rounded up to a power of two.
    /// A reader falling farther behind gets a stream error without stalling the task or other readers.
    pub max_buffered_events: u16,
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
    /// Refuse anonymous execution. Defaults to false.
    pub require_authenticated: bool,
    /// Publish private execution errors to the caller. Defaults to false.
    pub expose_internal_errors: bool,
    /// Deadline including queue time in milliseconds. Defaults to 2147483647.
    pub task_timeout_ms: u32,
    /// Graceful shutdown limit. Defaults to 30 seconds.
    pub dispose_timeout_ms: u32,
    /// Maximum wait for an error observer. Defaults to five seconds.
    pub observer_timeout_ms: u32,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            max_buffered_events: 1024,
            max_sessions: CONTEXTS,
            max_running_tasks: CONTEXTS,
            max_tasks_per_session: 16,
            session_ttl_ms: CONTEXT_TTL,
            max_input_bytes: MESSAGE_BYTES,
            max_output_bytes: MESSAGE_BYTES,
            require_authenticated: false,
            expose_internal_errors: false,
            task_timeout_ms: 2_147_483_647,
            dispose_timeout_ms: 30_000,
            observer_timeout_ms: 5_000,
        }
    }
}

impl ServerOptions {
    /// Check the configured deployment limits before accepting work.
    pub fn validate(&self) -> Result<(), A2aError> {
        for (name, value) in [
            ("maxBufferedEvents", u32::from(self.max_buffered_events)),
            ("taskTimeoutMs", self.task_timeout_ms),
            ("disposeTimeoutMs", self.dispose_timeout_ms),
            ("observerTimeoutMs", self.observer_timeout_ms),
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
    pub fn admit(&self, active: usize, id: &str, (duplicate, disposed): (bool, bool)) -> Result<(), A2aError> {
        let fault = policy::task_admission(&json!({"count":active,"limit":self.max_running_tasks,
            "taskId":id,"duplicate":duplicate,"disposed":disposed}));
        match fault.get("message").and_then(|v| v.as_str()) {
            Some(error) => Err(A2aError(error.to_owned())),
            None => Ok(()),
        }
    }

    /// Check the existing session's active count or admission of a new session.
    pub fn session(&self, count: usize, active: Option<u32>) -> Result<(), A2aError> {
        use super::capacity::Capacity;
        match active {
            Some(used) => {
                Capacity::Tasks.admit(usize::try_from(used).unwrap_or(usize::MAX), self.max_tasks_per_session)
            }
            None => Capacity::Sessions.admit(count, self.max_sessions),
        }
    }

    /// Check the serialized protocol envelope, including the original caller's context.
    pub fn input(&self, request: &SendMessage) -> Result<(), A2aError> {
        let input = json!({"messageId":request.message_id,"content":[{"type":"text","text":request.text}]});
        let mut message = super::messages::user_message(&input, &json!(request.context_id), None);
        if !request.parts.is_empty() {
            super::messages::insert(&mut message, "parts", json!(request.parts));
        }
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
