//! One in-progress line may outlive a search, even at runtime shutdown.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, Limits, ModelRequest,
    spill::{MemorySpillStore, SPILL_TOOL_NAME, SpillContext, SpillStore},
};
use serde_json::json;
use std::{sync::mpsc, time::Duration};

async fn expensive_search() -> Result<(), Error> {
    let store = MemorySpillStore::new(Default::default())?;
    let context = SpillContext {
        tool_name: "dump".into(),
        call_id: "a".into(),
    };
    let record = store.save("a".repeat(32) + "!", context).await?;
    let limits = Limits {
        timeout: Some(Duration::from_millis(200)),
        ..Default::default()
    };
    let mut session = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .memory(false)
        .limits(limits)
        .build()?
        .session()
        .spill_store(store)
        .model_provider("p", move |_: ModelRequest| {
            let args = json!({"locator":record.locator,"pattern":"(a+)+$"});
            futures_util::stream::iter([
                Ok(Chunk::tool_call(0, "read", SPILL_TOOL_NAME, args)),
                Ok(Chunk::usage(5, 2)),
                Ok(Chunk::Finish(Finish::ToolCalls)),
            ])
        })
        .open()?;
    let result = session.run("search").await;
    assert!(matches!(result, Err(Error::Limit { code, .. }) if code == "RUN_TIMEOUT"));
    Ok(())
}

#[test]
fn both_run_and_runtime_end_during_a_single_match() -> Result<(), Box<dyn std::error::Error>> {
    let (send, receive) = mpsc::channel();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build()?;
    let owner = std::thread::spawn(move || {
        let result = runtime.block_on(expensive_search());
        let _ = send.send(result);
        drop(runtime);
        let _ = send.send(Ok(()));
    });
    receive
        .recv_timeout(Duration::from_secs(3))
        .map_err(|_| "run stalled")??;
    receive
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| "runtime drop stalled")??;
    owner.join().map_err(|_| "owner failed")?;
    Ok(())
}
