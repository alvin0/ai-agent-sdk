//! Scenario 7. Save one conversation and resume it with new host resources.
mod common;

use ai_agent_sdk::{Agent, Error, ModelRequest, Role, SessionBuilder, SessionSnapshot};
use common::{QUESTION, Test, answer, helper, request_view};

fn conversation(agent: &Agent) -> SessionBuilder {
    agent
        .session()
        .model_provider("mock", |_| futures_util::stream::iter(answer().into_iter().map(Ok)))
}

#[tokio::test]
async fn checkpoint_round_trip_uses_the_rebound_provider() -> Test {
    let agent = helper().build()?;
    let mut original = conversation(&agent).open()?;
    original.run(QUESTION).await?;
    let snapshot = original.snapshot()?;
    assert_eq!(snapshot.agent_id(), "helper");
    let persisted = serde_json::to_string(&snapshot)?;
    let saved: SessionSnapshot = serde_json::from_str(&persisted)?;
    let mut restored = agent
        .session()
        .model_provider("mock", |request: ModelRequest| {
            assert!(request.messages.iter().any(|message| message.role() == Role::Assistant));
            let view = request_view(request).to_string();
            assert!(view.contains(QUESTION));
            assert!(view.contains("21 C"));
            assert!(view.contains("Tomorrow?"));
            futures_util::stream::iter(answer().into_iter().map(Ok))
        })
        .restore(saved)?;
    assert!(restored.last_report().is_none());
    assert_eq!(
        serde_json::to_value(restored.snapshot()?)?,
        serde_json::to_value(&snapshot)?
    );
    let count = original.history().len();
    assert_eq!(count, restored.history().len());
    assert_eq!(restored.run("Tomorrow?").await?.text, "21 C");
    assert!(restored.history().len() > count);
    assert_eq!(original.history().len(), count);
    assert_eq!(conversation(&agent).restore(snapshot)?.history().len(), count);
    Ok(())
}

#[tokio::test]
async fn a_snapshot_cannot_cross_agents_or_silently_discard_memory() -> Test {
    let agent = helper().memory(true).build()?;
    let other = Agent::builder("other")
        .model("mock", "m-1")
        .instructions("Help.")
        .build()?;
    let mut session = conversation(&agent).open()?;
    session.run(QUESTION).await?;
    let saved = session.snapshot()?;
    assert!(matches!(
        conversation(&other).restore(saved.clone()),
        Err(Error::Config { .. })
    ));
    assert!(matches!(
        conversation(&agent).memory(false).restore(saved.clone()),
        Err(Error::Config { .. })
    ));
    let mut damaged = serde_json::to_value(saved)?;
    let sequence = damaged
        .pointer_mut("/history/entries/0/seq")
        .ok_or_else(|| std::io::Error::other("no first row"))?;
    *sequence = 0_u64.into();
    let saved: SessionSnapshot = serde_json::from_value(damaged)?;
    assert!(matches!(conversation(&agent).restore(saved), Err(Error::Config { .. })));
    Ok(())
}

#[derive(Clone, Default)]
struct Notebook(std::sync::Arc<std::sync::Mutex<Option<ai_agent_sdk::StoredMemory>>>);

impl ai_agent_sdk::MemoryStore for Notebook {
    fn load(&self, key: String, max_items: usize) -> ai_agent_sdk::StoreFuture<'_, Option<ai_agent_sdk::StoredMemory>> {
        Box::pin(async move {
            assert_eq!(key, "project");
            assert!(max_items > 0);
            Ok(self.0.lock().map_err(|_| Error::host("lock"))?.clone())
        })
    }
    fn commit(&self, key: String, input: ai_agent_sdk::MemoryWrite) -> ai_agent_sdk::StoreFuture<'_, String> {
        Box::pin(async move {
            assert_eq!(key, "project");
            let mut memory = self.0.lock().map_err(|_| Error::host("lock"))?;
            let old = memory.as_ref().map(|item| item.revision.clone());
            assert_eq!(old, input.expected_revision);
            let revision = if old.is_some() { "second" } else { "first" }.to_string();
            *memory = Some(ai_agent_sdk::StoredMemory {
                snapshot: input.snapshot,
                revision: revision.clone(),
            });
            Ok(revision)
        })
    }
}

