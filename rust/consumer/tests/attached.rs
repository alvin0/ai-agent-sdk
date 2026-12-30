//! An unfinished tool pair is repaired for a model request, never in the durable journal.
use ai_agent_sdk::{
    Agent, Chunk, ContentBlock, Error, Finish, History, HistoryEvent, HistoryWrite, Message, ModelRequest, ToolResult,
    model_stream, normalize_tool_pairing,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test = Result<(), Box<dyn std::error::Error>>;

fn result(key: &str) -> Result<HistoryWrite, Error> {
    HistoryWrite::tool_result(key, key, "lookup", ToolResult::text("found")?)
}

fn journal() -> Result<History, Error> {
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("goal", "remember"))?;
    let calls = ["a", "b"].map(|id| ContentBlock::tool_call(id, "lookup", json!({})));
    let message = Message::assistant("asks", "p", "gpt-6-luna", calls);
    history.append(HistoryWrite::assistant(message))?;
    for id in ["a", "b"] {
        history.append(HistoryWrite::tool_call(id, "lookup", "{}"))?;
    }
    history.append(result("b")?)?;
    Ok(history)
}

fn describe<'a>(messages: impl IntoIterator<Item = &'a Arc<Message>>) -> Value {
    Value::Array(
        messages
            .into_iter()
            .map(|m| json!([m.role().kind(), m.content]))
            .collect(),
    )
}

fn check_orphan(history: &History, fixture: &Value) -> Test {
    let mut orphan = History::new(Default::default())?;
    orphan.append(result("a")?)?;
    let messages: Vec<_> = orphan.messages().chain(history.messages()).cloned().collect();
    let fixed = normalize_tool_pairing(&messages)?;
    assert_eq!(fixture.get("corrected"), Some(&describe(&fixed)));
    assert_eq!(fixture.get("raw"), Some(&describe(history.messages())));
    Ok(())
}

#[tokio::test]
async fn supplied_history_is_paired_only_for_the_model() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("attached.json"))?;
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();
    let history = journal()?;
    check_orphan(&history, &fixture)?;
    let mut session = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("x")
        .compaction(None)
        .build()?
        .session()
        .model_provider("p", move |request: ModelRequest| {
            captured
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(describe(request.messages.iter()));
            model_stream([
                Chunk::text_end(0, "ok"),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .open_with_history(history)?;
    let reply = session.run("next").await?;
    assert_eq!(fixture.get("text"), Some(&json!(reply.text)));
    assert_eq!(
        fixture.get("requests"),
        Some(&json!(*requests.lock().map_err(|_| "requests")?))
    );
    let history = session.into_history();
    let reply = history.entries().next_back().ok_or("empty journal")?.event();
    let HistoryEvent::Assistant { message, usage, .. } = reply else {
        return Err("expected assistant".into());
    };
    assert!(Arc::ptr_eq(
        &message,
        history.messages().next_back().ok_or("empty projection")?
    ));
    assert_eq!(usage.and_then(|b| b.input_tokens), Some(5));
    let entries: Vec<_> = history.entries().map(|row| json!([row.seq, row.kind()])).collect();
    assert_eq!(fixture.get("entries"), Some(&json!(entries)));
    assert_eq!(fixture.get("visible"), Some(&describe(history.messages())));
    Ok(())
}
