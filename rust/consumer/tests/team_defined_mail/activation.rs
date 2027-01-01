//! Pending member starts, wake cancellation and user interruptions on connected teams.
use super::*;
use std::time::Duration;

fn fixture() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("../team_activation.json"))?)
}

fn count(log: &Log) -> usize {
    log.lock().unwrap_or_else(|e| e.into_inner()).len()
}

async fn held(stop: bool) -> Test<Value> {
    let team = AgentTeam::new("desk")?;
    let log = Log::default();
    let _group = team
        .define([member("lead", Log::default())?, member("peer", log.clone())?])
        .open()
        .await?;
    let previous = team.mark_pending("peer")?;
    let current = team.mark_pending("peer")?;
    drop(previous);
    team.followup("lead", "peer", "question").await?;
    assert!(
        tokio::time::timeout(Duration::from_millis(15), team.when_idle("peer"))
            .await
            .is_err()
    );
    let before = count(&log);
    if stop {
        tokio::time::timeout(Duration::from_secs(2), team.cancel("peer")).await??;
    }
    drop(current);
    tokio::time::timeout(Duration::from_secs(2), team.when_idle("peer")).await??;
    team.close().await?;
    Ok(json!([before, count(&log)]))
}

#[tokio::test]
async fn a_pending_start_holds_a_wake_until_released_or_cancelled() -> Test {
    let rows = fixture()?;
    assert_eq!(rows.get("ready"), Some(&held(false).await?));
    assert_eq!(rows.get("cancel"), Some(&held(true).await?));
    Ok(())
}

fn waiting_lead(log: Log) -> Test<DefinedAgentTeamMember> {
    let session = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .instructions("Answer.")
        .compaction(None)
        .build()?
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            let mut seen = log.lock().unwrap_or_else(|e| e.into_inner());
            seen.push(request);
            let replies = if seen.len() == 1 {
                vec![
                    Chunk::tool_call(0, "a", "wait_agents", json!({"targets":["peer"]})),
                    Chunk::Finish(Finish::ToolCalls),
                ]
            } else {
                answer("done")
            };
            futures_util::stream::iter(replies.into_iter().map(Ok))
        });
    Ok(DefinedAgentTeamMember::new(session))
}

async fn steer(team: &AgentTeam) -> Test {
    loop {
        match team.begin_wait("peer", ["lead"]) {
            Ok(guard) => drop(guard),
            Err(Error::Tool { code, .. }) if code == "TEAM_WAIT_CYCLE" => {
                team.notify_steer("lead")?;
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        }
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn steering_interrupts_only_the_active_wait() -> Test {
    let team = AgentTeam::new("desk")?;
    let log = Log::default();
    let peer = Log::default();
    let group = team
        .define([waiting_lead(log.clone())?, member("peer", peer.clone())?])
        .open()
        .await?;
    let held = team.mark_pending("peer")?;
    team.notify_steer("lead")?;
    let (reply, sent) = tokio::time::timeout(Duration::from_secs(3), async {
        tokio::join!(group.run("lead", "ask"), steer(&team))
    })
    .await?;
    sent?;
    assert_eq!(reply?.text, "done");
    assert_eq!(count(&peer), 0);
    let messages = team.messages().await;
    team.close().await?;
    drop(held);
    let log = log.lock().unwrap_or_else(|e| e.into_inner());
    let result = fields(log.last().ok_or("no wait result")?, &messages)
        .into_iter()
        .find_map(|text| serde_json::from_str::<Value>(&text).ok())
        .ok_or("missing wait result")?;
    let expected = fixture()?;
    for key in ["settled", "timedOut", "interrupted"] {
        assert_eq!(result.get(key), expected.get("steer").and_then(|row| row.get(key)));
    }
    Ok(())
}
