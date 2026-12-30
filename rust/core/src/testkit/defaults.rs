/// Default case deadline in milliseconds.
pub const CASE_TIMEOUT_MS: u64 = 5000;
/// Test prompt for a provider-author case. Never record in diagnostics.
pub const PROMPT: &str = "CONFORMANCE_PROMPT/PRIVATE~SENTINEL%";
/// Private input for testing error redaction.
pub const FAILURE_SENTINEL: &str = "CONFORMANCE_PRIVATE_FAILURE/DO_NOT_EXPORT~SENTINEL%2026-09-03";
