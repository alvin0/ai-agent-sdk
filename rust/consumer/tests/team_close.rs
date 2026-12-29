//! A worker tool attempts to send from inside the poll that close cancels.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, Team, model_stream,
    team::{Delivery, Task},
    tool,
};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use tokio::time::timeout;

const LIMIT: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Sender {
    owner: OnceLock<Weak<Team>>,
    entered: tokio::sync::Notify,
    attempted: AtomicBool,
    delivered: AtomicBool,
}

impl Sender {
    async fn send(&self, gate: &Mutex<mpsc::Receiver<()>>) -> Result<Value, Error> {
        self.entered.notify_one();
        // Hold this poll until the test has polled close_worker. Its lock is
        // now held and it awaits this exact tool task's cancellation receipt.
        gate.lock()
            .map_err(|_| Error::host("broken gate"))?
            .recv_timeout(LIMIT)
            .map_err(|_| Error::host("gate timeout"))?;
        let team = self
            .owner
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| Error::host("missing team"))?;
        self.attempted.store(true, Ordering::SeqCst);
        team.send(("writer", "lead"), "too late", Delivery::Wake).await?;
        self.delivered.store(true, Ordering::SeqCst);
        Ok(json!({}))
    }
}

fn open(sender: Arc<Sender>, ready: mpsc::Receiver<()>) -> Result<Arc<Team>, Error> {
    let gate = Arc::new(Mutex::new(ready));
    let tool = tool("reply", "reply", json!({"type":"object"}), move |_: Value, _| {
        let sender = sender.clone();
        let gate = gate.clone();
        async move { sender.send(&gate).await }
    });
    let agent = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .instructions("Lead")
        .build()?;
    let lead = agent
        .session()
        .model_provider("offline", |_| model_stream([Chunk::Finish(Finish::Stop)]));
    let agent = Agent::builder("worker")
        .model("offline", "gpt-6-luna")
        .instructions("Work")
        .tool(tool)
        .build()?;
    let worker = agent.session().model_provider("offline", |_| {
        model_stream([
            Chunk::tool_call(0, "a", "reply", json!({})),
            Chunk::Finish(Finish::ToolCalls),
        ])
    });
    Team::builder(lead, worker).open().map(Arc::new)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reentrant_mail_cannot_keep_a_closing_worker_alive() -> Result<(), Box<dyn std::error::Error>> {
    let (release, ready) = mpsc::channel();
    let sender = Arc::new(Sender::default());
    let team = open(sender.clone(), ready)?;
    assert!(sender.owner.set(Arc::downgrade(&team)).is_ok());
    let worker = team
        .spawn(Task {
            name: "writer".into(),
            task: "reply".into(),
            ..Default::default()
        })
        .await?;
    timeout(LIMIT, sender.entered.notified()).await?;
    let mut close = Box::pin(team.close_worker(&worker));
    std::future::poll_fn(|cx| {
        assert!(close.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    release.send(())?;
    timeout(LIMIT, close).await??;
    assert!(sender.attempted.load(Ordering::SeqCst));
    assert!(!sender.delivered.load(Ordering::SeqCst));
    assert!(team.worker("writer").await.is_none());
    assert!(
        team.send(("writer", "lead"), "after close", Delivery::Wake)
            .await
            .is_err()
    );
    team.close().await?;
    Ok(())
}
