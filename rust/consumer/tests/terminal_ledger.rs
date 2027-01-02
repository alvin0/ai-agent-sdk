//! Host reports retain private bills. Public terminal messages never carry that ledger.
use ai_agent_sdk::{Agent, Cancel, Chunk, Error, Finish, Limits, ModelRequest, Report, TrackedOperationKind, tool};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU32, Ordering};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn provider(name: String) -> impl ai_agent_sdk::Model {
    let step = AtomicU32::new(0);
    move |_: ModelRequest| {
        let chunks = match (name.as_str(), step.fetch_add(1, Ordering::SeqCst)) {
            ("tool", 0) => vec![
                Ok(Chunk::tool_call(0, "a", "t", json!({}))),
                Ok(Chunk::usage(5, 2)),
                Ok(Chunk::Finish(Finish::ToolCalls)),
            ],
            ("failure", _) => vec![Err(Error::model("SERVER", "private diagnostic"))],
            _ => vec![
                Ok(Chunk::text_start(0)),
                Ok(Chunk::delta(0, "ok")),
                Ok(Chunk::text_end(0, "ok")),
                Ok(Chunk::usage(5, 2)),
                Ok(Chunk::Finish(Finish::Stop)),
            ],
        };
        stream::iter(chunks)
    }
}

fn normalized(report: &Report) -> Test<Value> {
    let mut wire = serde_json::to_value(report)?;
    let mut expected = wire.clone();
    expected.as_object_mut().ok_or("no terminal report")?.remove("delivery");
    assert_eq!(serde_json::to_value(report.terminal_record())?, expected);
    let root = wire.as_object_mut().ok_or("missing record")?;
    for key in ["runId", "traceId", "startedAt", "endedAt"] {
        let value = root.get(key).and_then(Value::as_str).is_some_and(|s| !s.is_empty());
        root.insert(key.to_owned(), json!(value));
    }
    root.insert("durationMs".into(), json!(report.duration_ms >= 0.0));
    let calls = root
        .get_mut("modelCalls")
        .and_then(Value::as_array_mut)
        .ok_or("no calls")?;
    assert_eq!(report.calls.len(), calls.len());
    for (call, wire) in report.calls.iter().zip(calls) {
        let row = wire.as_object_mut().ok_or("call")?;
        row.insert("runId".into(), json!(report.run_id == call.run_id));
        row.insert("traceId".into(), json!(report.trace_id == call.trace_id));
        row.insert("modelCallId".into(), json!(!call.model_call_id.is_empty()));
        row.insert("spanId".into(), json!(!call.span_id.is_empty()));
        row.insert("start".into(), json!(!call.started_at.is_empty()));
        row.insert("end".into(), json!(!call.ended_at.is_empty()));
        row.insert("duration".into(), json!(call.duration_ms >= 0.));
        row.insert("firstOutputMs".into(), json!(call.first_output_ms.is_some()));
        for key in ["startedAt", "endedAt", "durationMs"] {
            row.remove(key);
        }
    }
    // JSON.stringify emits integral usage measurements without a fractional suffix.
    normalize_numbers(&mut wire);
    Ok(wire)
}

fn normalize_numbers(value: &mut Value) {
    match value {
        Value::Number(n) if n.is_f64() => {
            let text = n.as_f64().unwrap_or_default().to_string();
            if let Ok(count) = text.parse::<u64>() {
                *n = count.into();
            }
        }
        Value::Array(rows) => rows.iter_mut().for_each(normalize_numbers),
        Value::Object(fields) => fields.values_mut().for_each(normalize_numbers),
        _ => {}
    }
}

async fn run(name: &str) -> Test<Value> {
    let cancel = Cancel::new();
    if name == "cancel" {
        cancel.cancel("stop");
    }
    let mut session = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async { Ok(1) }))
        .build()?
        .session()
        .limits(Limits {
            model_request_bytes: (name == "limit").then_some(1),
            ..Default::default()
        })
        .model_provider("p", provider(name.into()))
        .open()?;
    let result = session.run_with_cancel("hi", cancel).await;
    let report = session.last_report().ok_or("missing report")?;
    if name == "success" || name == "tool" {
        assert_eq!(result?.report.run_id, report.run_id);
    } else {
        assert!(result.is_err());
    }
    assert_eq!(
        report.operation_counts.get(TrackedOperationKind::ModelCall).total,
        u64::try_from(report.calls.len())?
    );
    let public = serde_json::to_string(&report.public_event())?;
    for key in ["modelCalls", "toolCalls", "operationCounts", "report"] {
        assert!(
            !public.contains(&format!("\"{key}\":")) && !public.contains("private diagnostic"),
            "{key} leaked"
        );
    }
    normalized(report)
}

#[tokio::test]
async fn terminal_bills_and_support_safe_events_match_recordings() -> Test {
    let rows: Vec<Value> = serde_json::from_str(include_str!("terminal_ledger.json"))?;
    assert_eq!(rows.len(), 5);
    for row in rows {
        let name = row.get("name").and_then(Value::as_str).ok_or("name")?;
        assert_eq!(row.get("report"), Some(&run(name).await?), "{name}");
    }
    Ok(())
}
