use super::{Team, Test, agent, answer, idle, model_stream};
use ai_agent_sdk::{Cancel, Error, ModelRequest};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

fn reason(result: Result<(), Error>) -> Test<String> {
    match result {
        Err(Error::Cancelled { reason }) => Ok(reason),
        Err(error) => Err(error.into()),
        Ok(()) => Err("join did not notice cancellation".into()),
    }
}

#[tokio::test]
async fn cancelling_one_quiet_wait_does_not_cancel_the_lead_or_another_wait() -> Test {
    let hold = Arc::new(Notify::new());
    let entered = Arc::new(Notify::new());
    let log = Arc::new(Mutex::new(Vec::new()));
    let (gate, start, calls) = (hold.clone(), entered.clone(), log.clone());
    let lead = agent("lead")?
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            let mut lines = calls.lock().unwrap_or_else(|e| e.into_inner());
            let count = lines.len() + 1;
            let text = request
                .messages
                .iter()
                .flat_map(|m| m.blocks())
                .filter_map(|block| match block {
                    ai_agent_sdk::Content::Text(text) => Some(text),
                    _ => None,
                })
                .last()
                .unwrap_or_default();
            lines.push(format!("lead {count}: {text}"));
            let (gate, start) = (gate.clone(), start.clone());
            stream::once(async move {
                super::wait_for_release(count, gate, start).await;
                model_stream(answer())
            })
            .flatten()
        });
    let team = Team::builder(lead, idle("worker")?).open()?;
    team.steer("go").await?;
    entered.notified().await;
    let cancel = Cancel::new();
    let mut other = std::pin::pin!(team.when_quiet());
    let mut first = std::pin::pin!(team.when_quiet_with_cancel(cancel.clone()));
    tokio::select! {
        biased;
        result=&mut first=>return Err(format!("first returned early {result:?}").into()),
        result=&mut other=>return Err(format!("second returned early {result:?}").into()),
        ()=tokio::task::yield_now()=>cancel.cancel("caller left"),
    }
    let during = reason(first.await)?;
    let before = reason(team.when_quiet_with_cancel(cancel).await)?;
    let running = std::future::poll_fn(|cx| std::task::Poll::Ready(other.as_mut().poll(cx).is_pending())).await;
    hold.notify_one();
    if running {
        other.await?;
    }
    let status = team.member_status("lead").await?;
    team.close().await?;
    let log = log.lock().map_err(|_| "log")?;
    let actual = json!({"during":during,"before":before,"running":running,"log":*log,"status":[status]});
    let expected: Value = serde_json::from_str(include_str!("../team_join_cancel.json"))?;
    assert_eq!(actual, expected);
    Ok(())
}
