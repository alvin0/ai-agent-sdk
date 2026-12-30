//! Independent A2A conversations make progress and dropped requests settle in storage.
use ai_agent_sdk::{
    Agent, Chunk, Finish, ModelRequest, Runtime,
    a2a::{
        A2aError, AgentCard, AgentServer, SendMessage, ServerCallContext, ServerOptions, Task, TaskState, TaskStore,
    },
};
use futures_util::{StreamExt, stream};
use std::sync::atomic::{AtomicU32, Ordering};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{Barrier, mpsc},
    time::timeout,
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Changes(mpsc::UnboundedSender<Task>);
impl TaskStore for Changes {
    async fn save(&self, task: &Task, _: &ServerCallContext) -> Result<(), A2aError> {
        self.0.send(task.clone()).map_err(|_| A2aError("no receiver".into()))
    }
    async fn load(&self, _: &str, _: &ServerCallContext) -> Result<Option<Task>, A2aError> {
        Ok(None)
    }
}

fn peer(barrier: Arc<Barrier>) -> Test<(AgentServer<Changes>, mpsc::UnboundedReceiver<Task>, Runtime)> {
    counted_peer(barrier, Arc::default())
}

fn counted_peer(
    barrier: Arc<Barrier>,
    count: Arc<AtomicU32>,
) -> Test<(AgentServer<Changes>, mpsc::UnboundedReceiver<Task>, Runtime)> {
    let runtime = Runtime::builder()
        .model_provider("offline", move |_: ModelRequest| {
            count.fetch_add(1, Ordering::Relaxed);
            let gate = barrier.clone();
            stream::once(async move {
                gate.wait().await;
                Ok(Chunk::text_end(0, "ok"))
            })
            .chain(stream::iter([Ok(Chunk::Finish(Finish::Stop))]))
        })
        .build()?;
    let agent = Agent::builder("test").model("offline", "test").build()?;
    let card = AgentCard::new("test", "https://peer.example/rpc")?;
    let (tx, rx) = mpsc::unbounded_channel();
    Ok((AgentServer::new(card, runtime.clone(), agent, Changes(tx)), rx, runtime))
}

fn message(name: &str) -> SendMessage {
    let mut work = SendMessage::text("team", "lead", "request", "hello");
    work.context_id = Some(name.to_owned());
    work
}

