//! Public-only runtime scenarios. No host shim, wire packets, or JavaScript engine.
use ai_agent_sdk::{
    Agent, Chunk, EmbeddingProvider, Error, Finish, ModelRequest, Purpose, Runtime,
    embedding::{BatchResult, EmbeddingBatch, EmbeddingError, ProviderError, Vector},
    model_stream,
    runtime::{ObservationEvent, ObservationPhase},
    tool,
};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};
use tokio::sync::Notify;

type Test = Result<(), Box<dyn std::error::Error>>;

fn agent(name: &str) -> Result<Agent, Error> {
    Agent::builder(name).model("local", name).build()
}

struct Vectors(Arc<AtomicUsize>);

impl EmbeddingProvider for Vectors {
    async fn embed_batch(&self, batch: EmbeddingBatch) -> Result<BatchResult, ProviderError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        let vectors = batch
            .items
            .into_iter()
            .map(|item| Vector::new(item.index, vec![1.0]))
            .collect();
        Ok(BatchResult {
            vectors,
            ..BatchResult::default()
        })
    }
}

#[tokio::test]
async fn shares_providers_and_adds_only_known_usage() -> Test {
    let models = Arc::new(AtomicUsize::default());
    let embeddings = Arc::new(AtomicUsize::default());
    let seen = models.clone();
    let runtime = Runtime::builder()
        .model_provider("local", move |request: ModelRequest| {
            seen.fetch_add(1, Ordering::Relaxed);
            let name = request.model;
            let usage = if name == "one" {
                Chunk::usage(3, 2)
            } else {
                Chunk::text_start(0)
            };
            model_stream([usage, Chunk::text_end(0, name), Chunk::Finish(Finish::Stop)])
        })
        .embedding_provider("local", Vectors(embeddings.clone()))
        .build()?;
    for name in ["one", "two", "one"] {
        let mut session = runtime.session(&agent(name)?).open()?;
        assert_eq!(session.run("message").await?.text, name);
        assert!(!session.history().is_empty());
        let handle = runtime.embedding_model("local", name)?;
        let vector = handle.embed("document", Purpose::RetrievalDocument).await?;
        assert_eq!(vector.values, [1.0]);
    }
    assert_eq!(models.load(Ordering::Relaxed), 3);
    assert_eq!(embeddings.load(Ordering::Relaxed), 3);
    let totals = runtime.usage();
    assert_eq!((totals.runs, totals.incomplete_runs), (3, 1));
    assert_eq!(
        (
            totals.tokens.input_tokens,
            totals.tokens.output_tokens,
            totals.tokens.total_tokens
        ),
        (Some(6), Some(4), Some(10))
    );
    assert_eq!(runtime.close(Duration::ZERO).await.active_at_close, 0);
    Ok(())
}

#[test]
fn rejects_duplicate_and_missing_routes() -> Test {
    let model = |_: ModelRequest| model_stream([Chunk::Finish(Finish::Stop)]);
    let builder = Runtime::builder().model_provider("a", model).model_provider("a", model);
    assert!(matches!(builder.build(), Err(Error::Config { .. })));
    assert!(Runtime::builder().model_provider(" ", model).build().is_err());
    let runtime = Runtime::builder().build()?;
    assert!(runtime.session(&agent("test")?).open().is_err());
    assert!(runtime.embedding_model("local", "test").is_err());
    Ok(())
}

