use crate::io::{Value, bridge::policy_fault};
use serde_json::json;

pub fn validate_command(command: &str) -> Result<(), Value> {
    if command
        .trim_matches(|character: char| u16::try_from(u32::from(character)).is_ok_and(crate::js_text::is_js_whitespace))
        .is_empty()
    {
        return Err(policy_fault("TypeError", "MCP stdio command must not be empty"));
    }
    Ok(())
}

pub fn startup_failure(status: Option<&str>) -> (&'static str, Value) {
    let stage = if status == Some("connecting") {
        "handshake"
    } else {
        "unknown"
    };
    let evidence = json!({
        "code": "MCP_CONNECT_FAILED",
        "stage": "stdio-connect",
        "message": "MCP stdio connection startup failed",
        "usageCoverage": {
            "logicalCalls": 0,
            "attempts": 0,
            "complete": 0,
            "partial": 0,
            "estimated": 0,
            "missing": 0,
            "notApplicable": 0,
            "possiblyBilledAttemptsWithoutUsage": 0
        },
        "possiblyBilledAttemptsWithoutUsage": 0
    });
    (stage, evidence)
}