#[tokio::test]
async fn two_conversations_can_rendezvous_inside_the_model() -> Test {
    let (server, _rx, runtime) = peer(Arc::new(Barrier::new(2)))?;
    let caller = ServerCallContext::authenticated("org", "worker");
    let (a, b) = timeout(Duration::from_secs(3), async {
        tokio::try_join!(
            server.send_message(&caller, message("one")),
            server.send_message(&caller, message("two"))
        )
    })
    .await??;
    assert_eq!((a.state, b.state), (TaskState::Completed, TaskState::Completed));
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

async fn verify_canceled(rx: &mut mpsc::UnboundedReceiver<Task>, working: &Task) -> Test {
    loop {
        let stored = rx.recv().await.ok_or("missing terminal state")?;
        if stored.id == working.id {
            assert_eq!(stored.state, TaskState::Canceled);
            break;
        }
    }
    Ok(())
}

async fn cancellation(drop_request: bool) -> Test {
    let (server, mut rx, runtime) = peer(Arc::new(Barrier::new(2)))?;
    let mut options = ServerOptions::default();
    options.max_tasks_per_session = 1;
    let server = server.with_options(options)?;
    let caller = ServerCallContext::authenticated("org", "worker");
    let mut call = Box::pin(server.send_message(&caller, message("thread")));
    let working = tokio::select! {
        _=&mut call=>return Err("should still be working".into()),
        task=async{
            let first=rx.recv().await.ok_or("no submitted task")?;
            assert_eq!(first.state,TaskState::Submitted);
            rx.recv().await.ok_or("no working task")
        }=>task?,
    };
    assert_eq!(working.state, TaskState::Working);
    let rejected = server.send_message(&caller, message("thread")).await?;
    assert_eq!(rejected.state, TaskState::Failed);
    if drop_request {
        drop(call);
    } else {
        assert!(!server.cancel_task(&ServerCallContext::authenticated("org", "other"), &working.id)?);
        assert!(server.cancel_task(&caller, &working.id)?);
        assert_eq!(call.await?.state, TaskState::Canceled);
    }
    verify_canceled(&mut rx, &working).await?;
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

#[tokio::test]
async fn explicit_cancel_and_drop_publish_canceled_to_the_store() -> Test {
    for drop_request in [true, false] {
        timeout(Duration::from_secs(4), cancellation(drop_request)).await??;
    }
    Ok(())
}

#[tokio::test]
async fn session_fifo_and_global_capacity_include_waiting_work() -> Test {
    let barrier = Arc::new(Barrier::new(2));
    let (server, mut rx, runtime) = peer(barrier.clone())?;
    let mut options = ServerOptions::default();
    options.max_running_tasks = 2;
    let server = server.with_options(options)?;
    let caller = ServerCallContext::authenticated("org", "worker");
    timeout(Duration::from_secs(3), async {
        let mut first = Box::pin(server.send_message(&caller, message("one")));
        let (start, working) = tokio::select! {
            _=&mut first=>return Err("premature result".into()),
            pair=async{(rx.recv().await,rx.recv().await)}=>pair,
        };
        let mut second = Box::pin(server.send_message(&caller, message("one")));
        let waiting = tokio::select! {
            _=&mut second=>return Err("premature second result".into()),
            task=rx.recv()=>task,
        };
        let excess = server.send_message(&caller, message("other")).await?;
        assert_eq!(excess.state, TaskState::Failed);
        barrier.wait().await;
        barrier.wait().await;
        let first = first.await?;
        let second = second.await?;
        let states = [start, working, waiting]
            .into_iter()
            .flatten()
            .chain(std::iter::from_fn(|| rx.try_recv().ok()))
            .filter(|v| v.id != excess.id)
            .map(|v| (v.id, v.state))
            .collect::<Vec<_>>();
        assert_eq!(
            states,
            [
                (first.id.clone(), TaskState::Submitted),
                (first.id.clone(), TaskState::Working),
                (second.id.clone(), TaskState::Submitted),
                (first.id, TaskState::Completed),
                (second.id.clone(), TaskState::Working),
                (second.id, TaskState::Completed),
            ]
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })
    .await??;
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

#[tokio::test]
async fn queued_cancellation_precedes_the_previous_result() -> Test {
    let barrier = Arc::new(Barrier::new(2));
    let calls = Arc::new(AtomicU32::new(0));
    let (server, mut rx, runtime) = counted_peer(barrier.clone(), calls.clone())?;
    let caller = ServerCallContext::authenticated("org", "worker");
    let mut first = Box::pin(server.send_message(&caller, message("thread")));
    let mut second = Box::pin(server.send_message(&caller, message("thread")));
    let record = async {
        let working = tokio::select! {
            _=&mut first=>return Err("first completed before release".into()),
            task=async{rx.recv().await;rx.recv().await}=>task.ok_or("no working task")?,
        };
        assert_eq!(working.state, TaskState::Working);
        let before = tokio::select! {
            _=&mut second=>return Err("not queued".into()),
            task=rx.recv()=>task.ok_or("no submitted task")?,
        };
        assert_ne!(working.id, before.id);
        let cancel = server
            .cancel_and_wait(&caller, &before.id)
            .await?
            .ok_or("no cancel result")?;
        let early = rx.recv().await.ok_or("missing cancel")?;
        let result = second.await?;
        assert_eq!(before.id, early.id);
        assert_eq!(early.id, result.id);
        barrier.wait().await;
        assert_eq!(first.await?.state, TaskState::Completed);
        Ok::<_, Box<dyn std::error::Error>>(serde_json::json!({
            "before":before.state.number(),"early":early.state.number(),"cancel":cancel.state.number(),
            "result":result.state.number(),"calls":calls.load(Ordering::Relaxed),
        }))
    };
    let fixture: serde_json::Value = serde_json::from_str(include_str!("a2a_handler.json"))?;
    assert_eq!(
        Some(&timeout(Duration::from_secs(3), record).await??),
        fixture.get("queued")
    );
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}
