//! Application-owned team port. Only the application selects the projection.
use super::*;
use ai_agent_sdk::{
    AgentMode, Cancel, MessageSource, Tool, UserMessage,
    team::{
        AgentMemberOutcomeKind, TeamInvocation, TeamMemberAttachmentOptions, TeamPort, TeamRole, TeamSessionPort,
        WorkerTeamTools,
    },
    tool,
};
use futures_util::{StreamExt, stream};

#[derive(Default)]
struct Desk {
    sessions: Mutex<Vec<Arc<dyn TeamSessionPort>>>,
    calls: Arc<Mutex<Vec<String>>>,
    attached: Mutex<Vec<Value>>,
    observed: Mutex<Vec<Value>>,
    filtered: Mutex<Vec<Value>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl TeamPort for Desk {
    fn attach(&self, session: Arc<dyn TeamSessionPort>, options: TeamMemberAttachmentOptions) -> Result<(), Error> {
        assert_eq!(options.role, Some(TeamRole::Peer));
        lock(&self.attached).push(json!([
            session.definition().id,
            session.conversation_id(),
            options.name,
            "peer"
        ]));
        lock(&self.sessions).push(session);
        Ok(())
    }

    fn tools_for(&self, name: &str, access: WorkerTeamTools) -> Result<Vec<Arc<dyn Tool>>, Error> {
        assert!(matches!(access, WorkerTeamTools::Reporting));
        lock(&self.attached).push(json!([name, "reporting"]));
        let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
        for id in ["first", "second"] {
            let calls = self.calls.clone();
            tools.push(Arc::new(tool(id, id, json!({"type":"object"}), move |_: Value, _| {
                lock(&calls).push(id.into());
                std::future::ready(Ok("sent"))
            })));
        }
        Ok(tools)
    }

    fn instructions_for(&self, name: &str) -> Result<String, Error> {
        Ok(format!("Work with {name}."))
    }

    fn observe_invocation(&self, sender: &str, cancel: Cancel) -> Result<(), Error> {
        lock(&self.observed).push(json!([sender, cancel.reason().is_some()]));
        Err(Error::host("observer isolated"))
    }

    fn filter_catalog(&self, sender: &str, catalog: &mut Vec<Arc<dyn Tool>>) -> Result<(), Error> {
        let names = catalog.iter().map(|t| t.schema().name).collect::<Vec<_>>();
        lock(&self.filtered).push(json!([sender, names, lock(&self.calls).len()]));
        let keep = if lock(&self.calls).is_empty() {
            "first"
        } else {
            "second"
        };
        catalog.retain(|tool| tool.schema().name == keep);
        Ok(())
    }
}

fn next(n: usize) -> Vec<Chunk> {
    let id = match n {
        1 => "first",
        2 | 4 => "second",
        _ => return answer("ok"),
    };
    vec![
        Chunk::tool_call(0, format!("call{n}"), id, json!({})),
        Chunk::Finish(Finish::ToolCalls),
    ]
}

fn configure(calls: Arc<Mutex<Vec<Value>>>) -> Test<DefinedAgentTeamMember> {
    let session = Agent::builder("author")
        .model("offline", "gpt-6-luna")
        .mode(AgentMode::Basic)
        .instructions("Answer.")
        .compaction(None)
        .build()?
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            let mut log = lock(&calls);
            let tools = request.tools.iter().map(|t| &t.name).collect::<Vec<_>>();
            log.push(json!([tools, request.system.contains("Work with reader.")]));
            let n = log.len();
            stream::once(async move {
                tokio::task::yield_now().await;
                stream::iter(next(n).into_iter().map(Ok))
            })
            .flatten()
        });
    Ok(DefinedAgentTeamMember::new(session)
        .conversation_id("read-chat")
        .name("reader")
        .role(TeamRole::Peer)
        .reporting())
}

async fn exercise(peer: Arc<dyn TeamSessionPort>) -> Test<Value> {
    let message = UserMessage::new().text("review").source(MessageSource::App {
        producer: "mail".into(),
    });
    let count = peer.inject(message.into()).await?;
    let pending = peer.has_unanswered_input().await?;
    let mut run = std::pin::pin!(peer.run_pending(TeamInvocation::default()));
    assert!(std::future::poll_fn(|cx| std::task::Poll::Ready(run.as_mut().poll(cx).is_pending())).await);
    let running = peer.is_running()?;
    let (idle, result) = tokio::join!(peer.when_idle(Cancel::new()), run);
    idle?;
    result?;
    let completed = peer
        .last_outcome()?
        .is_some_and(|outcome| outcome.kind() == AgentMemberOutcomeKind::Completed);
    Ok(json!([
        count,
        pending,
        running,
        peer.is_running()?,
        peer.has_unanswered_input().await?,
        completed
    ]))
}

#[tokio::test]
async fn attach_and_filter_once_for_a_run_including_dispatch() -> Test {
    check_port(false).await?;
    check_port(true).await
}

async fn check_port(restored: bool) -> Test {
    let desk = Arc::new(Desk::default());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let mut member = configure(requests.clone())?;
    if restored {
        let prior = configure(Arc::default())?.attach_to(Arc::new(Desk::default())).await?;
        member = member.restore(prior.snapshot().await?);
    }
    let session = member.attach_to(desk.clone()).await?;
    let peer = lock(&desk.sessions).pop().ok_or("not attached")?;
    let state = exercise(peer).await?;
    session.run("continue").await?;
    let actual = json!({
        "filtered":*lock(&desk.filtered),
        "attached":*lock(&desk.attached),"observed":*lock(&desk.observed),"state":state,
        "requests":*lock(&requests),"calls":*lock(&desk.calls)
    });
    let expected: Value = serde_json::from_str(include_str!("../team_custom_port.json"))?;
    assert_eq!(actual, expected);
    Ok(())
}
