//! Callback labels and diagnostics shared by the native and WASM carriers.
use serde_json::{Value, json};

pub(crate) const LOSSY: [&str; 2] = [
    "tool result could not be detached as lossless structured data",
    "INVALID_TOOL_RESULT",
];

pub(crate) fn packet(operation: &str, input: &Value) -> Value {
    if operation == "broker" {
        crate::run_engine::hook_port::broker::packet(input)
    } else {
        contract()
    }
}

pub(crate) fn contract() -> Value {
    let mut contract = json!({
        "teardownMs":crate::run_engine::hook_port::TEARDOWN_MS,
        "observation": {
            "keys": crate::run_engine::hook_port::SPAN_FIELDS,
            "duplicate": "Observation span handle is already open",
            "invalid": "observation backend returned an invalid run span",
            "unavailable": {"status":"rejected","durable":false,"boundary":"none","reason":"exporter-unavailable"},
            "unreadable": {"type":"TypeError","message":"observation receipt properties could not be read"}
        },
        "schema": super::definition::capture(),
        "preparation": super::preparation::packet(),
        "reviewDefault": {"kind":"accept"},
        "payloadRaw": ["PreToolUse"],
        "classifierFailure": false,
        "callbacks": {
            "unclassified": false,
            "invalidAround": "hook.call is not a function",
            "outcome": {"result":"returned","fault":"threw","timedOut":"timedOut"},
            "fault": "fault",
            "admittedFailure": false,
            "emptyBlock": "",
            "replacementVerdict": {"kind":"invalidArguments"},
            "continueValue": "value"
        }
    });
    #[cfg(feature = "js-glue")]
    if let Some(target) = contract.as_object_mut() {
        target.insert("hookEvents".to_owned(), json!(super::grant::snapshot::turn::LIFECYCLE));
    }
    if let (Value::Object(target), Value::Object(fields)) = (&mut contract, labels()) {
        target.extend(fields);
    }
    contract
}

fn labels() -> Value {
    json!({
        "consumerStopped": "turn event consumer stopped",
        "policyComplete":"Tool policy is complete",
        "programDone": "Program execution is complete",
        "invalidSlot": "Invalid running tool capability",
        "cancelled": {"code":"TOOL_ABORTED","message":"the call was cancelled"},
        "emptyArguments": "{}",
        "emptyMessage": "the tool failed without a message",
        "limit": u32::MAX,
        "programClosed": "program closed",
        "invalidReplacement": {"kind":"deny","reason":"a policy supplied invalid replacement arguments"},
        "invalidHookOutput":"invalid hook output",
        "hookTimeout":{"automatic":"auto","message":"The operation was aborted due to timeout","name":"TimeoutError"},
        "stepPhase":{"standard":"standard","forcedFinal":"forced-final"},
        "invalidContent":"content.reduce is not a function",
        "lossy":super::host::LOSSY,
        "missing": {
            "timer":"Invalid hook timer effect",
            "limit":"Tool argument capability limit reached",
            "beforeStep":"Missing beforeStep capability or snapshot",
            "requestError":"Missing onRequestError capability or snapshot",
            "terminalHook":"Missing turn completion capability or outcome",
            "resultWave":"Missing lifecycle callback registry",
            "capability":"Invalid tool capability",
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
            "generation": "Program capability identifier limit reached",
            "argument": "Nested tool argument capability limit reached",
            "tool": "Missing program tool capability",
            "value": "Unknown nested tool argument capability"
        }
    })
}