#[tokio::test]
async fn two_sessions_share_the_revision_and_the_persisted_task_memory() -> Test {
    let agent = helper().memory(true).build()?;
    let notebook = Notebook::default();
    let config = || ai_agent_sdk::StoreOptions {
        key: "project".into(),
        required: true,
        timeout: Some(std::time::Duration::from_secs(2)),
    };
    for (question, expected) in [(QUESTION, "first"), ("Tomorrow?", "second")] {
        let mut session = conversation(&agent).memory_store(config(), notebook.clone()).open()?;
        assert_eq!(session.run(question).await?.text, "21 C");
        let stored = notebook
            .0
            .lock()
            .map_err(|_| Error::host("lock"))?
            .clone()
            .ok_or("missing memory")?;
        assert_eq!(stored.revision, expected);
        assert_eq!(
            serde_json::to_value(stored.snapshot)?,
            serde_json::to_value(session.snapshot()?)?
                .get("memory")
                .ok_or("no memory")?
                .clone()
        );
    }
    assert!(
        conversation(&agent)
            .memory(false)
            .memory_store(config(), notebook)
            .open()
            .is_err()
    );
    Ok(())
}

struct Unavailable(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl ai_agent_sdk::MemoryStore for Unavailable {
    fn load(&self, _key: String, _limit: usize) -> ai_agent_sdk::StoreFuture<'_, Option<ai_agent_sdk::StoredMemory>> {
        Box::pin(std::future::pending())
    }
    fn commit(&self, _key: String, _input: ai_agent_sdk::MemoryWrite) -> ai_agent_sdk::StoreFuture<'_, String> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async { Err(Error::host("write after load timeout")) })
    }
}

#[tokio::test(start_paused = true)]
async fn expired_load_never_acquires_a_write_revision() -> Test {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let agent = helper().memory(true).build()?;
    for required in [true, false] {
        let writes = Arc::new(AtomicUsize::new(0));
        let options = ai_agent_sdk::StoreOptions {
            key: "project".into(),
            required,
            timeout: Some(std::time::Duration::from_millis(8)),
        };
        let mut session = conversation(&agent)
            .memory_store(options, Unavailable(writes.clone()))
            .open()?;
        let result = session.run(QUESTION).await;
        if required {
            assert!(result.is_err());
        } else {
            assert_eq!(result?.text, "21 C");
        }
        assert_eq!(writes.load(Ordering::SeqCst), 0);
    }
    Ok(())
}

#[tokio::test]
async fn compacted_conversation_restores_the_checkpoint_and_retained_turns() -> Test {
    let agent = helper().memory(false).build()?;
    let mut session = conversation(&agent).open()?;
    let limit = std::time::Duration::from_secs(2);
    assert!(session.compact(limit).await?.is_none());
    for index in 0..4 {
        session
            .run(format!("Prior request {index} {}", "word ".repeat(400)))
            .await?;
    }
    let prior = session.history().len();
    let checkpoint = session.compact(limit).await?.ok_or("no checkpoint")?;
    assert_eq!(checkpoint.summary, "21 C");
    assert!(checkpoint.replaced > 1);
    let restored = conversation(&agent).restore(session.snapshot()?)?;
    assert_eq!(restored.history().len(), prior - checkpoint.replaced + 1);
    assert_eq!(restored.history().len(), session.history().len());
    assert!(serde_json::to_string(restored.history())?.contains("compacted-summary"));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn interrupted_summary_releases_the_session_and_keeps_the_journal() -> Test {
    use futures_util::{StreamExt, stream};
    let agent = helper().memory(false).build()?;
    let mut session = agent
        .session()
        .model_provider("mock", |request: ModelRequest| {
            if request.output_format.is_some() {
                stream::pending().left_stream()
            } else {
                stream::iter(answer().into_iter().map(Ok)).right_stream()
            }
        })
        .open()?;
    for index in 0..4 {
        session.run(format!("Request {index} {}", "word ".repeat(400))).await?;
    }
    let prior = serde_json::to_value(session.history())?;
    let summary = session.compact(std::time::Duration::from_millis(10)).await;
    assert!(matches!(summary, Err(Error::Limit { .. })));
    assert_eq!(serde_json::to_value(session.history())?, prior);
    assert_eq!(session.run("Again?").await?.text, "21 C");
    Ok(())
}
