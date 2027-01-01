//! A wake receipt permits immediate cancellation before a scheduled peer starts.
use super::*;

async fn peer_sources(close: bool) -> Test<Value> {
    let team = AgentTeam::new("group")?;
    let peer = Log::default();
    let _members = team
        .define([member("lead", Log::default())?, member("peer", peer.clone())?])
        .open()
        .await?;
    team.followup("lead", "peer", "peer task").await?;
    assert!(peer.lock().map_err(|_| "peer")?.is_empty());
    if !close {
        team.when_idle("peer").await?;
    }
    team.close().await?;
    let calls = peer.lock().map_err(|_| "peer")?;
    let sources = calls
        .iter()
        .map(|call| {
            call.messages
                .first()
                .and_then(|m| m.extra.get("source"))
                .and_then(|s| s.get("kind"))
        })
        .collect::<Vec<_>>();
    Ok(json!(sources))
}

#[tokio::test]
async fn the_wake_receipt_precedes_the_scheduled_peer() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("../team_wake_receipt.json"))?;
    let scheduled = fixture.pointer("/run/sources/0").ok_or("no peer source")?;
    let closed = fixture.pointer("/close/sources").ok_or("no close result")?;
    assert_eq!(&peer_sources(true).await?, closed);
    assert_eq!(peer_sources(false).await?, json!([scheduled]));
    Ok(())
}
