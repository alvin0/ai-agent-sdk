//! Lifecycle event details shared by direct handlers and the session driver.
use super::Event;
pub use super::calls::ToolHooks;
pub use super::event::{DEFAULT_HOOK_TIMEOUT_MS, DEFAULT_STOP_HOOK_CONTINUATION_LIMIT};
use crate::{
    model::Message,
    run_engine::{CompactionTrigger, ModelFailure, Reason, ToolResult, agent::DenialSource},
};
use serde::Serialize;

/// Why a session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HookEnd {
    /// Explicit close.
    Close,
    /// Reset to initial state.
    Reset,
    /// The session encountered an error.
    Error,
    /// A reason supplied outside the session driver.
    Other,
}

/// How instructions entered the session. Initial instructions use SessionStart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum HookLoadReason {
    /// The session first loaded its definition.
    SessionStart,
    /// A skill was activated during a run.
    SkillActivated,
    /// Instructions were loaded on demand.
    Lazy,
}

impl HookLoadReason {
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::SessionStart => "session-start",
            Self::Lazy => "lazy",
            Self::SkillActivated => "skill-activated",
        }
    }
}

/// The reason for an informational callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum HookNotification {
    /// A tool is awaiting permission.
    ApprovalPending,
    /// A question is awaiting a reply.
    UserInputRequested,
    /// A turn reached a resource boundary.
    BudgetWarning,
    /// A notification outside these categories.
    Other,
}

/// Identity and arguments of the current call.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookTool {
    /// Registered tool name.
    pub tool_name: String,
    /// Call identifier from the model.
    pub tool_call_id: String,
    /// Enclosing program invocation, absent for a top-level call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_call_id: Option<String>,
    /// Arguments as revised up to this hook.
    pub args: serde_json::Value,
}

/// One settled call in a post-batch callback, in model order.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookBatchItem {
    /// Registered tool name.
    pub tool_name: String,
    /// Call identifier from the model.
    pub tool_call_id: String,
    /// Whether the tool reported an error.
    pub is_error: bool,
}

/// A task whose state just changed.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookTask {
    /// Task board identifier.
    pub task_id: String,
    /// Short title of the task.
    pub subject: String,
    /// Worker responsible for the task, absent for unassigned tasks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
}

/// Model selection before and after a switch.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookSwitch {
    /// Previous provider, omitted when unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_provider: Option<String>,
    /// Previous model, omitted when unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_model: Option<String>,
    /// Target provider, omitted for an unnamed provider.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_provider: Option<String>,
    /// Target model.
    pub to_model: String,
}

/// Description of a failed tool or turn.
#[derive(Debug, Clone, Serialize)]
pub struct HookErrorInfo {
    /// Error code if supplied by the failing operation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Message for the handler.
    pub message: String,
}

/// A terminal reason, including the original failure or budget details on the wire.
#[derive(Debug, Clone, Serialize)]
#[serde(transparent)]
pub struct HookReason(pub(super) Box<Reason>);

impl HookReason {
    /// Normal completion without a tool or budget stop.
    pub fn completed() -> Self {
        Self(Box::new(Reason::Completed))
    }
    /// Failure with a code and message.
    pub fn error(code: &str, message: impl Into<String>) -> Self {
        let failure = ModelFailure::local(code, message.into());
        Self(Box::new(Reason::Error { failure }))
    }
    /// Stable kebab-case name of the terminal reason.
    pub const fn kind(&self) -> &'static str {
        self.0.name()
    }
}

