//! Late failures belong to their original handler.
use ai_agent_sdk::{Agent, Chunk, Finish, Hook, HookEvent, ModelRequest, model_stream};
use std::{sync::Arc, time::Duration};
use tokio::{sync::Notify, time::timeout};

#[tokio::test]
async fn unwinding_handler_does_not_fail_a_later_request() -> Result<(), Box<dyn std::error::Error>> {
    let release = Arc::new(Notify::new());
    let gate = release.clone();
    let (signal, mut receive) = tokio::sync::mpsc::unbounded_channel();
    let mut session = Agent::builder("test")
        .model("p", "mock")
        .build()?
        .session()
        .model_provider("p", |_: ModelRequest| {
            model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
        })
        .lifecycle_hook(Hook::new(HookEvent::SessionStart).background(true), move |input| {
            let gate = gate.clone();
            let _ = signal.send(input.cancel);
            async move {
                gate.notified().await;
                std::panic::resume_unwind(Box::new("background hook failed"))
            }
        })
        .open()?;
    assert_eq!(session.run("first").await?.text, "ok");
    let live = receive.try_recv()?;
    assert!(live.reason().is_none());
    release.notify_one();
    timeout(Duration::from_secs(3), live.cancelled()).await?;
    tokio::task::yield_now().await;
    assert_eq!(session.run("second").await?.text, "ok");
    Ok(())
}
