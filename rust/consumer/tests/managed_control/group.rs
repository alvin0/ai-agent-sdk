//! A closing group owns its cancellation, worker endings and waiters.
use super::*;
use ai_agent_sdk::{Hook, HookEvent, HookOutput};
use std::time::Duration;

#[tokio::test]
async fn closing_joins_session_end_and_releases_the_lead_catalog() -> Test {
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let order = Arc::new(Mutex::new(Vec::new()));
    let (begin, finish, log) = (entered.clone(), release.clone(), order.clone());
    let worker = idle("worker")?.lifecycle_hook(Hook::new(HookEvent::SessionEnd), move |_| {
        let (begin, finish, log) = (begin.clone(), finish.clone(), log.clone());
        async move {
            log.lock().unwrap_or_else(|e| e.into_inner()).push("end");
            begin.notify_one();
            finish.notified().await;
            Ok(HookOutput::default())
        }
    });
    let team = Team::builder(idle("lead")?, worker)
        .options(TeamOptions {
            progressive_tool_disclosure: Some(false),
            ..Default::default()
        })
        .open()?;
    let controls = team
        .control_catalog()
        .await
        .into_iter()
        .map(|tool| tool.name)
        .collect::<Vec<_>>();
    team.run("hello").await?;
    for name in ["writer", "reader"] {
        team.spawn(Task {
            name: name.into(),
            task: "work".into(),
            ..Default::default()
        })
        .await?
        .result()
        .await?;
    }
    team.when_quiet().await?;
    team.detach("writer").await?;
    let wait = async {
        entered.notified().await;
        let mut quiet = Box::pin(team.when_quiet());
        let first = std::future::poll_fn(|cx| std::task::Poll::Ready(quiet.as_mut().poll(cx))).await;
        assert!(first.is_pending());
        order.lock().unwrap_or_else(|e| e.into_inner()).push("release");
        release.notify_waiters();
        quiet.await?;
        order.lock().unwrap_or_else(|e| e.into_inner()).push("quiet");
        Ok::<_, ai_agent_sdk::Error>(())
    };
    tokio::time::timeout(Duration::from_secs(3), async { tokio::try_join!(team.close(), wait) }).await??;
    team.when_quiet().await?;
    assert!(team.control_catalog().await.is_empty());
    let expected: Value = serde_json::from_str(include_str!("../team_group_shutdown.json"))?;
    assert_eq!(
        json!({"controls":controls,"order":*order.lock().map_err(|_|"order")?}),
        expected
    );
    Ok(())
}
