//! Execute an authorized tool locally or through a durable backend.
pub use crate::core::run_engine::execution::{
    LocalTool, LocalToolExecutionBackend, ToolAccess, ToolCancellation, ToolCleanup, ToolExecution,
    ToolExecutionBackend, ToolExecutionCapabilities, ToolExecutionRequest, ToolExecutionStore, ToolOperation,
    ToolOperationClaim, execution_mode_of,
};

/// Create a fresh, random 128-bit operation ID. Persist and reuse it when replaying one operation.
pub fn create_operation_id() -> Result<String, crate::Error> {
    super::clock::random_identity::<16>(&super::clock::Entropy)
}
