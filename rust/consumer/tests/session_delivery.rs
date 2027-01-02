//! Input admitted from another task while the session is borrowed by a run.
use ai_agent_sdk::{Agent, Chunk, Finish, ModelRequest, UserMessage};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::{
    sync::Notify,
    time::{Duration, timeout},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn prompt(id: &str) -> UserMessage {
    UserMessage::new().id(id).text(id)
}

#[tokio::test]
async fn injection_during_answer_keeps_the_run_open() -> Test {
    for events in [false, true] {
        delivery(events).await?;
    }
    Ok(())
}

type Requests = Arc<Mutex<Vec<Vec<usize>>>>;

fn blocked_model(log: Requests, started: Arc<Notify>, gate: Arc<Notify>) -> Test<ai_agent_sdk::Session> {
    let (sent, release) = (started.clone(), gate.clone());
    let agent = Agent::builder("desk")
        .model("p", "gpt-6-luna")
        .instructions("Answer.")
        .build()?;
    let session = agent
        .session()
        .model_provider("p", move |req: ModelRequest| {
            let rows = req
                .messages
                .iter()
                .filter_map(|m| {
                    if m.role != "user" {
                        return None;
                    }
                    let id = m.extra.get("id")?.as_str()?;
                    ["first-id", "more", "last"].iter().position(|name| *name == id)
                })
                .collect::<Vec<_>>();
            let ordinal = {
                let mut log = log.lock().unwrap_or_else(|e| e.into_inner());
                log.push(rows);
                log.len()
            };
            let (sent, release) = (sent.clone(), release.clone());
            let first = ordinal == 1;
            let text = match ordinal {
                1 => "first",
                2 => "second",
                _ => "ok",
            };
            stream::iter([Ok(Chunk::text_start(0)), Ok(Chunk::delta(0, text))])
                .chain(stream::once(async move {
                    if first {
                        sent.notify_one();
                        release.notified().await;
                    }
                    Ok(Chunk::text_end(0, text))
                }))
                .chain(stream::iter([Ok(Chunk::usage(5, 2)), Ok(Chunk::Finish(Finish::Stop))]))
        })
        .open()?;
    Ok(session)
}

async fn delivery(events: bool) -> Test {
    let requests = Requests::default();
    let started = Arc::new(Notify::new());
    let gate = Arc::new(Notify::new());
    let mut session = blocked_model(requests.clone(), started.clone(), gate.clone())?;
    let mut waiting = vec![session.has_unanswered_input()];
    let input = prompt("first-id");
    let mut run = if events {
        session.stream(input)
    } else {
        session.invoke(input)
    };
    let sender = run.handle();
    let inject = async {
        started.notified().await;
        let counts = [
            sender.inject(prompt("more")).await?,
            sender.inject(prompt("last")).await?,
        ];
        gate.notify_one();
        sender.when_idle().await;
        Ok::<_, ai_agent_sdk::Error>(counts)
    };
    let answer = async move {
        if events {
            while let Some(event) = run.next().await {
                event?;
            }
        }
        run.finish().await
    };
    let (reply, counts) = timeout(Duration::from_secs(4), async { tokio::join!(answer, inject) }).await?;
    waiting.push(session.has_unanswered_input());
    let previous = session.last_outcome().ok_or("missing first outcome")?.clone();
    let second = session.run_pending().await?;
    waiting.push(session.has_unanswered_input());
    let duplicate = session
        .inject(prompt("first-id"))
        .err()
        .ok_or("duplicate accepted")?
        .to_string();
    let last = session.last_outcome().ok_or("missing second outcome")?.clone();
    assert_eq!(last.usage(), Some(last.usage_report().reported()));
    session.reset().await?;
    let observed = json!({
        "previous": previous.text(), "text": last.text(), "mode": last.mode(),
        "reason":{"kind":last.reason()?.kind()}, "steps":last.steps(), "calls":last.tool_calls(),
        "completed":last.completed(), "submission":last.completion().is_some(), "yielded":last.yielded(),
        "trace":last.trace_id()==second.outcome().trace_id(),"reset":session.last_outcome().is_none()
    });
    let requests = requests.lock().map_err(|_| "log")?.clone();
    let value = json!({"counts":counts?,"requests":requests,"waiting":waiting,"duplicate":duplicate,
        "text":[reply?.text,second.text],"observed":observed});
    let reference: Value = serde_json::from_str(include_str!("session_delivery.json"))?;
    assert_eq!(value, reference);
    Ok(())
}

#[tokio::test]
async fn dropping_the_reader_releases_waiting_senders_and_never_retargets_a_handle() -> Test {
    let agent = Agent::builder("desk")
        .model("p", "gpt-6-luna")
        .instructions("Answer.")
        .build()?;
    let mut session = agent
        .session()
        .model_provider("p", |_: ModelRequest| {
            stream::pending::<Result<Chunk, ai_agent_sdk::Error>>()
        })
        .open()?;
    let mut run = session.stream("first");
    let sender = run.handle();
    let first = sender.inject("queued");
    let second = sender.inject("blocked");
    tokio::pin!(first, second);
    assert!(futures_util::FutureExt::now_or_never(first.as_mut()).is_none());
    assert!(futures_util::FutureExt::now_or_never(second.as_mut()).is_none());
    drop(run);
    timeout(Duration::from_secs(1), sender.when_idle()).await?;
    assert!(first.await.is_err() && second.await.is_err());
    assert!(!session.has_unanswered_input());
    let mut next = session.stream_pending();
    let second_handle = next.handle();
    assert!(sender.inject("stale").await.is_err());
    drop(next);
    timeout(Duration::from_secs(1), second_handle.when_idle()).await?;
    Ok(())
}

struct OfflineIdentity;
impl ai_agent_sdk::Random for OfflineIdentity {
    fn fill(&self, _: &mut [u8]) -> Result<(), ai_agent_sdk::Error> {
        Err(ai_agent_sdk::Error::host("identity service unavailable"))
    }
}

#[test]
fn injecting_an_identified_message_does_not_allocate_another_identity() -> Test {
    let agent = Agent::builder("desk").model("p", "gpt-6-luna").build()?;
    let mut session = agent
        .session()
        .conversation_id("saved")
        .random(OfflineIdentity)
        .model_provider("p", |_: ModelRequest| {
            stream::pending::<Result<Chunk, ai_agent_sdk::Error>>()
        })
        .open()?;
    assert_eq!(session.inject(prompt("given"))?, 1);
    assert!(session.inject("needs an id").is_err());
    Ok(())
}
