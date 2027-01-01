use super::{Fault, JsonSession, WireFault};
use serde_json::{Value, json};

fn pending_summary() -> Result<(JsonSession, Value), Box<dyn std::error::Error>> {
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
    let receipt = json!({"id":"wrong", "stamp":stamp, "batch":[{
        "kind":"model","id":0,"eof":true,"chunks":[
            {"type":"text-delta","index":0,"text":"Audit completed."},
            {"type":"finish","reason":{"kind":"stop"}}
        ]
    }]});
    Ok((session, receipt))
}

#[test]
fn an_edit_during_a_summary_rejects_only_an_invalid_checkpoint() -> Result<(), Box<dyn std::error::Error>> {
    use super::{HistoryEvent, Operation, Replacement, Write};
    let (mut session, mut receipt) = pending_summary()?;
    let first = session.log.surface().next().ok_or("no target")?.seq;
    let message = serde_json::from_value(json!({
        "role":"user", "id":"update", "source":{"kind":"user"}, "content":[{"type":"text","text":"changed"}]
    }))?;
    session.log.append_batch(vec![Write {
        event: HistoryEvent::User { message },
        surface_op: Operation::Replace(Replacement::single(first)),
    }])?;
    receipt
        .as_object_mut()
        .ok_or("missing receipt")?
        .insert("id".into(), json!("checkpoint"));
    let outcome: Value = serde_json::from_str(&session.commit_compaction(&receipt.to_string())?)?;
    assert_eq!(outcome.pointer("/failure/typeError"), Some(&json!(true)));
    let message = outcome
        .pointer("/failure/message")
        .and_then(Value::as_str)
        .ok_or("missing failure")?;
    assert!(message.ends_with("compaction-summary.shadowedSeqs references non-visible message 1"));
    assert!(session.compaction.is_none());
    session.inject(&json!({"id":"next","input":"next question"}).to_string())?;
    assert_eq!(session.log.messages().count(), 4);
    Ok(())
}

#[test]
fn a_stale_summary_cannot_publish_a_checkpoint() -> Result<(), Box<dyn std::error::Error>> {
    let (mut session, mut receipt) = pending_summary()?;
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
        "terminal":{"traceId":"01","started":started,"caught":{"empty":false},"code":"USAGE_REQUIRED"},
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
    let outcome: Value = serde_json::from_str(&session.commit_compaction(&input.to_string())?)?;
    let report = outcome.get("report").ok_or("missing manual report")?;
    assert_eq!(report.get("status"), Some(&json!("error")));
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
    for (aborted, caught, status, diagnostic) in [
        (false, Value::Null, "success", None),
        (true, Value::Null, "aborted", None),
        (false, json!({"empty":false}), "error", None),
        (false, json!({"empty":true}), "error", Some("Error")),
        (true, json!({"empty":false}), "aborted", None),
    ] {
        let input = json!({"key":{}, "value":{"id":"manual", "stamp":stamp,
            "terminal":{"traceId":"01","started":stamp,"aborted":aborted,"caught":caught}}});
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

#[test]
fn both_compaction_hooks_receive_the_active_turn_and_step() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = JsonSession::new(
        &json!({
            "provider":"offline","model":"gpt-6-luna","maxParallel":2,"tools":[],
            "lifecycle":[["PreCompact",null,false,null,false,null],["PostCompact",null,false,null,false,null]]
        })
        .to_string(),
    )?;
    session.start(
        &json!({
            "input":"question","runId":"run","traceId":"0123456789abcdef0123456789abcdef",
            "stamp":{"at":"2026-01-01T00:00:00Z","monotonicMs":1},
            "lifecycle":{"conversationId":"conversation"}
        })
        .to_string(),
    )?;
    for completed in [false, true] {
        let hook = session
            .compact_wave(super::CompactionTrigger::Pressure, completed)
            .ok_or("missing hook")?;
        let input = serde_json::to_value(hook)?;
        assert_eq!(input.get("turn"), Some(&json!(1)));
        assert_eq!(input.get("step"), Some(&json!(1)));
    }
    Ok(())
}

#[test]
fn metadata_is_late_and_does_not_commit_the_pending_summary() -> Result<(), Box<dyn std::error::Error>> {
    let (mut session, mut completion) = pending_summary()?;
    let mut lookup = json!({
        "id":"wrong","stamp":completion.get("stamp"),
        "summaryModel":{"requested":1024,"output":256,"context":100}
    });
    assert!(matches!(
        session.commit_compaction(&lookup.to_string()),
        Err(WireFault::Run(Fault::CompletionOrder))
    ));
    for row in [&mut lookup, &mut completion] {
        row.as_object_mut()
            .ok_or("receipt")?
            .insert("id".into(), json!("checkpoint"));
    }
    let mut mixed = completion.clone();
    mixed
        .as_object_mut()
        .ok_or("batch")?
        .insert("summaryModel".into(), json!({"requested":64}));
    assert!(matches!(
        session.commit_compaction(&mixed.to_string()),
        Err(WireFault::Run(Fault::CompletionKind))
    ));
    let before = session.snapshot()?;
    assert_eq!(
        serde_json::from_str::<f64>(&session.commit_compaction(&lookup.to_string())?)?,
        99.0
    );
    assert_eq!(session.snapshot()?, before);
    let result: Value = serde_json::from_str(&session.commit_compaction(&completion.to_string())?)?;
    assert_eq!(result.pointer("/checkpoint/summary"), Some(&json!("Audit completed.")));
    assert!(matches!(
        session.commit_compaction(&lookup.to_string()),
        Err(WireFault::Run(Fault::CompletionOrder))
    ));
    Ok(())
}
