//! Callback labels and diagnostics shared by the native and WASM carriers.
use serde_json::{Value, json};

pub(crate) fn contract() -> Value {
    let mut contract = json!({
        "schema": super::definition::capture(),
        "preparation": super::preparation::packet(),
        "reviewDefault": {"kind":"accept"},
        "payloadRaw": ["PreToolUse"],
        "childError": "TOOL_FAILED",
        "classifierFailure": false,
        "callbacks": {
            "unclassified": false,
            "outcome": {"result":"returned","fault":"threw","timedOut":"timedOut"},
            "fault": "fault",
            "admittedFailure": false,
            "emptyBlock": "",
            "replacementVerdict": {"kind":"invalidArguments"},
            "continueValue": "value"
        }
    });
    let labels = json!({
        "consumerStopped": "turn event consumer stopped",
        "programDone": "Program execution is complete",
        "invalidSlot": "Invalid running tool capability",
        "cancelled": {"code":"TOOL_ABORTED","message":"the call was cancelled"},
        "emptyArguments": "{}",
        "emptyMessage": "the tool failed without a message",
        "limit": u32::MAX,
        "programClosed": "program closed",
        "nestedClosed": "Nested tool continuation is complete",
        "continuationClosed": "Tool continuation is complete",
        "invalidReplacement": {"kind":"deny","reason":"a policy supplied invalid replacement arguments"},
        "missing": {
            "after": "Missing tool result callback",
            "hook": "Missing tool hook capability",
            "replacement": "Unknown hook replacement",
            "broker": "Invalid approval effect",
            "pending": "Approval receipt arrived before a broker request",
            "before": "Missing before-tool capability",
            "continuation": "Unknown tool continuation",
            "permission": "Missing permission capability",
            "denied": "Missing denial capability",
            "around": "Missing around-tool capability",
            "request": "Tool continuation limit reached",
            "generation": "Program capability identifier limit reached",
            "argument": "Nested tool argument capability limit reached",
            "tool": "Missing program tool capability",
            "value": "Unknown nested tool argument capability"
        }
    });
    if let (Value::Object(target), Value::Object(fields)) = (&mut contract, labels) {
        target.extend(fields);
    }
    contract
}
