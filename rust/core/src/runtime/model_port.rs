//! The adapter owns the iterator. A call receipt contains only captured facts.
mod attempts;
mod ledger;
mod open;
mod usage;

use super::policy::{call_first_output_ms, call_output};
use crate::accounting::policy::{TerminalDelivery, terminal_delivery};
use serde_json::{Value, json};

pub fn model_call_packet(operation: &str, input: &str) -> String {
    if operation == "plan" {
        return open::packet(input).unwrap_or_default();
    }
    if operation == "dispatch" {
        return crate::model_limits::window::packet("dispatch", input);
    }
    let Ok(facts) = serde_json::from_str::<Value>(input) else {
        return String::new();
    };
    match operation {
        "delivery" => crate::accounting::delivery::summary(&facts),
        "output" => json!(call_output(text(&facts, "kind"))),
        "terminal" => terminal(&facts),
        "project" => json!({
            "input": !flag(&facts,"sanitized") || flag(&facts,"images") || flag(&facts,"documents"),
            "tools": flag(&facts,"native"),
            "replay": !flag(&facts,"sanitized"),
        }),
        "receipt" => crate::accounting::delivery::update("ledgerReceipt", &facts),
        "attempt" => attempts::transition(&facts),
        "report" => report(&facts),
        "checkpoint" => checkpoint(&facts),
        "failure" => json!(super::adapter_failure_kind(
            flag(&facts, "aborted"),
            text(&facts, "code")
        )),
        "conflict" => json!([
            "prepared call config changed before adapter dispatch",
            "INVALID_PREPARED_CALL"
        ]),
        "closeTimeout" => json!([
            "model adapter ignored cancellation for more than 30000ms",
            "MODEL_TEARDOWN_TIMEOUT"
        ]),
        "nativeTool" => native_tool(&facts),
        _ => return String::new(),
    }
    .to_string()
}

fn terminal(facts: &Value) -> Value {
    let kind = text(facts, "event");
    let status = match kind {
        "return" => "aborted",
        "throw" if flag(facts, "aborted") => "aborted",
        "throw" => "error",
        "finish" if text(facts, "abort") == "aborted" => "aborted",
        "finish" if text(facts, "error") == "error" => "error",
        "finish" => "success",
        _ => "unknown",
    };
    let missing = (status == "unknown").then(|| {
        error(
            "OperationTerminalError",
            "OPERATION_TERMINAL_MISSING",
            "model call closed without a terminal finish reason",
        )
    });
    let failure = text(facts, "failed") == "error" || text(facts, "cancelled") == "aborted";
    json!({"status":status,"error":missing,"failure":failure,
        "attempt": if status=="aborted" {"aborted"} else {"unknown"}})
}

fn native_tool(facts: &Value) -> Value {
    let name = text(facts, "name");
    if facts
        .get("supported")
        .and_then(Value::as_array)
        .is_some_and(|tools| tools.iter().any(|t| t == name))
    {
        return Value::Null;
    }
    let id = text(facts, "id");
    let provider = text(facts, "provider");
    let message = format!(r#"model "{id}" on route "{provider}" does not support native tool "{name}""#);
    json!([message, "UNSUPPORTED_NATIVE_TOOL"])
}

fn text<'a>(facts: &'a Value, key: &str) -> &'a str {
    facts.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn flag(facts: &Value, key: &str) -> bool {
    facts.get(key).and_then(Value::as_bool).unwrap_or_default()
}

fn number(facts: &Value, key: &str) -> f64 {
    facts.get(key).and_then(Value::as_f64).unwrap_or_default()
}

fn plan(mode: &str) -> Value {
    let valid = matches!(mode, "operational" | "reliable" | "audit");
    json!({
        "mode": if valid { mode } else { "operational" },
        "modeError": (!valid).then_some("observation delivery mode is invalid"),
        "attemptAudit": mode == "audit",
        "auditCode":crate::leaf::error_codes::OBSERVABILITY_AUDIT_UNAVAILABLE,
        "unavailable":"audit observation is unavailable before provider dispatch",
        "refused":{"status":"rejected","durable":false,"boundary":"none","reason":"exporter-unavailable"},
        "ledger":ledger::Ledger::default(),
        "owner": "model-call",
        "duplicate": "a model call handle can only be iterated once",
        "initial":terminal(&Value::Null),
        "auditError": "audit observation checkpoint failed after model-call finalization",
        "mismatch":error("ObservationSpanError", "OTEL_PROVIDER_UNCONFIGURED",
            "observation backend returned an invalid or mismatched span identity"),
        "tracker": {"accepted":0,"rejected":0,"pending":0,"reached":"none"}
    })
}

