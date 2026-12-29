//! Application-level model failover using only public SDK types.
use ai_agent_sdk::{Agent, Chunk, Error, Event, Finish, ModelRequest, Runtime, model_stream, tool};
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

type Test = Result<(), Box<dyn std::error::Error>>;

#[tokio::test]
async fn switches_without_copying_history_and_shares_the_cooldown() -> Test {
    let original = Arc::new(OnceLock::<ModelRequest>::new());
    let calls = Arc::new(AtomicUsize::default());
    let primary = original.clone();
    let fallback = original.clone();
    let seen = calls.clone();
    let runtime = Runtime::builder()
        .failover("pool", [("first", "a"), ("second", "b")])
        .model_provider("first", move |input: ModelRequest| {
            assert_eq!((&*input.provider, &*input.model), ("first", "a"));
            assert!(primary.set(input).is_ok());
            model_stream([])
        })
        .model_provider("second", move |input: ModelRequest| {
            assert_eq!((&*input.provider, &*input.model), ("second", "b"));
            if seen.fetch_add(1, Ordering::SeqCst) == 0 {
                assert!(fallback.get().is_some_and(|first| {
                    assert!(!input.messages.is_empty());
                    assert_eq!(input.tools.len(), 1);
                    assert!(Arc::ptr_eq(&first.tools, &input.tools));
                    assert!(
                        first
                            .messages
                            .iter()
                            .zip(input.messages.iter())
                            .all(|(a, b)| Arc::ptr_eq(a, b))
                    );
                    std::ptr::eq(&*first.messages, &*input.messages)
                }));
            }
            model_stream([
                Chunk::text_end(0, "ok"),
                Chunk::usage(3, 1),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .build()?;
    for id in ["a", "b"] {
        let unused = tool(
            "noop",
            "test",
            serde_json::json!({"type":"object"}),
            |_: serde_json::Value, _| async { Ok(serde_json::Value::Null) },
        );
        let agent = Agent::builder(id).model("pool", "auto").tool(unused).build()?;
        let mut session = runtime.session(&agent).open()?;
        assert_eq!(session.run("message").await?.text, "ok");
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(runtime.usage().tokens.total_tokens, Some(8));
    assert_eq!(runtime.usage().runs, 2);
    assert_eq!(runtime.close(Duration::ZERO).await.active_at_close, 0);
    Ok(())
}

#[test]
fn rejects_unresolved_empty_or_conflicting_groups() {
    let builder = || Runtime::builder().model_provider("existing", |_: ModelRequest| model_stream([]));
    assert!(builder().failover("group", [("missing", "m")]).build().is_err());
    assert!(builder().failover("existing", [("existing", "m")]).build().is_err());
    assert!(builder().failover("group", [("existing", " ")]).build().is_err());
    assert!(builder().failover::<&str, &str>("group", []).build().is_err());
}

#[tokio::test]
async fn an_aborted_stream_after_usage_stays_billed_to_one_model() -> Test {
    let attempts = Arc::new(AtomicUsize::default());
    let fallback = attempts.clone();
    let runtime = Runtime::builder()
        .model_provider("interrupted", |_: ModelRequest| {
            model_stream([
                Chunk::text_start(0),
                Chunk::delta(0, "visible"),
                Chunk::text_end(0, "visible"),
                Chunk::usage(3, 2),
                Chunk::Finish(Finish::Aborted),
            ])
        })
        .model_provider("spare", move |_: ModelRequest| {
            fallback.fetch_add(1, Ordering::SeqCst);
            model_stream([
                Chunk::text_end(0, "late"),
                Chunk::usage(8, 1),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .failover("pool", [("interrupted", "a"), ("spare", "b")])
        .build()?;
    let agent = Agent::builder("agent").model("pool", "auto").build()?;
    let mut session = runtime.session(&agent).open()?;
    let mut reader = session.stream("hello");
    let mut seen = String::new();
    while let Some(Ok(event)) = reader.next().await {
        if let Event::TextDelta { text, .. } = event {
            seen.push_str(&text);
        }
    }
    assert_eq!(seen, "visible");
    assert!(matches!(reader.finish().await, Err(Error::Cancelled { .. })));
    assert_eq!(attempts.load(Ordering::SeqCst), 0);
    let report = session.last_report().ok_or("missing usage report")?;
    assert_eq!(report.model_calls, 1);
    assert_eq!(report.usage.total_tokens, Some(5));
    assert_eq!(runtime.usage().tokens.total_tokens, Some(5));
    assert_eq!(runtime.usage().runs, 1);
    Ok(())
}
