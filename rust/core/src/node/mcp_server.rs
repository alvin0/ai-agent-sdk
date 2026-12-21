mod evidence;

use crate::io::{
    AbortController, AbortSignal, Host, Value,
    bridge::{PolicyResult, callback_error, policy_fault},
};
use serde_json::json;
use std::{future::Future, pin::pin, task::Poll};

use super::{field, put};

pub fn policy(operation: &str, input: &Value) -> PolicyResult {
    match operation {
        "evidence" => Ok(evidence::record(input)),
        "step" => Ok(evidence::step(input)),
        "timeout" => {
            let timeout = field(input, "timeoutMs").as_u64();
            if !timeout.is_some_and(|ms| (1..=9_007_199_254_740_991).contains(&ms)) {
                return Err(policy_fault(
                    "TypeError",
                    "closeTimeoutMs must be a positive safe integer",
                ));
            }
            Ok(json!(timeout))
        }
        "messageKey" => {
            let id = field(input, "id");
            if field(input, "hasField") != true {
                return Ok(Value::Null);
            }
            Ok(if let Some(id) = id.as_str() {
                json!(format!("string:{id}"))
            } else if let Some(id) = id.as_number() {
                json!(format!("number:{id}"))
            } else {
                Value::Null
            })
        }
        _ => Err(policy_fault(
            "Error",
            format!("Unknown Node MCP server policy: {operation}"),
        )),
    }
}

enum Boundary {
    Aborted,
    Timeout,
    Failed,
    Complete,
}

fn error(boundary: &Boundary) -> Option<(&'static str, &'static str)> {
    match boundary {
        Boundary::Complete => None,
        Boundary::Aborted => Some((
            "MCP_NODE_SERVER_CLOSE_ABORTED",
            "Node MCP server cleanup wait was aborted",
        )),
        Boundary::Timeout => Some((
            "MCP_NODE_SERVER_CLOSE_TIMEOUT",
            "Node MCP server cleanup reached its deadline",
        )),
        Boundary::Failed => Some((
            "MCP_NODE_SERVER_CLOSE_FAILED",
            "Node MCP server cleanup did not complete",
        )),
    }
}

async fn call(host: &impl Host, callback: &str, signal: &AbortSignal) -> PolicyResult {
    host.call(callback, Value::Null, signal).await.map_err(callback_error)
}

async fn boundary(host: &impl Host, timeout: u64, abort: &AbortSignal, cleanup: &AbortSignal) -> Boundary {
    let mut complete = pin!(call(host, "node.mcp.wait_close", cleanup));
    let mut timer = pin!(host.sleep(timeout, cleanup));
    let mut interrupt = pin!(abort.aborted());
    std::future::poll_fn(|cx| {
        if interrupt.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Boundary::Aborted);
        }
        if let Poll::Ready(outcome) = complete.as_mut().poll(cx) {
            return Poll::Ready(if outcome.is_ok_and(|outcome| outcome == "complete") {
                Boundary::Complete
            } else {
                Boundary::Failed
            });
        }
        if timer.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Boundary::Timeout);
        }
        Poll::Pending
    })
    .await
}

pub async fn run(host: &impl Host, operation: &str, input: &Value, signal: &AbortSignal) -> PolicyResult {
    if operation != "close" {
        return Err(policy_fault(
            "Error",
            format!("Unknown Node MCP server task: {operation}"),
        ));
    }
    let cleanup = AbortController::new().signal();
    let timeout = field(input, "timeoutMs")
        .as_u64()
        .filter(|ms| *ms <= 2_147_483_647)
        .unwrap_or(1);
    call(host, "node.mcp.start_close", &cleanup).await?;
    let boundary = boundary(host, timeout, signal, &cleanup).await;
    let unsettled = call(host, "node.mcp.unsettled", &cleanup).await?;
    let mut report = json!({ "state": "closed", "deadlineReached": matches!(boundary, Boundary::Timeout),
        "unsettledRequests": unsettled });
    if let Some((code, message)) = error(&boundary) {
        put(
            &mut report,
            "error",
            json!({
                "code": code, "stage": "mcp-stdio-server-close", "message": message,
                "usageCoverage": { "logicalCalls": 0, "attempts": 0, "complete": 0, "partial": 0, "estimated": 0,
                    "missing": 0, "notApplicable": 0, "possiblyBilledAttemptsWithoutUsage": 0 },
                "possiblyBilledAttemptsWithoutUsage": 0,
            }),
        );
    }
    Ok(json!({
        "report": report,
        "status": match boundary { Boundary::Complete => "success", Boundary::Aborted => "abort", _ => "fail" },
    }))
}
