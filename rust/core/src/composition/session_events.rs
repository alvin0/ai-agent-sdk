pub fn delta_type(phase: Option<&str>) -> &'static str {
    if phase == Some("commentary") {
        "commentary-delta"
    } else {
        "assistant-delta"
    }
}

pub fn tool_result_status(is_error: bool, declined: bool, code: Option<&str>) -> &'static str {
    if !is_error {
        return if declined { "declined" } else { "completed" };
    }
    match code {
        Some("TOOL_ABORTED" | "TOOL_ABORTED_BEFORE_DISPATCH") => "aborted",
        Some(
            "UNKNOWN_TOOL"
            | "INVALID_ARGUMENTS"
            | "MALFORMED_ARGUMENTS"
            | "TOOL_DENIED"
            | "TOOL_BUDGET_EXHAUSTED"
            | "CHECKPOINT_FAILED",
        ) => "rejected",
        _ => "failed",
    }
}
