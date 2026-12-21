use super::{Fault, JsonSession, WireFault};
use serde_json::{Value, json};

#[test]
fn a_stale_summary_cannot_publish_a_checkpoint() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = JsonSession::new(r#"{"provider":"offline","model":"gpt-6-luna","maxParallel":2,"tools":[]}"#)?;
    for id in ["first", "second", "third"] {
        session.inject(&json!({"id":id, "input": "audit finding ".repeat(256)}).to_string())?;
    }
    let stamp = json!({"at":"2026-01-01T00:00:00Z","monotonicMs":1.5});
    let selected = session.select_compaction(
        &json!({
            "id":"checkpoint", "trigger":"manual", "provider":"offline", "model":"gpt-6-luna",
            "stamp":stamp, "summaryLimits":{}, "maxToolResultChars":4096,
            "maxSummaryInputChars":4096, "maxSummaryRequestChars":32_000,
            "limits":{"maxInputTokens":500,"thresholdRatio":0.8,"retainRatio":0.2,"retainTokens":64}
        })
        .to_string(),
    )?;
    assert_ne!(selected, "null");
    let mut receipt = json!({"id":"wrong", "stamp":stamp, "batch":[{
        "kind":"model","id":0,"eof":true,"chunks":[
            {"type":"text-delta","index":0,"text":"Audit completed."},
            {"type":"finish","reason":{"kind":"stop"}}
        ]
    }]});
    let opening = session.snapshot()?;
    assert!(matches!(
        session.commit_compaction(&receipt.to_string()),
        Err(WireFault::Run(Fault::CompletionOrder))
    ));
    assert_eq!(session.snapshot()?, opening);
    receipt
        .as_object_mut()
        .ok_or("missing receipt")?
        .insert("id".into(), json!("checkpoint"));
    let outcome: Value = serde_json::from_str(&session.commit_compaction(&receipt.to_string())?)?;
    assert_eq!(outcome.pointer("/checkpoint/summary"), Some(&json!("Audit completed.")));
    assert!(matches!(
        session.commit_compaction(&receipt.to_string()),
        Err(WireFault::Run(Fault::CompletionOrder))
    ));
    Ok(())
}

#[test]
fn a_manual_terminal_records_the_summary_without_counting_a_turn() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = JsonSession::new(r#"{"provider":"offline","model":"gpt-6-luna","maxParallel":2,"tools":[]}"#)?;
    let started = json!({"at":"2026-01-01T00:00:00.000Z","monotonicMs":5.0});
    let ended = json!({"at":"2026-01-01T00:00:00.010Z","monotonicMs":15.0});
    let input = json!({
        "id":"manual", "stamp":ended,
        "terminal":{"traceId":"01","started":started,"status":"error","code":"USAGE_REQUIRED"},
        "modelReport":{
            "runId":"manual","traceId":"01","modelCallId":"call","spanId":"span",
            "provider":"offline","model":"gpt-6-luna","status":"success",
            "startedAt":started.get("at"),"endedAt":ended.get("at"),"durationMs":10.0,
            "coverage":"partial","reported":{"inputTokens":50,"outputTokens":1},
            "attempts":[],"possiblyBilledAttemptsWithoutUsage":0,"authoritative":false,
            "delivery":{
                "mode":"operational","requiredBoundary":"none","reachedBoundary":"none","complete":true,
                "acceptedCritical":0,"rejectedCritical":0,"pendingCritical":0
            }
        }
    });
    let report: Value = serde_json::from_str(&session.commit_compaction(&input.to_string())?)?;
    assert_eq!(
        report.pointer("/usage/reported/inputTokens").and_then(Value::as_f64),
        Some(50.0)
    );
    assert_eq!(report.pointer("/usage/authoritative"), Some(&json!(false)));
    assert_eq!(report.pointer("/operationCounts/turn/total"), Some(&json!(0)));
    assert_eq!(report.pointer("/operationCounts/compaction/error"), Some(&json!(1)));
    assert_eq!(report.pointer("/operationCounts/model-call/total"), Some(&json!(1)));
    Ok(())
}

#[test]
fn manual_host_outcomes_preserve_thrown_values_and_classify_only_missing_failures()
-> Result<(), Box<dyn std::error::Error>> {
    let mut session = JsonSession::new(r#"{"provider":"offline","model":"gpt-6-luna","maxParallel":2,"tools":[]}"#)?;
    let stamp = json!({"at":"2026-01-01T00:00:00.000Z","monotonicMs":5.0});
    for (caught, status, diagnostic) in [
        (Value::Null, "success", None),
        (json!({"aborted":false,"empty":false}), "error", None),
        (json!({"aborted":false,"empty":true}), "error", Some("Error")),
        (json!({"aborted":true,"empty":false}), "aborted", Some("AgentSdkError")),
    ] {
        let input = json!({"key":{}, "value":{"id":"manual", "stamp":stamp,
            "terminal":{"traceId":"01","started":stamp,"caught":caught}}});
        let action: Value = serde_json::from_str(&session.commit_host_compaction(&input.to_string())?)?;
        assert_eq!(
            action.pointer("/value/report/status").and_then(Value::as_str),
            Some(status)
        );
        assert_eq!(
            action.pointer("/value/failure/kind").and_then(Value::as_str),
            diagnostic
        );
    }
    Ok(())
}
