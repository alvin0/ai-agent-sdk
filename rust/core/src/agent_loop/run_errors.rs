//! The fixed texts of the errors that end a run. The engine reports them to a
//! team, and the host puts them into the public errors.
pub(crate) const RUNTIME_ABORTED: &str = "Runtime operation was aborted";
pub(crate) const AUDIT_UNAVAILABLE: &str = "audit observation checkpoint failed after run finalization";
pub(crate) const EVENT_BUFFER_OVERFLOW: &str = "public run event buffer exceeded its resource limit";
pub(crate) const INVALID_CONTINUATION: &str = "Turn continuation requires app-sourced user messages";
pub(crate) const UNKNOWN: &str = "the agent run failed";
