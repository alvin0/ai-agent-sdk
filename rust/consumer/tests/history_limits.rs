//! Publication limits and the journal seen by a caller after a rejected write.
use ai_agent_sdk::{Agent, Chunk, Error, Finish, HistoryLimits, ModelRequest, Session};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

type Test = Result<(), Box<dyn std::error::Error>>;

fn open(limits: HistoryLimits, requests: Arc<AtomicUsize>) -> Result<Session, Error> {
    Agent::builder("a")
        .model("p", "gpt-6-luna")
        .memory(false)
        .compaction(None)
        .instructions("x")
        .build()?
        .session()
        .history_limits(limits)
        .model_provider("p", move |_: ModelRequest| {
            let text = if requests.fetch_add(1, Ordering::SeqCst) == 0 {
                "ok"
            } else {
                "two"
            };
            futures_util::stream::iter([
                Ok(Chunk::text_start(0)),
                Ok(Chunk::delta(0, text)),
                Ok(Chunk::text_end(0, text)),
                Ok(Chunk::usage(5, 2)),
                Ok(Chunk::Finish(Finish::Stop)),
            ])
        })
        .open()
}

async fn run(session: &mut Session, input: &str, events: &mut Vec<String>) -> Result<Value, Error> {
    let mut run = session.stream(input);
    while let Some(event) = run.next().await {
        events.push(event?.kind().to_string());
    }
    let answer = run.finish().await?;
    assert_eq!(answer.reason.kind(), "completed");
    let report = answer.report;
    Ok(json!({"status":"success","text":answer.text,"calls":report.model_calls,
              "attempts":report.attempts.len(),"tokens":report.usage.total_tokens}))
}

fn journal(session: &Session, row: &Value) {
    let entries: Vec<_> = session.history_entries().map(|e| json!([e.seq, e.kind()])).collect();
    let surface: Vec<_> = session
        .history_surface()
        .map(|node| json!([node.seq, node.message.role().kind()]))
        .collect();
    assert_eq!(row.get("surface"), Some(&json!(surface)));
    assert_eq!(row.get("entries"), Some(&json!(entries)));
    assert_eq!(row.get("generation"), Some(&json!(session.history_generation())));
    assert_eq!(surface.len(), session.history().len());
}

async fn check(row: Value) -> Test {
    let requests = Arc::new(AtomicUsize::default());
    let settings = row.get("historyLimits").ok_or("options")?.clone();
    let limits: HistoryLimits = serde_json::from_value(settings)?;
    let mut session = match open(limits, requests.clone()) {
        Ok(session) => session,
        Err(Error::Config { message }) => {
            assert_eq!(row.get("rejected"), Some(&json!(message)));
            return Ok(());
        }
        Err(other) => return Err(other.into()),
    };
    let mut replies = Vec::new();
    let mut events = Vec::new();
    for input in ["hi", "more"] {
        match run(&mut session, input, &mut events).await {
            Ok(answer) => replies.push(answer),
            Err(Error::Limit { message, .. }) => {
                replies.push(json!({"error":message}));
                break;
            }
            Err(other) => return Err(other.into()),
        }
    }
    assert_eq!(row.get("replies"), Some(&json!(replies)));
    assert_eq!(row.get("requests"), Some(&json!(requests.load(Ordering::SeqCst))));
    journal(&session, &row);
    assert_eq!(row.get("events"), Some(&json!(events)));
    Ok(())
}

#[tokio::test]
async fn history_capacity_rejections_and_committed_surface_match_the_reference() -> Test {
    for row in serde_json::from_str::<Vec<Value>>(include_str!("history.json"))? {
        check(row).await?;
    }
    Ok(())
}
