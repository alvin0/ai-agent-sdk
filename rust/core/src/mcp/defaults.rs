//! Common MCP lifecycle budgets.
/// Largest unfiltered catalog by default.
pub const MAX_TOOLS: u32 = 1024;
/// Maximum serialized catalog bytes by default.
pub const CATALOG: u32 = 4 * 1024 * 1024;
/// Maximum serialized tool result bytes by default.
pub const RESULT: u32 = 4 * 1024 * 1024;
/// Maximum HTTP response bytes by default.
pub const TRANSPORT: u32 = 16 * 1024 * 1024;
