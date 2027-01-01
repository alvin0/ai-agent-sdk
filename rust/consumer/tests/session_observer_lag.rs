//! Bounded run observers retain later deliveries after one timeout.
use ai_agent_sdk::{Agent, Chunk, Error, Event, Finish, ModelRequest, model_stream};
use serde_json::Value;
use std::time::Duration;
use tokio::time::Instant;

type Test = Result<(), Box<dyn std::error::Error>>;

#[tokio::test(start_paused = true)]
async fn a_slow_observer_only_spends_its_own_timeout() -> Test {
    let reference: Vec<Value> = serde_json::from_str(include_str!("session_observer_lag.json"))?;
    for row in reference
        .iter()
        .filter(|row| row.get("stream") == Some(&Value::Bool(false)))
    {
        let end = row.get("end").ok_or("missing result")?;
        if end.get("error").is_some() {
            continue;
        }
        let mode = row.get("mode").and_then(Value::as_str).ok_or("mode")?;
        let (notices, answer, elapsed) = run(mode).await?;
        let expected = row.get("notices").and_then(Value::as_array).ok_or("events")?;
        let names = expected
            .iter()
            .filter_map(|event| event.get(0).and_then(Value::as_str))
            .collect::<Vec<_>>();
        assert_eq!(notices, names, "{mode}");
        assert_eq!(Some(answer.as_str()), end.get("text").and_then(Value::as_str));
        let ms = end.get("at").and_then(Value::as_u64).ok_or("duration")?;
        assert_eq!(elapsed, Duration::from_millis(ms));
    }
    Ok(())
}

async fn run(mode: &str) -> Result<(Vec<&'static str>, String, Duration), Error> {
    let agent = Agent::builder("observer-timeout")
        .model("offline", "gpt-6-luna")
        .instructions("Answer the work request.")
        .compaction(None)
        .build()?;
    let mut session = agent
        .session()
        .model_provider("offline", |_: ModelRequest| {
            model_stream([Chunk::delta(0, "Complete."), Chunk::Finish(Finish::Stop)])
        })
        .open()?;
    let mut notices = Vec::new();
    let start = Instant::now();
    let reply = session
        .stream("Report.")
        .on_event(Some(Duration::from_millis(10)), |event: Event| {
            notices.push(event.kind());
            handle(mode, notices.len())
        })
        .await?;
    Ok((notices, reply.text, start.elapsed()))
}

async fn handle(mode: &str, count: usize) -> Result<(), Error> {
    if mode == "never" {
        std::future::pending::<()>().await
    }
    if mode == "slow" || count == 1 {
        tokio::time::sleep(Duration::from_millis(30)).await
    }
    if mode == "errors" && matches!(count, 2 | 3) {
        return Err(Error::host("delivery failed"));
    }
    Ok(())
}
