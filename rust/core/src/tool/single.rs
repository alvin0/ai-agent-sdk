//! Admission is compiled once per server. User objects, exceptions and callback
//! results stay with the host. Only one terminal receipt crosses for each body.
use crate::js_json_utf16;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Packet {
    Server {
        approvals: bool,
        interceptors: bool,
        registry: bool,
        #[serde(rename = "standardGet")]
        standard_get: bool,
        #[serde(rename = "timeoutSet")]
        timeout_set: bool,
        #[serde(rename = "teardownSet")]
        teardown_set: bool,
        timeout: Option<Value>,
        teardown: Option<Value>,
    },
    Plan {
        guarded: bool,
        timeout: Option<u32>,
        teardown: Option<u32>,
    },
    Finish {
        timeout: Option<u32>,
        teardown: u32,
        expired: bool,
        cancelled: bool,
        settled: bool,
        #[serde(rename = "contextLength")]
        context_length: Option<u32>,
        outcome: Outcome,
    },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Outcome {
    Threw,
    Failure {
        code: String,
        message: String,
    },
    /// The value of this tool cannot be kept as JSON.
    Uncaptured {
        tool: String,
    },
    Success {
        display: Value,
        concludes: bool,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolResult<'a> {
    is_error: bool,
    content: [Text<'a>; 1],
    #[serde(skip_serializing_if = "Option::is_none")]
    concludes_turn: Option<bool>,
}

#[derive(Serialize)]
struct Text<'a> {
    r#type: &'static str,
    text: &'a str,
}

#[derive(Serialize)]
struct Receipt<'a> {
    kind: &'static str,
    result: ToolResult<'a>,
    attach: bool,
    context: bool,
}

fn decide(packet: Packet) -> String {
    let Packet::Finish {
        timeout,
        teardown,
        expired,
        cancelled,
        settled,
        context_length,
        outcome,
    } = packet
    else {
        return plan(packet).to_string();
    };
    if !settled {
        return json!({"kind":"fatal","code":"TOOL_TEARDOWN_TIMEOUT",
            "message":format!("tool pipeline ignored cancellation for more than {teardown}ms; \
                the in-process operation may still be running")})
        .to_string();
    }
    if let Some(ms) = timeout.filter(|_| expired && !cancelled) {
        let text = format!("the tool pipeline exceeded its {ms}ms time limit");
        return failure("TOOL_TIMEOUT", &text, false).to_string();
    }
    let context = context_length.is_some_and(|len| len > 0);
    match outcome {
        Outcome::Threw => json!({"kind":"throw"}).to_string(),
        Outcome::Failure { code, message } => failure(&code, &message, context).to_string(),
        Outcome::Uncaptured { tool } => {
            let (code, message) = super::result::not_lossless(&tool);
            failure(code, &message, context).to_string()
        }
        Outcome::Success { display, concludes } => serde_json::to_string(&Receipt {
            kind: "return",
            result: ToolResult {
                is_error: false,
                content: [Text {
                    r#type: "text",
                    text: super::result::render_text(&display),
                }],
                concludes_turn: concludes.then_some(true),
            },
            attach: true,
            context,
        })
        .unwrap_or_else(|_| "null".into()),
    }
}

fn failure(code: &str, message: &str, attach: bool) -> Value {
    let result = super::result::failure(&json!(message), &json!(code));
    json!({"kind":"return","result":result,"attach":false,"context":attach})
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ServerEffect {
    Pipeline { turn: u32, step: u32 },
    Invoke { turn: u32, step: u32, plan: Value },
}

fn plan(packet: Packet) -> Value {
    if let Packet::Server {
        approvals,
        interceptors,
        registry,
        standard_get,
        timeout_set,
        teardown_set,
        timeout,
        teardown,
    } = packet
    {
        let duration = |input: Option<Value>| u32::try_from(input?.as_u64()?).ok();
        let timeout = duration(timeout);
        let teardown = duration(teardown);
        let plan = plan(Packet::Plan {
            guarded: approvals
                || interceptors
                || !registry
                || !standard_get
                || timeout_set != timeout.is_some()
                || teardown_set != teardown.is_some(),
            timeout,
            teardown,
        });
        return json!(if plan.is_null() {
            ServerEffect::Pipeline { turn: 1, step: 1 }
        } else {
            ServerEffect::Invoke { turn: 1, step: 1, plan }
        });
    }
    let Packet::Plan {
        guarded: false,
        timeout,
        teardown,
    } = packet
    else {
        return Value::Null;
    };
    let teardown = teardown.unwrap_or(30_000);
    if teardown == 0
        || i32::try_from(teardown).is_err()
        || timeout.is_some_and(|ms| ms == 0 || i32::try_from(ms).is_err())
    {
        return Value::Null;
    }
    // Publish the exclusion keys once. The host still looks up the live
    // registered definition on every call, including after replacement.
    json!({"timeout":timeout,"teardown":teardown,"indent":2,
        "pipelineFields":["parse","isConcurrencySafe","render","meta","omitResultValue",
            "awaitsPerson","timeoutMs","experimentalProgramContext"],
        "reason":"The operation was aborted due to timeout","name":"TimeoutError"})
}

pub fn dispatch(input: &str) -> String {
    let Ok(packet) = serde_json::from_str(&js_json_utf16::encode(input)) else {
        return "null".into();
    };
    js_json_utf16::decode_with(decide(packet), true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn server_admission_distinguishes_absence_from_invalid_duration() {
        let route = |standard: bool, timeout: Option<Value>| {
            let request = json!({
                "kind":"server", "registry":true, "standardGet":standard,
                "approvals":false, "interceptors":false, "timeoutSet":timeout.is_some(),
                "teardownSet":false, "timeout":timeout
            });
            serde_json::from_str::<Value>(&dispatch(&request.to_string())).unwrap_or_default()
        };
        assert_eq!(route(true, None).get("kind"), Some(&json!("invoke")));
        for value in [json!(null), json!(-5), json!(2.5), json!(4_294_967_296_u64)] {
            assert_eq!(route(true, Some(value)).get("kind"), Some(&json!("pipeline")));
        }
        assert_eq!(route(true, Some(json!(50))).pointer("/plan/timeout"), Some(&json!(50)));
        assert_eq!(route(false, None).get("kind"), Some(&json!("pipeline")));
    }

    #[test]
    fn only_publish_context_for_nonempty_ordinary_completions() {
        for (count, expired, include) in [(0, false, false), (1, false, true), (2, true, false)] {
            let request = json!({"kind":"finish","timeout":50,"teardown":1,"expired":expired,
                "cancelled":false,"settled":true,"contextLength":count,
                "outcome":{"kind":"failure","code":"bad","message":"problem"}});
            let receipt = serde_json::from_str::<Value>(&dispatch(&request.to_string())).unwrap_or_default();
            assert_eq!(receipt.get("context"), Some(&json!(include)));
        }
    }

    #[test]
    fn fail_closed_and_observe_outer_deadline_first() {
        for ms in ["0", "-1", "1.5", "2147483648", "4294967296"] {
            assert_eq!(
                dispatch(&format!(r#"{{"kind":"plan","guarded":false,"timeout":{ms}}}"#)),
                "null"
            );
        }
        assert_eq!(dispatch(r#"{"kind":"plan","guarded":true}"#), "null");
        let finish = |cancelled, settled| {
            serde_json::from_str::<Value>(&decide(Packet::Finish {
                timeout: Some(7),
                teardown: 8,
                expired: true,
                cancelled,
                settled,
                context_length: None,
                outcome: Outcome::Threw,
            }))
            .unwrap_or_default()
        };
        assert_eq!(finish(false, false).get("kind"), Some(&json!("fatal")));
        assert_eq!(finish(true, true).get("kind"), Some(&json!("throw")));
        assert_eq!(
            finish(false, true).pointer("/result/error/code"),
            Some(&json!("TOOL_TIMEOUT"))
        );
    }
}
