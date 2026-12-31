//! Linked delivery policy shared by direct, managed, and resident teams.

/// Error code and diagnostic when a transport's pending queue is full.
pub const PENDING_LIMIT: (&str, &str) = (
    "TEAM_REMOTE_PENDING_LIMIT",
    "Remote member has too many unsettled sends",
);
/// Event emitted just before a remote call.
pub const START: &str = "member-run-start";
/// Event emitted after accepting a remote result.
pub const END: &str = "member-run-end";
/// Event emitted when a remote call or its result failed.
pub const FAILURE: &str = "member-run-error";
/// Failure text when the remote task has no state.
pub const TASK_FAILED: &str = "Remote task failed";

/// Diagnostic prefix when a pending transport cannot be removed.
pub const BUSY: &str = "cannot unlink running A2A member '";

/// A pending transport cannot be unlinked, even if no work has reached the wire yet.
pub fn unlink_refusal(name: &str, pending: bool) -> Option<String> {
    pending.then(|| format!("{BUSY}{name}'"))
}

/// Occupancy includes the active operation and earlier reservations.
pub fn admits<T: Ord>(pending: T, limit: T) -> bool {
    pending < limit
}

/// Only the terminal outcome is retained. A failed task is still a successful delivery.
pub const fn outcome(succeeded: bool) -> &'static str {
    if succeeded { "completed" } else { "failed" }
}

/// Diagnostic prefix. The host renders its own numeric representation.
pub const RESULT_PREFIX: &str = "linked A2A result exceeds the ";
/// Diagnostic unit after the byte count.
pub const RESULT_SUFFIX: &str = "-byte limit";

/// A rejected result never becomes visible in the mailbox.
pub fn oversize(limit: impl std::fmt::Display) -> String {
    format!("{RESULT_PREFIX}{limit}{RESULT_SUFFIX}")
}

/// A cancelled operation that never started does not publish a run error.
pub fn terminal(started: bool, accepted: bool) -> Option<&'static str> {
    super::coordination::terminal_event(started, false, !accepted)
}
