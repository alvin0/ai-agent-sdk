//! One set of optional counters across routing, observation, persistence and maintenance.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, Runtime, Usage, model_stream, runtime::ObservationEvent,
};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{sync::mpsc, time::timeout};

type Test = Result<(), Box<dyn std::error::Error>>;
const BOUND: Duration = Duration::from_secs(5);

fn counters() -> Usage {
    let mut usage = Usage::new(3, 2);
    usage.cache_read_tokens = Some(7);
    usage.cache_write_tokens = Some(0);
    usage.reasoning_tokens = Some(1);
    usage.total_tokens = Some(31);
    usage
}

fn contains(tree: &Value, expected: &Value) -> bool {
    match tree {
        Value::Object(map) => tree == expected || map.values().any(|value| contains(value, expected)),
        Value::Array(rows) => rows.iter().any(|value| contains(value, expected)),
        _ => false,
    }
}

#[tokio::test]
async fn observers_and_restored_history_keep_the_selected_providers_bill() -> Test {
    let (sender, mut observed) = mpsc::unbounded_channel();
    let runtime = Runtime::builder()
        .observer(move |event: &ObservationEvent| {
            if let Some(usage) = event.data.get("usage") {
                let _ = sender.send(usage.clone());
            }
            Ok(())
        })
        .model_provider("down", |_: ModelRequest| {
            futures_util::stream::iter([Err(Error::model("SERVER", "down"))])
        })
        .model_provider("up", |_: ModelRequest| {
            model_stream([
                Chunk::text_end(0, "reply"),
                Chunk::Usage(counters()),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .failover("route", [("down", "a"), ("up", "b")])
        .build()?;
    let agent = Agent::builder("client").model("route", "m").build()?;
    let mut session = runtime.session(&agent).open()?;
    let result = session.run("hello").await?;
    assert_eq!(result.usage, counters());
    let usage: &ai_agent_sdk::team::RunUsageReport = result.report.usage_report();
    assert_eq!(usage.reported(), counters());
    assert_eq!(usage.coverage().logical_calls, result.report.model_calls);
    assert_eq!(usage.estimated(), result.report.estimated);
    assert_eq!(usage.budget_tokens(), result.report.budget_tokens);
    assert_eq!(usage.authoritative(), result.report.authoritative);
    let expected = json!(counters());
    assert_eq!(timeout(BOUND, observed.recv()).await?, Some(expected.clone()));
    let snapshot = serde_json::to_value(session.snapshot()?)?;
    assert!(contains(&snapshot, &expected), "{snapshot}");
    let restored = runtime
        .session(&agent)
        .restore(serde_json::from_value(snapshot.clone())?)?;
    assert_eq!(serde_json::to_value(restored.snapshot()?)?, snapshot);
    assert!(restored.last_report().is_none());
    assert_eq!(runtime.usage().runs, 1);
    assert_eq!(runtime.usage().tokens, counters());
    runtime.close(BOUND).await;
    Ok(())
}

#[tokio::test]
async fn compaction_keeps_cache_and_reasoning_in_the_checkpoint() -> Test {
    let agent = Agent::builder("client").model("local", "m").build()?;
    let mut session = agent
        .session()
        .model_provider("local", |_: ModelRequest| {
            model_stream([
                Chunk::text_end(0, "summary"),
                Chunk::Usage(counters()),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .open()?;
    for index in 0..4 {
        session
            .run(format!("Prior request {index} {}", "word ".repeat(400)))
            .await?;
    }
    let checkpoint = session.compact(BOUND).await?.ok_or("missing checkpoint")?;
    assert_eq!(checkpoint.summary, "summary");
    assert_eq!(checkpoint.usage, counters());
    assert!(checkpoint.authoritative);
    let journal = serde_json::to_value(session.snapshot()?)?;
    assert!(contains(&journal, &json!(counters())));
    Ok(())
}

#[tokio::test]
async fn provisional_mock_usage_is_not_lost_on_failure() -> Test {
    let agent = Agent::builder("client").model("local", "m").build()?;
    let mut session = agent
        .session()
        .model_provider("local", |_: ModelRequest| {
            futures_util::stream::iter([
                Ok(Chunk::UsageProgress(counters())),
                Err(Error::model("SERVER", "lost stream")),
            ])
        })
        .open()?;
    assert!(session.run("hello").await.is_err());
    let bill = session.last_report().ok_or("missing bill")?;
    assert_eq!(bill.usage, counters());
    assert!(!bill.authoritative);
    Ok(())
}

#[tokio::test]
async fn answer_exposes_the_original_public_outcome() -> Test {
    let agent = Agent::builder("actor")
        .model("offline", "gpt-6-luna")
        .compaction(None)
        .build()?;
    let mut session = agent
        .session()
        .model_provider("offline", |_: ModelRequest| {
            model_stream([
                Chunk::text_end(0, "reply"),
                Chunk::Usage(counters()),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .open()?;
    let reply = session.run("hello").await?;
    let mut outcome = serde_json::to_value(reply.outcome())?;
    let trace = outcome.get_mut("traceId").ok_or("trace id")?;
    assert_ne!(trace.as_str(), Some(reply.report.trace_id.as_str()));
    assert_eq!(trace.as_str().map(str::len), Some(32));
    *trace = json!("trace");
    let expected: Value = serde_json::from_str(include_str!("usage_outcome.json"))?;
    assert_eq!(js_numbers(outcome), js_numbers(expected));
    Ok(())
}

// JavaScript records integral counters as integers even when supplied as doubles.
fn js_numbers(value: Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, js_numbers(v))).collect()),
        other => other,
    }
}
