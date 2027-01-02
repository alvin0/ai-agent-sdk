//! Lifecycle subscriptions, keyed by the same event as dispatch.
use serde::{Deserialize, Serialize};

/// Lifecycle points exposed by the session and hook transports. No handlers run by default.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[non_exhaustive]
pub enum Event {
    /// First use of the session. Matches startup or resume.
    SessionStart,
    /// Reset, close or failure of a session.
    SessionEnd,
    /// Prompt submission before the input is committed.
    UserPromptSubmit,
    /// Review the arguments before a tool runs.
    PreToolUse,
    /// A tool requires authorization.
    PermissionRequest,
    /// A tool did not receive permission to run.
    PermissionDenied,
    /// Successful execution of a tool.
    PostToolUse,
    /// Failed execution of a tool.
    PostToolUseFailure,
    /// Completion of a batch of calls.
    PostToolBatch,
    /// Proposed terminal answer.
    Stop,
    /// Failed turn.
    StopFailure,
    /// The context is about to be compacted.
    PreCompact,
    /// The context was compacted.
    PostCompact,
    /// A worker was started.
    SubagentStart,
    /// A worker returned an answer.
    SubagentStop,
    /// A task was added to the board.
    TaskCreated,
    /// A worker finished a task.
    TaskCompleted,
    /// Instructions were loaded into the context.
    InstructionsLoaded,
    /// Proposed model change.
    PreModelSwitch,
    /// Committed model change.
    PostModelSwitch,
    /// Informational message.
    Notification,
}

impl Event {
    pub(crate) fn attached(self, entry: crate::run_engine::agent::DirectEntry) -> bool {
        use crate::run_engine::agent::DirectEntry;
        match entry {
            DirectEntry::Turn => self == Self::UserPromptSubmit,
            DirectEntry::Agent => !matches!(
                self,
                Self::SessionStart
                    | Self::SessionEnd
                    | Self::InstructionsLoaded
                    | Self::PreModelSwitch
                    | Self::PostModelSwitch
            ),
        }
    }
    /// Lifecycle points in file registration order.
    pub const fn all() -> &'static [Self] {
        &[
            Self::SessionStart,
            Self::SessionEnd,
            Self::UserPromptSubmit,
            Self::PreToolUse,
            Self::PermissionRequest,
            Self::PermissionDenied,
            Self::PostToolUse,
            Self::PostToolUseFailure,
            Self::PostToolBatch,
            Self::Stop,
            Self::StopFailure,
            Self::PreCompact,
            Self::PostCompact,
            Self::SubagentStart,
            Self::SubagentStop,
            Self::TaskCreated,
            Self::TaskCompleted,
            Self::InstructionsLoaded,
            Self::PreModelSwitch,
            Self::PostModelSwitch,
            Self::Notification,
        ]
    }
}

/// Per-handler timeout in milliseconds when not configured.
pub const DEFAULT_HOOK_TIMEOUT_MS: u32 = 60_000;
/// Maximum consecutive stop-hook continuations per turn.
pub const DEFAULT_STOP_HOOK_CONTINUATION_LIMIT: u8 = 8;
