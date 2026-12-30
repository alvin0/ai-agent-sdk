//! Observe ownership and cancellation while an archive callback is outstanding.
use ai_agent_sdk::{
    Cancel, ContextMilestone, ContextOptimizer, Error, History, HistoryWrite, Message, spill::MemorySpillStore,
};
use futures_util::FutureExt;
use serde_json::{Value, json};
use std::{
    future::pending,
    sync::{Arc, OnceLock},
    time::Duration,
};

fn history(pin: &str) -> Result<History, Error> {
    let mut result = History::new(Default::default())?;
    result.append(HistoryWrite::user(pin, "pin"))?;
    result.append(HistoryWrite::user("data", "record".repeat(500)))?;
    result.append(HistoryWrite::user("last", "last"))?;
    Ok(result)
}

fn controller(seen: Arc<OnceLock<Cancel>>) -> Result<ContextOptimizer, Error> {
    let store = MemorySpillStore::new(Default::default())?;
    let owner = ContextOptimizer::new(store, Default::default())?.archive(move |request| {
        let _ = seen.set(request.cancel);
        pending()
    });
    owner.complete_milestone(ContextMilestone {
        id: "one".into(),
        through_seq: 2,
        summary: "done".into(),
        remaining_turns: 3,
        compaction_cost: 0.0,
        history_token_cost: None,
    })?;
    Ok(owner)
}

fn answer(result: Result<Vec<Arc<Message>>, Error>) -> Result<Value, Error> {
    match result {
        Ok(messages) => Ok(json!(messages.len())),
        Err(Error::Config { message } | Error::Cancelled { reason: message }) => Ok(json!(message)),
        Err(error) => Err(error),
    }
}

async fn request(owner: &ContextOptimizer, journal: &History, signal: Cancel) -> Result<Value, Error> {
    let messages: Vec<_> = journal.messages().cloned().collect();
    answer(owner.prepare(journal, &messages, signal).await)
}

async fn run(dispose: bool) -> Result<Value, Box<dyn std::error::Error>> {
    let journal = history("pin")?;
    let seen = Arc::new(OnceLock::new());
    let owner = controller(seen.clone())?;
    let caller = Cancel::new();
    let mut pending = Box::pin(request(&owner, &journal, caller.clone()));
    assert!(pending.as_mut().now_or_never().is_none());
    let signal = seen.get().ok_or("archive was not started")?;
    let concurrent = request(&owner, &journal, Cancel::new()).await?;
    if dispose {
        owner.dispose();
    } else {
        caller.cancel("cancelled by caller");
    }
    let result = tokio::time::timeout(Duration::from_secs(1), pending).await??;
    let aborted = signal.reason().is_some();
    let again = request(&owner, &journal, Cancel::new()).await?;
    let different = request(&owner, &history("different")?, Cancel::new()).await?;
    owner.dispose();
    Ok(json!({"concurrent":concurrent,"result":result,"aborted":aborted,
              "again":again,"different":different,"metrics":owner.metrics()}))
}

#[tokio::test]
async fn abort_and_dispose_while_archiving_match_the_reference() -> Result<(), Box<dyn std::error::Error>> {
    let expected: Value = serde_json::from_str(include_str!("lifetime.json"))?;
    assert_eq!(json!([run(false).await?, run(true).await?]), expected);
    Ok(())
}

#[tokio::test]
async fn dropping_the_prepare_future_releases_the_controller() -> Result<(), Box<dyn std::error::Error>> {
    let journal = history("pin")?;
    let seen = Arc::new(OnceLock::new());
    let owner = controller(seen.clone())?;
    assert!(request(&owner, &journal, Cancel::new()).now_or_never().is_none());
    assert!(seen.get().and_then(Cancel::reason).is_some());
    assert_eq!(request(&owner, &journal, Cancel::new()).await?, json!(3));
    Ok(())
}