/// Event-specific information. Optional values are omitted when absent.
#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
#[serde(tag = "hookEventName", rename_all_fields = "camelCase")]
pub enum HookData {
    /// First use of the session.
    SessionStart {
        /// "startup" for a new session, "resume" for a restored session.
        source: String,
    },
    /// The session ended.
    SessionEnd {
        /// Cause of the transition.
        reason: HookEnd,
    },
    /// Original input before any rewrites.
    UserPromptSubmit {
        /// Text portion of the prompt.
        prompt: String,
        /// Full input message including other modalities.
        message: Box<Message>,
    },
    /// Before running a tool.
    PreToolUse {
        /// Tool under review.
        #[serde(flatten)]
        tool: HookTool,
        /// Original model arguments before parsing.
        raw_arguments: String,
    },
    /// The call needs approval.
    PermissionRequest {
        /// Tool awaiting approval.
        #[serde(flatten)]
        tool: HookTool,
        /// Explanation from the requester, if supplied.
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// The call was denied.
    PermissionDenied {
        /// Denied tool.
        #[serde(flatten)]
        tool: HookTool,
        /// Explanation for this denial.
        reason: String,
        /// Authority responsible.
        by: DenialSource,
    },
    /// The tool succeeded.
    PostToolUse {
        /// Tool that ran.
        #[serde(flatten)]
        tool: HookTool,
        /// Result before post-processing.
        result: Box<ToolResult>,
        /// Elapsed milliseconds, absent when the invocation was not timed.
        #[serde(skip_serializing_if = "Option::is_none", serialize_with = "milliseconds")]
        duration_ms: Option<std::time::Duration>,
    },
    /// The tool returned an error.
    PostToolUseFailure {
        /// Tool that failed.
        #[serde(flatten)]
        tool: HookTool,
        /// Failure as reported to handlers.
        error: HookErrorInfo,
        /// Full model-facing result.
        result: Box<ToolResult>,
        /// Elapsed milliseconds if measured.
        #[serde(skip_serializing_if = "Option::is_none", serialize_with = "milliseconds")]
        duration_ms: Option<std::time::Duration>,
    },
    /// The requested tools settled.
    PostToolBatch {
        /// Call statuses in model order.
        calls: Vec<HookBatchItem>,
    },
    /// The turn produced an answer.
    Stop {
        /// Most recent assistant text.
        last_assistant_message: String,
        /// Whether a stop hook has already continued this turn.
        stop_hook_active: bool,
        /// Why the agent is about to stop.
        reason: HookReason,
    },
    /// The turn failed.
    StopFailure {
        /// Failure as reported to handlers.
        error: HookErrorInfo,
        /// Terminal state.
        reason: HookReason,
    },
    /// History compaction is beginning.
    PreCompact {
        /// What requested compaction.
        trigger: CompactionTrigger,
    },
    /// History compaction ended.
    PostCompact {
        /// What requested compaction.
        trigger: CompactionTrigger,
        /// Replacement text, absent for an empty summary.
        #[serde(skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
    },
    /// A worker is starting.
    SubagentStart {
        /// Assigned work, absent without a task.
        #[serde(skip_serializing_if = "Option::is_none")]
        task: Option<String>,
    },
    /// A worker produced an answer.
    SubagentStop {
        /// Most recent assistant text.
        last_assistant_message: String,
        /// Whether a stop hook has already continued this turn.
        stop_hook_active: bool,
    },
    /// A new task appeared on the board.
    TaskCreated {
        /// Identity of the task.
        #[serde(flatten)]
        task: HookTask,
        /// Task details when provided.
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
    /// Work on a task finished.
    TaskCompleted {
        /// Identity of the task.
        #[serde(flatten)]
        task: HookTask,
    },
    /// Instructions entered the context.
    InstructionsLoaded {
        /// Where the instructions originated.
        source: String,
        /// Why they were loaded.
        load_reason: HookLoadReason,
        /// Optional instruction identifier.
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    /// Proposed change of model.
    PreModelSwitch(HookSwitch),
    /// Applied change of model.
    PostModelSwitch(HookSwitch),
    /// Informational message.
    Notification {
        /// Cause of this notification.
        notification_type: HookNotification,
        /// Human-readable description.
        message: String,
    },
}

fn milliseconds<S: serde::Serializer>(time: &Option<std::time::Duration>, serializer: S) -> Result<S::Ok, S::Error> {
    match time {
        None => serializer.serialize_none(),
        Some(time) if time.subsec_nanos().is_multiple_of(1_000_000) => serializer.serialize_u128(time.as_millis()),
        Some(time) => serializer.serialize_f64(time.as_secs_f64() * 1_000.0),
    }
}

impl HookData {
    /// Lifecycle point to use when registering a handler for this input.
    pub fn event(&self) -> Event {
        match self {
            Self::SessionStart { .. } => Event::SessionStart,
            Self::SessionEnd { .. } => Event::SessionEnd,
            Self::UserPromptSubmit { .. } => Event::UserPromptSubmit,
            Self::PreToolUse { .. } => Event::PreToolUse,
            Self::PermissionRequest { .. } => Event::PermissionRequest,
            Self::PermissionDenied { .. } => Event::PermissionDenied,
            Self::PostToolUse { .. } => Event::PostToolUse,
            Self::PostToolUseFailure { .. } => Event::PostToolUseFailure,
            Self::PostToolBatch { .. } => Event::PostToolBatch,
            Self::Stop { .. } => Event::Stop,
            Self::StopFailure { .. } => Event::StopFailure,
            Self::PreCompact { .. } => Event::PreCompact,
            Self::PostCompact { .. } => Event::PostCompact,
            Self::SubagentStart { .. } => Event::SubagentStart,
            Self::SubagentStop { .. } => Event::SubagentStop,
            Self::TaskCreated { .. } => Event::TaskCreated,
            Self::TaskCompleted { .. } => Event::TaskCompleted,
            Self::InstructionsLoaded { .. } => Event::InstructionsLoaded,
            Self::PreModelSwitch(_) => Event::PreModelSwitch,
            Self::PostModelSwitch(_) => Event::PostModelSwitch,
            Self::Notification { .. } => Event::Notification,
        }
    }
}
