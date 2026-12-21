//! Stable public hook registration constants.

pub const EVENT_NAMES: &[&str] = &[
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PermissionDenied",
    "PostToolUse",
    "PostToolUseFailure",
    "PostToolBatch",
    "Stop",
    "StopFailure",
    "PreCompact",
    "PostCompact",
    "SubagentStart",
    "SubagentStop",
    "TaskCreated",
    "TaskCompleted",
    "InstructionsLoaded",
    "PreModelSwitch",
    "PostModelSwitch",
    "Notification",
];

pub const MATCH_FIELDS: &[(&str, &str)] = &[
    ("PreToolUse", "toolName"),
    ("PermissionRequest", "toolName"),
    ("PermissionDenied", "toolName"),
    ("PostToolUse", "toolName"),
    ("PostToolUseFailure", "toolName"),
    ("SessionStart", "source"),
    ("SessionEnd", "reason"),
    ("PreCompact", "trigger"),
    ("PostCompact", "trigger"),
    ("SubagentStart", "agentType"),
    ("SubagentStop", "agentType"),
    ("StopFailure", "error.code"),
    ("InstructionsLoaded", "loadReason"),
    ("PreModelSwitch", "toModel"),
    ("PostModelSwitch", "toModel"),
    ("Notification", "notificationType"),
];

pub const DEFAULT_TIMEOUT_MS: u32 = 60_000;
pub const DEFAULT_STOP_CONTINUATION_LIMIT: u32 = 8;