fn error(kind: &str, code: &str, message: &str) -> Value {
    json!({"type":kind,"message":message,"code":code})
}

fn checkpoint(facts: &Value) -> Value {
    let status = text(facts, "status");
    let result = terminal_delivery(
        status == "accepted",
        flag(facts, "durable"),
        text(facts, "mode") == "audit",
    );
    let label = if flag(facts, "attempt") {
        "provider-attempt audit"
    } else {
        "terminal observation"
    };
    let failure = (result != TerminalDelivery::Accepted && !status.is_empty()).then(|| {
        error(
            "ObservationCheckpointError",
            "OBSERVABILITY_CAPTURE_REJECTED",
            &format!("{label} checkpoint was {status}"),
        )
    });
    json!({"failure":failure, "audit": result == TerminalDelivery::AuditFailed,
        "rejected":status=="accepted" && !flag(facts, "durable")})
}

fn report(facts: &Value) -> Value {
    let start = number(facts, "started");
    let duration = (number(facts, "ended") - start).max(0.);
    let first = facts
        .get("first")
        .and_then(Value::as_f64)
        .map(|at| call_first_output_ms(start, at, duration));
    let attempts: &[Value] = facts
        .get("attempts")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let usage = usage::summarize(facts, attempts);
    let dispatch = attempts
        .last()
        .map(|row| text(row, "dispatchState"))
        .unwrap_or_else(|| if flag(facts, "sent") { "unknown" } else { "not-sent" });
    let unsettled = flag(facts, "unsettled");
    let failure = if unsettled {
        Some(error(
            "ModelError",
            "MODEL_TEARDOWN_TIMEOUT",
            "Model stream did not settle before the teardown deadline",
        ))
    } else {
        usage.error
    };
    let mut order: Vec<_> = (0..attempts.len()).collect();
    order.sort_by_key(|i| {
        attempts
            .get(*i)
            .and_then(|a| a.get("attemptNumber"))
            .and_then(Value::as_u64)
    });
    json!({
        "durationMs": duration, "firstOutputMs": first,
        "status": if unsettled { "unknown" } else { text(facts, "status") },
        "dispatchState":dispatch, "coverage":usage.coverage, "reported":usage.reported,
        "possiblyBilledAttemptsWithoutUsage":usage.billed,
        "authoritative": !unsettled && !usage.overflow && matches!(usage.coverage, "complete" | "not-applicable"),
        "error":failure, "order":order,
        "checkpoint": text(facts, "owner") == "model-call" && text(facts, "mode") != "operational"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolved_adapter_call_to_terminal_report() -> serde_json::Result<()> {
        let plan: Value = serde_json::from_str(&model_call_packet("plan", r#"{"mode":"operational"}"#))?;
        assert_eq!(plan.get("owner"), Some(&json!("model-call")));
        assert_eq!(plan.pointer("/initial/status"), Some(&json!("unknown")));
        let request = json!(["p","m",{"provider":"p","id":"m","name":"M",
            "context":{"contextWindow":256},"defaultMaxTokens":32},4096,{},{"provider":"p","model":"m"},[]]);
        let dispatch: Value = serde_json::from_str(&model_call_packet("dispatch", &request.to_string()))?;
        assert_eq!(dispatch.pointer("/config/maxTokens"), Some(&json!(32)));
        let finish: Value = serde_json::from_str(&model_call_packet("terminal", r#"{"event":"finish"}"#))?;
        assert_eq!(text(&finish, "status"), "success");
        let receipt = json!({"started":10,"first":15,"ended":21,"status":text(&finish, "status"),"sent":true,
            "route":true,"usage":{"inputTokens":5,"outputTokens":2},"attempts":[
                {"attemptNumber":1,"coverage":"complete","dispatchState":"sent",
                 "reported":{"inputTokens":5,"outputTokens":2,"totalTokens":7}}]});
        let report: Value = serde_json::from_str(&model_call_packet("report", &receipt.to_string()))?;
        assert_eq!(report.get("coverage"), Some(&json!("complete")));
        assert_eq!(
            report.pointer("/reported/totalTokens").and_then(Value::as_f64),
            Some(7.)
        );
        assert_eq!(number(&report, "firstOutputMs"), 5.);
        assert!(flag(&report, "authoritative"));
        Ok(())
    }
}
