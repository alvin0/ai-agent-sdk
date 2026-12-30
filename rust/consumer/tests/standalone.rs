//! Recorded public calls to the standalone compactor with and without pinned context.
use ai_agent_sdk::{
    Agent, COMPACTION_INSTRUCTION, Chunk, Compacted, Compaction, CompactionDecision, ContextCompactor, Error, Finish,
    History, HistoryWrite, Message, ModelRequest, model_stream, select_compactable_prefix,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Clone, Default)]
struct Trace {
    events: Arc<Mutex<Vec<String>>>,
    requests: Arc<Mutex<Vec<Value>>>,
}

impl Trace {
    fn log(&self, name: &str) {
        self.events
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .push(name.to_owned());
    }

    fn respond(&self, request: ModelRequest) -> [Chunk; 3] {
        self.log("summary");
        let messages: Vec<_> = request
            .messages
            .iter()
            .map(|message| {
                json!({
                  "role":message.role().kind(),"content":message.content
                })
            })
            .collect();
        let recorded = json!({"system":request.system,"maxTokens":request.max_tokens,"messages":messages});
        self.requests
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .push(recorded);
        [
            Chunk::text_end(0, "Keep the original goal."),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ]
    }
}

fn new_compactor(trace: Trace, block: bool, custom: bool) -> Result<ContextCompactor, Error> {
    let pre = trace.clone();
    let post = trace.clone();
    let policy = Compaction {
        max_input_tokens: Some(500),
        retain_tokens: Some(10),
        max_overflow_retries: 1,
        compaction_retries: 0,
        ..Default::default()
    };
    let compactor = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("Keep constraints.")
        .memory(false)
        .compaction(Some(policy))
        .build()?
        .session()
        .model_provider("p", move |request: ModelRequest| model_stream(trace.respond(request)))
        .context_compactor()?;
    Ok(compactor
        .before_compact(move |_| {
            pre.log("PreCompact");
            async move {
                Ok(if block {
                    CompactionDecision::Block
                } else if custom {
                    CompactionDecision::Instruct("Keep paths.".into())
                } else {
                    CompactionDecision::default()
                })
            }
        })
        .after_compact(move |_| {
            post.log("PostCompact");
            async { Ok(()) }
        }))
}

fn journal() -> Result<History, Error> {
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("a", "remember this ".repeat(200)))?;
    history.append(HistoryWrite::user("b", "again ".repeat(120)))?;
    history.append(HistoryWrite::user("c", "keep me"))?;
    Ok(history)
}

fn result(answer: Compacted) -> Value {
    assert_eq!(answer.usage.total_tokens, Some(7));
    assert!(answer.authoritative);
    json!({
        "summary":answer.summary,"trigger":answer.trigger,"shadowedSeqs":answer.shadowed_seqs,
        "estimatedTokensBefore":answer.estimated_tokens_before,"estimatedTokensAfter":answer.estimated_tokens_after,
        "thresholdTokens":answer.threshold_tokens,"estimatedNonCompactableTokens":answer.estimated_non_compactable_tokens,
        "provider":answer.provider,"model":answer.model,
        "usage":{"inputTokens":answer.usage.input_tokens,"outputTokens":answer.usage.output_tokens}
    })
}

fn selections(history: &History) -> Result<Value, Error> {
    let mut picks = Vec::new();
    for count in [0, 1, 64, 100000] {
        let rows = select_compactable_prefix(history, count)?;
        picks.push(rows.iter().map(|node| node.seq.value()).collect::<Vec<_>>());
    }
    Ok(json!(picks))
}

