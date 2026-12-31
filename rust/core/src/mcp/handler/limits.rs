use super::ResponseMode;
/// Identity and byte budgets for an MCP tool server.
#[non_exhaustive]
pub struct McpServerOptions {
    /// Public server name.
    pub name: String,
    /// Public server version.
    pub version: String,
    /// Maximum number of exported agents and tools combined. Defaults to 1,024.
    pub max_exports: u32,
    /// Byte budget for export metadata. Defaults to 4 MiB.
    pub max_definition_bytes: u32,
    /// Optional instructions returned during initialization. Absent by default.
    pub instructions: Option<String>,
    /// Refuse requests without modern protocol metadata. Off by default.
    pub reject_legacy: bool,
    /// Listener capacity. Defaults to 1,024. Zero refuses new subscriptions.
    /// With the SDK's static catalog every accepted listen completes immediately, so no
    /// keepalive timer is needed.
    pub max_subscriptions: u32,
    /// Modern reply format. Defaults to automatic selection.
    pub response_mode: ResponseMode,
    /// Return private exception details to clients. Disabled by default.
    pub expose_internal_errors: bool,
    /// Per-operation deadline. Also bounds each HTTP body read and stdio frame or write.
    /// Defaults to the maximum timer delay (2,147,483,647 ms).
    pub operation_timeout_ms: u32,
    /// Time to settle a cancelled invocation. Defaults to 30 seconds.
    pub teardown_timeout_ms: u32,
    /// Maximum time to await a diagnostic observer. Defaults to five seconds.
    pub observer_timeout_ms: u32,
    /// Raw HTTP adapter stream limit. Defaults to 4 MiB, before the handler's own input checks.
    pub max_request_body_size: u32,
    /// Argument budget before execution. Defaults to 1 MiB.
    pub max_input_bytes: u32,
    /// Result budget after execution. Defaults to 4 MiB.
    pub max_output_bytes: u32,
}

impl McpServerOptions {
    /// Start with the SDK input and output budgets.
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
            instructions: None,
            response_mode: ResponseMode::Auto,
            reject_legacy: false,
            max_subscriptions: 1024,
            expose_internal_errors: false,
            operation_timeout_ms: 2_147_483_647,
            teardown_timeout_ms: 30_000,
            observer_timeout_ms: 5_000,
            max_exports: 1024,
            max_definition_bytes: 4 * 1024 * 1024,
            max_request_body_size: 4 * 1024 * 1024,
            max_input_bytes: 1024 * 1024,
            max_output_bytes: crate::mcp::defaults::RESULT,
        }
    }
}
