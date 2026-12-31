mod evidence;

use crate::io::{
    AbortController, AbortSignal, Host, Value,
    bridge::{PolicyResult, callback_error, policy_fault},
};
use serde_json::json;
use std::{future::Future, pin::pin, task::Poll};

use super::field;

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

/// First boundary reached while draining a standard stream server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boundary {
    /// The caller stopped waiting.
    Aborted,
    /// The cleanup deadline elapsed.
    Timeout,
    /// A transport failed to shut down.
    Failed,
    /// The transport drained its outstanding requests.
    Complete,
}

/// Closed even when callers have stopped waiting for cleanup.
#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum McpServerState {
    /// Admission has stopped permanently.
    Closed,
}

/// Privacy-safe cleanup evidence. It never includes a request or underlying transport error.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpCloseError {
    /// Stable machine-readable category.
    pub code: &'static str,
    /// Stdio close operation.
    pub stage: &'static str,
    /// Public summary.
    pub message: &'static str,
    /// No model attempts are made during cleanup.
    pub usage_coverage: crate::run_engine::resident::UsageCoverage,
    /// Always zero for closure.
    pub possibly_billed_attempts_without_usage: u32,
}

/// The initial close result. The host retains this result even when cleanup completes later.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerCloseReport<T = u32> {
    /// Admission state after closing.
    pub state: McpServerState,
    /// True when the time limit elapsed before closure settled.
    pub deadline_reached: bool,
    /// Requests without a flushed response at the boundary.
    pub unsettled_requests: T,
    /// Omitted on a successful close.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<McpCloseError>,
}
impl Boundary {
    /// Capture the exact outstanding count at the winning boundary.
    pub fn report<T>(self, unsettled_requests: T) -> McpServerCloseReport<T> {
        let error = error(&self).map(|(code, message)| McpCloseError {
            code,
            message,
            stage: "mcp-stdio-server-close",
            usage_coverage: Default::default(),
            possibly_billed_attempts_without_usage: 0,
        });
        McpServerCloseReport {
            state: McpServerState::Closed,
            deadline_reached: self == Self::Timeout,
            unsettled_requests,
            error,
        }
    }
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
    let done = async {
        call(host, "node.mcp.wait_close", cleanup)
            .await
            .is_ok_and(|outcome| outcome == "complete")
    };
    settle(done, host.sleep(timeout, cleanup), abort.aborted()).await
}

/// Poll caller cancellation first, transport completion next and the deadline last.
pub async fn settle(done: impl Future<Output = bool>, deadline: impl Future, abort: impl Future) -> Boundary {
    let mut complete = pin!(done);
    let mut timer = pin!(deadline);
    let mut interrupt = pin!(abort);
    std::future::poll_fn(|cx| {
        if interrupt.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Boundary::Aborted);
        }
        if let Poll::Ready(outcome) = complete.as_mut().poll(cx) {
            return Poll::Ready(if outcome { Boundary::Complete } else { Boundary::Failed });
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
    let report = boundary.report(unsettled);
    Ok(json!({
        "report": report,
        "status": match boundary { Boundary::Complete => "success", Boundary::Aborted => "abort", _ => "fail" },
    }))
}