async fn exercise(row: &Value) -> Test {
    let mut history = journal()?;
    assert_eq!(row.get("selections"), Some(&selections(&history)?));
    let pinned = if row.get("pinned") == Some(&Value::Bool(true)) {
        vec![
            Arc::new(Message::user_text("1", "fixed one")),
            Arc::new(Message::user_text("2", "fixed two")),
        ]
    } else {
        Vec::new()
    };
    let trace = Trace::default();
    let mut compactor = new_compactor(
        trace.clone(),
        row.get("block") == Some(&Value::Bool(true)),
        row.get("custom") == Some(&Value::Bool(true)),
    )?;
    let outcome = compactor
        .compact_now(&mut history, &pinned, Duration::from_secs(5))
        .await?;
    assert_eq!(row.get("result"), Some(&json!(outcome.map(result))));
    let entries: Vec<_> = history.entries().map(|entry| entry.kind()).collect();
    let visible: Vec<_> = history.surface().map(|node| node.seq.value()).collect();
    assert_eq!(row.get("entries"), Some(&json!(entries)));
    assert_eq!(row.get("surface"), Some(&json!(visible)));
    assert_eq!(
        row.get("effects"),
        Some(&json!(*trace.events.lock().map_err(|_| "events")?))
    );
    assert_eq!(
        row.get("requests"),
        Some(&json!(*trace.requests.lock().map_err(|_| "requests")?))
    );
    Ok(())
}

#[tokio::test]
async fn pins_are_included_in_the_cost_and_summary_but_never_shadowed() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("standalone.json"))?;
    assert_eq!(fixture.get("instruction"), Some(&json!(COMPACTION_INSTRUCTION)));
    for row in fixture.get("cases").and_then(Value::as_array).ok_or("missing cases")? {
        exercise(row).await?;
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn an_unstarted_summary_never_mutates_the_journal() -> Test {
    let trace = Trace::default();
    let mut compactor = new_compactor(trace.clone(), false, false)?.before_compact(|_| std::future::pending());
    let mut history = History::new(Default::default())?;
    let timeout = Duration::from_secs(1);
    history.append(HistoryWrite::user("first", "one"))?;
    assert!(compactor.compact_now(&mut history, &[], timeout).await?.is_none());
    history.append(HistoryWrite::user("second", "two"))?;
    let answer = compactor.compact_now(&mut history, &[], timeout).await;
    assert!(matches!(answer, Err(e) if e == Error::deadline()));
    assert!(trace.events.lock().map_err(|_| "events")?.is_empty());
    assert_eq!(history.entries().count(), 2);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn drop_and_timeout_return_the_journal_and_cancel_the_summary() -> Test {
    let (tx, mut signals) = tokio::sync::mpsc::unbounded_channel();
    let mut compactor = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .memory(false)
        .build()?
        .session()
        .model_provider("p", move |request: ModelRequest| {
            let _ = tx.send(request.cancel);
            futures_util::stream::pending()
        })
        .context_compactor()?;
    let timeout = Duration::from_secs(1);
    let mut history = journal()?;
    let first = {
        let work = compactor.compact_now(&mut history, &[], timeout);
        tokio::select! {
            _ = work => return Err("summary completed early".into()),
            signal = signals.recv() => signal.ok_or("no summary request")?,
        }
    };
    assert!(first.reason().is_some());
    assert_eq!(history.entries().count(), 5);
    let answer = compactor.compact_now(&mut history, &[], timeout).await;
    assert!(matches!(answer, Err(e) if e == Error::deadline()));
    assert!(signals.try_recv()?.reason().is_some());
    assert_eq!(history.entries().count(), 7);
    assert_eq!(history.messages().count(), 3);
    assert_eq!(history.append(HistoryWrite::user("new", "still writable"))?, 8);
    Ok(())
}

#[tokio::test]
async fn a_post_hook_error_leaves_the_checkpoint_committed() -> Test {
    let mut compactor =
        new_compactor(Trace::default(), false, false)?.after_compact(|_| async { Err(Error::host("post")) });
    let mut history = journal()?;
    let result = compactor.compact_now(&mut history, &[], Duration::from_secs(1)).await;
    assert!(matches!(result, Err(e) if e == Error::host("post")));
    assert_eq!(history.entries().count(), 7);
    assert_eq!(history.surface().next().map(|node| node.seq.value()), Some(6));
    Ok(())
}