#[tokio::test]
async fn isolates_blocked_and_failing_observers_and_preserves_span_order() -> Test {
    let (release, blocked) = mpsc::channel::<()>();
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let runtime = Runtime::builder()
        .model_provider("local", |_: ModelRequest| {
            model_stream([
                Chunk::text_end(0, "private reply"),
                Chunk::usage(7, 1),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .observer(move |_: &ObservationEvent| {
            let _ = blocked.recv_timeout(Duration::from_secs(5));
            Ok(())
        })
        .observer(move |event: &ObservationEvent| {
            let summary = (
                event.phase,
                event.sequence,
                event.correlation.run_id.clone(),
                event.data.clone(),
            );
            let _ = events.send(summary);
            Err(Error::host("offline observer"))
        })
        .build()?;
    let mut session = runtime.session(&agent("one")?).open()?;
    let response = session.run("private prompt").await?;
    let start = tokio::time::timeout(Duration::from_secs(2), received.recv())
        .await?
        .ok_or("missing start")?;
    let end = tokio::time::timeout(Duration::from_secs(2), received.recv())
        .await?
        .ok_or("missing end")?;
    drop(release);
    assert_eq!((start.0, start.1), (ObservationPhase::Start, 1));
    assert_eq!((end.0, end.1), (ObservationPhase::End, 2));
    assert_eq!(start.2, end.2);
    assert_eq!(end.2, response.report.run_id);
    assert_eq!(
        end.3.get("usage").and_then(|usage| usage.get("totalTokens")),
        Some(&json!(8))
    );
    assert!(!format!("{:?}", end.3).contains("private"));
    Ok(())
}

struct Waiting {
    started: Arc<Notify>,
    ready: Arc<Notify>,
}

impl EmbeddingProvider for Waiting {
    async fn embed_batch(&self, _: EmbeddingBatch) -> Result<BatchResult, ProviderError> {
        self.started.notify_one();
        self.ready.notified().await;
        Ok(BatchResult {
            vectors: vec![Vector::new(0, vec![1.0])],
            ..BatchResult::default()
        })
    }
}

#[tokio::test]
async fn first_close_owns_deadline_and_allows_a_clean_drain() -> Test {
    let started = Arc::new(Notify::new());
    let ready = Arc::new(Notify::new());
    let waiting = Waiting {
        started: started.clone(),
        ready: ready.clone(),
    };
    let runtime = Runtime::builder().embedding_provider("p", waiting).build()?;
    let model = runtime.embedding_model("p", "m")?;
    let work = model.embed("text", Purpose::RetrievalQuery);
    let close = async {
        started.notified().await;
        let first = runtime.close(Duration::from_secs(5));
        let second = async {
            assert!(model.embed("late", Purpose::RetrievalQuery).await.is_err());
            ready.notify_one();
            runtime.close(Duration::ZERO).await
        };
        tokio::join!(biased; first, second)
    };
    let (result, (first, second)) = tokio::join!(work, close);
    assert_eq!(result?.values, [1.0]);
    assert_eq!(first, second);
    assert_eq!((first.active_at_close, first.drained, first.aborted), (1, 1, 0));
    assert_eq!(first, runtime.close(Duration::ZERO).await);
    Ok(())
}

#[tokio::test]
async fn deadline_aborts_a_tool_and_an_embedding_and_denies_later_calls() -> Test {
    let tool_ready = Arc::new(Notify::new());
    let start = tool_ready.clone();
    let plugin = tool("wait", "Test", json!({"type":"object"}), move |_: Value, _| {
        start.notify_one();
        std::future::pending::<Result<Value, Error>>()
    });
    let agent = Agent::builder("test").model("local", "m").tool(plugin).build()?;
    let started = Arc::new(Notify::new());
    let waiting = Waiting {
        started: started.clone(),
        ready: Arc::default(),
    };
    let runtime = Runtime::builder()
        .model_provider("local", |_: ModelRequest| {
            model_stream([
                Chunk::tool_call(0, "id", "wait", json!({})),
                Chunk::usage(2, 1),
                Chunk::Finish(Finish::ToolCalls),
            ])
        })
        .embedding_provider("local", waiting)
        .build()?;
    let mut session = runtime.session(&agent).open()?;
    let model = runtime.embedding_model("local", "m")?;
    let stop = async {
        tokio::join!(tool_ready.notified(), started.notified());
        runtime.close(Duration::ZERO).await
    };
    let (result, embedding, closed) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(
            session.run("please wait"),
            model.embed("q", Purpose::RetrievalQuery),
            stop
        )
    })
    .await?;
    assert!(matches!(result, Err(Error::Cancelled { .. })));
    assert!(matches!(embedding, Err(EmbeddingError::Cancelled(_))));
    assert_eq!((closed.active_at_close, closed.aborted, closed.drained), (2, 2, 0));
    let report = session.last_report().ok_or("missing report")?;
    assert_eq!(runtime.usage().tokens.total_tokens, report.usage.total_tokens);
    assert_eq!(runtime.usage().runs, 1);
    assert!(runtime.session(&agent).open().is_err());
    assert!(session.run("denied").await.is_err());
    assert_eq!(runtime.usage().runs, 1);
    Ok(())
}

#[tokio::test]
async fn dropping_a_turn_publishes_one_report_and_releases_admission() -> Test {
    let started = Arc::new(Notify::new());
    let ready = started.clone();
    let plugin = tool("wait", "Test", json!({"type":"object"}), move |_: Value, _| {
        ready.notify_one();
        std::future::pending::<Result<Value, Error>>()
    });
    let agent = Agent::builder("test").model("local", "m").tool(plugin).build()?;
    let runtime = Runtime::builder()
        .model_provider("local", |_: ModelRequest| {
            model_stream([
                Chunk::tool_call(0, "id", "wait", json!({})),
                Chunk::usage(2, 1),
                Chunk::Finish(Finish::ToolCalls),
            ])
        })
        .build()?;
    let mut session = runtime.session(&agent).open()?;
    tokio::select! {
        result = session.run("test") => return Err(format!("premature settlement: {result:?}").into()),
        () = started.notified() => (),
    }
    assert_eq!(runtime.usage().runs, 1);
    assert_eq!(runtime.usage().tokens.total_tokens, Some(3));
    assert_eq!(runtime.close(Duration::ZERO).await.active_at_close, 0);
    Ok(())
}

#[tokio::test]
async fn dropping_the_first_waiter_cannot_strand_shutdown() -> Test {
    let started = Arc::new(Notify::new());
    let waiting = Waiting {
        started: started.clone(),
        ready: Arc::default(),
    };
    let runtime = Runtime::builder().embedding_provider("p", waiting).build()?;
    let model = runtime.embedding_model("p", "m")?;
    let close = async {
        started.notified().await;
        tokio::select! {
            biased;
            _ = runtime.close(Duration::from_millis(10)) => return Err("closed before waiting".into()),
            () = std::future::ready(()) => (),
        }
        let report = tokio::time::timeout(Duration::from_secs(2), runtime.close(Duration::from_secs(60))).await?;
        assert_eq!(report.aborted, 1);
        Test::Ok(())
    };
    let (result, done) = tokio::join!(model.embed("test", Purpose::RetrievalQuery), close);
    done?;
    assert!(matches!(result, Err(EmbeddingError::Cancelled(_))));
    Ok(())
}

#[tokio::test]
async fn a_second_turn_on_the_same_session_counts_once() -> Test {
    let runtime = Runtime::builder()
        .model_provider("local", |_: ModelRequest| {
            model_stream([
                Chunk::text_end(0, "ok"),
                Chunk::usage(3, 1),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .build()?;
    let mut session = runtime.session(&agent("chat")?).open()?;
    let first = session.run("start").await?;
    let second = session.run("follow up").await?;
    assert_ne!(first.report.run_id, second.report.run_id);
    assert_eq!(runtime.usage().tokens.total_tokens, Some(8));
    assert_eq!(runtime.usage().runs, 2);
    Ok(())
}

#[tokio::test]
async fn closing_releases_an_idle_observer_even_if_session_handles_survive() -> Test {
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let runtime = Runtime::builder()
        .model_provider("local", |_: ModelRequest| model_stream([Chunk::Finish(Finish::Stop)]))
        .observer(move |event: &ObservationEvent| {
            let _ = sender.send(event.phase);
            Ok(())
        })
        .build()?;
    let mut session = runtime.session(&agent("chat")?).open()?;
    runtime.close(Duration::ZERO).await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(2), receiver.recv()).await?,
        None
    );
    assert!(session.run("late").await.is_err());
    Ok(())
}

#[tokio::test]
async fn two_named_routes_select_distinct_providers() -> Test {
    let runtime = Runtime::builder()
        .model_provider("local", |_: ModelRequest| {
            model_stream([Chunk::text_end(0, "first"), Chunk::Finish(Finish::Stop)])
        })
        .model_provider("other", |_: ModelRequest| {
            model_stream([Chunk::text_end(0, "second"), Chunk::Finish(Finish::Stop)])
        })
        .build()?;
    let other = Agent::builder("second").model("other", "chat").build()?;
    let mut a = runtime.session(&agent("first")?).open()?;
    let mut b = runtime.clone().session(&other).open()?;
    let (first, second) = tokio::join!(a.run("q"), b.run("q"));
    assert_eq!(first?.text, "first");
    assert_eq!(second?.text, "second");
    assert_eq!(runtime.usage().runs, 2);
    Ok(())
}

#[test]
fn duplicate_embedding_routes_do_not_start_observer_workers() {
    let (sender, receiver) = mpsc::channel::<()>();
    let result = Runtime::builder()
        .observer(move |_: &ObservationEvent| {
            let _ = sender.send(());
            Ok(())
        })
        .embedding_provider("p", Vectors(Arc::default()))
        .embedding_provider("p", Vectors(Arc::default()))
        .build();
    assert!(matches!(result, Err(Error::Config { .. })));
    assert_eq!(receiver.try_recv(), Err(mpsc::TryRecvError::Disconnected));
}

#[path = "runtime/observers.rs"]
mod observers;
