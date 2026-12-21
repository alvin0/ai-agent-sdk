/// Extra structured fields supplied by the two MCP agent integrations.
/// The leading `text` property has the same origin in both integrations.
pub fn agent_result_fields(session: bool) -> &'static [&'static str] {
    if session {
        &["outcome", "conversationId"]
    } else {
        &["runId", "traceId"]
    }
}

pub fn agent_limit_failure(input: bool, limit: f64) -> (&'static str, String) {
    let (code, label) = if input {
        ("INPUT_TOO_LARGE", "input")
    } else {
        ("OUTPUT_TOO_LARGE", "result")
    };
    (code, format!("agent {label} exceeds the {limit}-byte limit"))
}
